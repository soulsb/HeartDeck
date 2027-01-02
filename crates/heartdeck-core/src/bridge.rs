//! Phones and watches with the HeartDeck app. They read a sensor themselves and send the heart rate
//! here over the local network, see `docs/phone-protocol.md`. The connection itself is accepted in
//! [`crate::phone`], behind the same key as the big screen.

use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc, watch};

use crate::{
    ble::{Availability, ConnectError, Device, Kind, Link, LinkEvent, Radio, ScanGuard},
    hrs::{self, Measurement},
    radios::PHONE,
};

/// A phone says something at least every five seconds. After this long it has left.
pub const SILENCE: Duration = Duration::from_secs(15);
const MOST: usize = 8;

/// The first message of a phone.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Hello {
    /// Made by the app once and then kept.
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Said {
    Hello(Hello),
    Heart {
        bpm: u16,
        #[serde(default)]
        contact: Option<bool>,
        #[serde(default)]
        rr_ms: Vec<u16>,
        #[serde(default)]
        battery: Option<u8>,
    },
    /// The user wants the heart rate of this phone on the computer.
    Use,
    /// Nothing to report, the phone is only still there.
    #[serde(other)]
    Here,
}

/// What a phone hears back, with every change and every few seconds.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Answer {
    State {
        /// The computer shows the heart rate of this phone.
        used: bool,
    },
}

struct Guest {
    name: String,
    /// Of the connection, so that a late goodbye does not remove the next one.
    number: u64,
    link: Option<mpsc::Sender<LinkEvent>>,
    battery: Option<u8>,
}

/// The phones that are connected now.
pub struct Hub {
    guests: Mutex<BTreeMap<String, Guest>>,
    numbers: AtomicU64,
    names: watch::Sender<Vec<String>>,
    wishes: broadcast::Sender<Device>,
    used: watch::Sender<Vec<String>>,
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            guests: Mutex::default(),
            numbers: AtomicU64::default(),
            names: watch::Sender::default(),
            wishes: broadcast::Sender::new(4),
            used: watch::Sender::default(),
        }
    }
}

impl Hub {
    /// Phones whose users want them to be the main sensor.
    pub fn wishes(&self) -> broadcast::Receiver<Device> {
        self.wishes.subscribe()
    }

    /// Names of the connected phones.
    pub fn names(&self) -> watch::Receiver<Vec<String>> {
        self.names.subscribe()
    }

    /// Ids of the sensors that are shown somewhere.
    pub fn set_used(&self, ids: Vec<String>) {
        self.used.send_if_modified(|now| {
            let changed = *now != ids;
            *now = ids;
            changed
        });
    }

    /// `None` if the phone does not introduce itself as it should or there are too many.
    pub fn enter(self: &Arc<Self>, hello: &Hello) -> Option<Visit> {
        let letter = |c: char| c.is_ascii_alphanumeric() || c == '-';
        if !(8..=64).contains(&hello.id.len()) || !hello.id.chars().all(letter) {
            return None;
        }
        let id = format!("{PHONE}{}", hello.id);
        let name: String = hello.name.trim().chars().take(40).collect();
        let name = if name.is_empty() {
            "HeartDeck".into()
        } else {
            name
        };
        let number = self.numbers.fetch_add(1, Ordering::Relaxed);
        let mut guests = self.guests.lock().unwrap();
        if guests.len() >= MOST && !guests.contains_key(&id) {
            return None;
        }
        let guest = Guest {
            name,
            number,
            link: None,
            battery: None,
        };
        guests.insert(id.clone(), guest);
        self.tell(&guests);
        Some(Visit {
            hub: self.clone(),
            id,
            number,
            used: self.used.subscribe(),
        })
    }

    fn tell(&self, guests: &BTreeMap<String, Guest>) {
        let names = guests.values().map(|guest| guest.name.clone()).collect();
        self.names.send_replace(names);
    }
}

