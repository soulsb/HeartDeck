//! The one description of "what the heart rate is right now" that every view shows.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tokio::sync::watch;

use crate::hrs::Measurement;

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
    /// The device has no heart rate service.
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Simulator,
    Bluetooth,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct HrState {
    pub status: Status,
    pub source: Option<SourceKind>,
    pub device: Option<String>,
    /// Present only while `status` is `connected`: a stale number is never shown as current.
    pub bpm: Option<u16>,
    /// Intervals between beats from the latest packet, in milliseconds.
    pub rr_ms: Vec<u16>,
    pub contact: Option<bool>,
    pub battery: Option<u8>,
    /// Unix time in milliseconds of the last change.
    pub updated_at: u64,
}

impl HrState {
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
pub struct Publisher(watch::Sender<HrState>);

impl Publisher {
    pub fn new(tx: watch::Sender<HrState>) -> Self {
        Self(tx)
    }

    fn update(&self, change: impl FnOnce(&mut HrState)) {
        self.0.send_modify(|state| {
            change(state);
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
        self.0.send_if_modified(|state| {
            if state.status == status && state.bpm.is_none() {
                return false;
            }
            state.status = status;
            state.bpm = None;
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
        publisher.status(Status::Reconnecting);
        let s = rx.borrow();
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
