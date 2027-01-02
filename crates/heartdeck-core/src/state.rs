//! The one description of "what the heart rate is right now" that every view shows.

use std::{
    sync::{
        atomic::{AtomicU16, Ordering},
        Arc,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use tokio::sync::watch;

use crate::{
    hrs::Measurement,
    zones::{self, MaxHr},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// No source is chosen.
    #[default]
    Idle,
    Searching,
    Connecting,
    /// Heart rate is arriving.
    Connected,
    /// The sensor is connected but does not feel skin.
    NoContact,
    /// The connection dropped and is being restored.
    Reconnecting,
    /// Still searching, but long enough to tell the user.
    NotFound,
    BluetoothOff,
    NoAdapter,
    NoPermission,
    /// The ANT+ receiver is not plugged in.
    NoReceiver,
    /// The ANT+ receiver has no driver or belongs to another program.
    ReceiverBlocked,
    /// The device has no heart rate service.
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Simulator,
    Bluetooth,
    /// An ANT+ receiver of this computer.
    Ant,
    /// A phone or a watch with the HeartDeck app.
    Phone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct HrState {
    pub status: Status,
    pub source: Option<SourceKind>,
    pub device: Option<String>,
    /// Present only while `status` is `connected`: a stale number is never shown as current.
    pub bpm: Option<u16>,
    /// Effort zone from 1 to 5 and share of the maximum, present together with `bpm`.
    pub zone: Option<u8>,
    pub percent: Option<u16>,
    /// Intervals between beats from the latest packet, in milliseconds.
    pub rr_ms: Vec<u16>,
    pub contact: Option<bool>,
    pub battery: Option<u8>,
    /// Unix time in milliseconds of the last change.
    pub updated_at: u64,
}

impl HrState {
    fn rate(&mut self, max: u16) {
        self.zone = self.bpm.map(|bpm| zones::zone(bpm, max));
        self.percent = self.bpm.map(|bpm| zones::percent(bpm, max));
    }

    fn apply(&mut self, m: Measurement) {
        // Some straps leave the contact bit cleared for good. Beat intervals prove
        // that the heart is actually being measured.
        let worn = m.contact != Some(false) || !m.rr_ms.is_empty();
        self.contact = m.contact;
        if m.bpm > 0 && worn {
            self.status = Status::Connected;
            self.bpm = Some(m.bpm);
            self.rr_ms = m.rr_ms;
        } else {
            self.status = Status::NoContact;
            self.bpm = None;
            self.rr_ms = Vec::new();
        }
    }
}

/// Writes to the shared state on behalf of one source.
#[derive(Clone)]
pub struct Publisher {
    state: watch::Sender<HrState>,
    max_hr: Arc<AtomicU16>,
}

impl Publisher {
    pub fn new(tx: watch::Sender<HrState>) -> Self {
        Self {
            state: tx,
            max_hr: Arc::new(AtomicU16::new(MaxHr::default().bpm())),
        }
    }

    /// Applies to the current value and to everything later, also from other clones.
    pub fn set_max_hr(&self, bpm: u16) {
        self.max_hr.store(bpm, Ordering::Relaxed);
        self.state.send_modify(|state| state.rate(bpm));
    }

    pub fn subscribe(&self) -> watch::Receiver<HrState> {
        self.state.subscribe()
    }

    fn update(&self, change: impl FnOnce(&mut HrState)) {
        let max = self.max_hr.load(Ordering::Relaxed);
        self.state.send_modify(|state| {
            change(state);
            state.rate(max);
            state.updated_at = now_ms();
        });
    }

    /// Forgets everything about the previous source.
    pub fn reset(&self, source: Option<SourceKind>, device: Option<String>, status: Status) {
        self.update(|state| {
            *state = HrState {
                source,
                device,
                status,
                ..HrState::default()
            }
        });
    }

    /// Moves to a state in which there is no current heart rate.
    pub fn status(&self, status: Status) {
        self.state.send_if_modified(|state| {
            if state.status == status && state.bpm.is_none() {
                return false;
            }
            state.status = status;
            state.bpm = None;
            state.rate(1);
            state.rr_ms.clear();
            state.contact = None;
            state.updated_at = now_ms();
            true
        });
    }

    pub fn measurement(&self, m: Measurement) {
        self.update(|state| state.apply(m));
    }

    pub fn battery(&self, percent: u8) {
        self.update(|state| state.battery = Some(percent.min(100)));
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(m: Measurement) -> HrState {
        let mut state = HrState::default();
        state.apply(m);
        state
    }

    #[test]
    fn normal_packet() {
        let s = after(Measurement {
            bpm: 72,
            ..Default::default()
        });
        assert_eq!((s.status, s.bpm), (Status::Connected, Some(72)));
    }

    #[test]
    fn no_contact_hides_the_number() {
        let s = after(Measurement {
            bpm: 72,
            contact: Some(false),
            ..Default::default()
        });
        assert_eq!((s.status, s.bpm), (Status::NoContact, None));
    }

    #[test]
    fn zero_bpm_is_not_a_heart_rate() {
        let s = after(Measurement::default());
        assert_eq!((s.status, s.bpm), (Status::NoContact, None));
    }

    #[test]
    fn strap_with_a_dead_contact_bit_still_works() {
        let s = after(Measurement {
            bpm: 72,
            contact: Some(false),
            rr_ms: vec![830],
            ..Default::default()
        });
        assert_eq!((s.status, s.bpm), (Status::Connected, Some(72)));
    }

    #[test]
    fn losing_the_connection_clears_the_number_but_keeps_the_battery() {
        let (tx, rx) = watch::channel(HrState::default());
        let publisher = Publisher::new(tx);
        publisher.measurement(Measurement {
            bpm: 72,
            ..Default::default()
        });
        publisher.battery(80);
        assert_eq!((rx.borrow().zone, rx.borrow().percent), (Some(1), Some(39)));
        publisher.set_max_hr(100);
        assert_eq!((rx.borrow().zone, rx.borrow().percent), (Some(3), Some(72)));
        publisher.status(Status::Reconnecting);
        let s = rx.borrow();
        assert_eq!((s.zone, s.percent), (None, None));
        assert_eq!(
            (s.status, s.bpm, s.battery),
            (Status::Reconnecting, None, Some(80))
        );
    }

    #[test]
    fn json_uses_snake_case() {
        let json = serde_json::to_value(HrState {
            status: Status::NoContact,
            source: Some(SourceKind::Bluetooth),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(json["status"], "no_contact");
        assert_eq!(json["source"], "bluetooth");
        assert!(json["bpm"].is_null());
    }
}