/// One connected phone. Leaves when dropped.
pub struct Visit {
    hub: Arc<Hub>,
    id: String,
    number: u64,
    used: watch::Receiver<Vec<String>>,
}

impl Visit {
    /// Tells whether the phone may stay.
    pub fn hear(&self, said: &Said) -> bool {
        let mut guests = self.hub.guests.lock().unwrap();
        // The same phone has connected again.
        let Some(guest) = guests.get_mut(&self.id).filter(|g| g.number == self.number) else {
            return false;
        };
        match said {
            Said::Hello(_) => return false,
            Said::Here => {}
            Said::Use => {
                let _ = self.hub.wishes.send(Device {
                    id: self.id.clone(),
                    name: Some(guest.name.clone()),
                    rssi: None,
                    kind: Kind::Heart,
                });
            }
            Said::Heart {
                bpm,
                contact,
                rr_ms,
                battery,
            } => {
                let measurement = Measurement {
                    bpm: (*bpm).min(300),
                    contact: *contact,
                    energy_kj: None,
                    rr_ms: rr_ms.iter().take(9).copied().collect(),
                };
                if let Some(link) = &guest.link {
                    // A reader that does not keep up misses a beat, which is better than an old one.
                    let _ = link.try_send(LinkEvent::Data(hrs::encode(&measurement)));
                    if let Some(percent) = battery.filter(|_| *battery != guest.battery) {
                        let _ = link.try_send(LinkEvent::Battery(percent));
                    }
                }
                guest.battery = battery.or(guest.battery);
            }
        }
        true
    }

    /// What to send to the phone now. Waits for a change after the first time.
    pub fn answer(&mut self) -> Answer {
        let used = self.used.borrow_and_update().contains(&self.id);
        Answer::State { used }
    }

    pub async fn changed(&mut self) {
        if self.used.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

impl Drop for Visit {
    fn drop(&mut self) {
        let mut guests = self.hub.guests.lock().unwrap();
        if guests
            .get(&self.id)
            .is_some_and(|g| g.number == self.number)
        {
            guests.remove(&self.id);
            self.hub.tell(&guests);
        }
    }
}

#[async_trait]
impl Radio for Hub {
    async fn availability(&self, _: Option<&str>) -> Availability {
        Availability::Ready
    }

    fn scan(&self, _: Option<&str>) -> ScanGuard {
        ScanGuard::nothing()
    }

    async fn nearby(&self) -> Vec<Device> {
        let guests = self.guests.lock().unwrap();
        let device = |(id, guest): (&String, &Guest)| Device {
            id: id.clone(),
            name: Some(guest.name.clone()),
            rssi: None,
            kind: Kind::Heart,
        };
        guests.iter().map(device).collect()
    }

    async fn known(&self, id: &str) -> bool {
        self.guests.lock().unwrap().contains_key(id)
    }

    async fn connect(&self, id: &str, kind: Kind) -> Result<Link, ConnectError> {
        if kind != Kind::Heart {
            return Err(ConnectError::Unsupported);
        }
        let mut guests = self.guests.lock().unwrap();
        let guest = guests.get_mut(id).ok_or(ConnectError::Failed)?;
        let (link, events) = mpsc::channel(16);
        if let Some(percent) = guest.battery {
            let _ = link.try_send(LinkEvent::Battery(percent));
        }
        guest.link = Some(link);
        Ok(Link {
            events,
            worker: tokio::spawn(async {}),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        engine::Engine,
        settings::Source,
        state::{SourceKind, Status},
    };
    use tokio::{runtime::Handle, time::timeout};

    fn hello(id: &str, name: &str) -> Hello {
        Hello {
            id: id.into(),
            name: name.into(),
        }
    }

    fn heart(bpm: u16) -> Said {
        let json = format!(r#"{{"type":"heart","bpm":{bpm},"rr_ms":[800],"battery":64}}"#);
        serde_json::from_str(&json).unwrap()
    }

    #[test]
    fn reads_what_phones_say() {
        let read = |json| serde_json::from_str::<Said>(json).unwrap();
        let first = read(r#"{"type":"hello","id":"a1b2c3d4","name":"Pixel","system":"android"}"#);
        assert_eq!(first, Said::Hello(hello("a1b2c3d4", "Pixel")));
        assert_eq!(read(r#"{"type":"use"}"#), Said::Use);
        // A newer app may say more.
        assert_eq!(read(r#"{"type":"here"}"#), Said::Here);
        assert_eq!(read(r#"{"type":"weather"}"#), Said::Here);
        assert!(serde_json::from_str::<Said>(r#"{"type":"heart"}"#).is_err());
        let json = serde_json::to_string(&Answer::State { used: true }).unwrap();
        assert_eq!(json, r#"{"type":"state","used":true}"#);
    }

    #[tokio::test]
    async fn the_pulse_of_a_phone_reaches_the_engine() {
        let hub = Arc::new(Hub::default());
        let mut engine = Engine::new(Handle::current(), hub.clone());
        let mut state = engine.subscribe();
        engine.set_source(Some(Source::Bluetooth {
            id: "phone:a1b2c3d4".into(),
            name: "Pixel".into(),
        }));
        state
            .wait_for(|s| s.status == Status::Searching)
            .await
            .unwrap();

        let visit = hub.enter(&hello("a1b2c3d4", " Pixel ")).unwrap();
        let connected = async {
            loop {
                visit.hear(&heart(91));
                if state.borrow().battery.is_some() && state.borrow().bpm == Some(91) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        timeout(Duration::from_secs(10), connected).await.unwrap();
        let now = state.borrow_and_update().clone();
        assert_eq!(now.source, Some(SourceKind::Phone));
        assert_eq!((now.battery, now.rr_ms), (Some(64), vec![800]));

        drop(visit);
        state.wait_for(|s| s.bpm.is_none()).await.unwrap();
        assert!(!hub.known("phone:a1b2c3d4").await);
    }

    #[tokio::test]
    async fn a_phone_that_connects_again_replaces_itself() {
        let hub = Arc::new(Hub::default());
        let old = hub.enter(&hello("a1b2c3d4", "Pixel")).unwrap();
        let new = hub.enter(&hello("a1b2c3d4", "Pixel 8")).unwrap();
        assert!(!old.hear(&heart(80)));
        drop(old);
        assert_eq!(*hub.names().borrow(), ["Pixel 8"]);
        assert!(new.hear(&heart(80)));
        drop(new);
        assert!(hub.names().borrow().is_empty());
    }

    #[test]
    fn strangers_with_odd_names_and_crowds_stay_out() {
        let hub = Arc::new(Hub::default());
        for id in ["", "short", "../../../etc", "with space 1", &"a".repeat(65)] {
            assert!(hub.enter(&hello(id, "x")).is_none(), "{id}");
        }
        let visits: Vec<_> = (0..MOST)
            .map(|i| hub.enter(&hello(&format!("phone-{i:04}"), &"n".repeat(99))))
            .collect();
        assert!(visits.iter().all(Option::is_some));
        assert!(hub.enter(&hello("one-too-many", "x")).is_none());
        assert_eq!(hub.names().borrow()[0].len(), 40);
    }

    #[tokio::test]
    async fn a_phone_asks_to_be_used_and_hears_that_it_is() {
        let hub = Arc::new(Hub::default());
        let mut wishes = hub.wishes();
        let mut visit = hub.enter(&hello("a1b2c3d4", "Pixel")).unwrap();
        assert_eq!(visit.answer(), Answer::State { used: false });
        visit.hear(&Said::Use);
        let wish = wishes.recv().await.unwrap();
        hub.set_used(vec![wish.id]);
        visit.changed().await;
        assert_eq!(visit.answer(), Answer::State { used: true });
    }
}
