//! All the ways a sensor can reach this computer, as one radio: its own Bluetooth, an ANT+
//! receiver, and phones with the HeartDeck app. The prefix of an id tells the way.

use std::sync::Arc;

use async_trait::async_trait;

use crate::{
    ant::AntRadio,
    ble::{radio::SystemRadio, Availability, ConnectError, Device, Kind, Link, Radio, ScanGuard},
    bridge::Hub,
    state::SourceKind,
};

pub const ANT: &str = "ant:";
pub const PHONE: &str = "phone:";

pub fn kind(id: &str) -> SourceKind {
    if id.starts_with(ANT) {
        SourceKind::Ant
    } else if id.starts_with(PHONE) {
        SourceKind::Phone
    } else {
        SourceKind::Bluetooth
    }
}

pub struct Radios {
    bluetooth: Arc<dyn Radio>,
    ant: Arc<dyn Radio>,
    phones: Arc<Hub>,
}

impl Radios {
    pub fn new(phones: Arc<Hub>) -> Self {
        Self {
            bluetooth: Arc::new(SystemRadio::default()),
            ant: Arc::new(AntRadio::default()),
            phones,
        }
    }

    fn of(&self, id: &str) -> &dyn Radio {
        match kind(id) {
            SourceKind::Ant => &*self.ant,
            SourceKind::Phone => &*self.phones,
            _ => &*self.bluetooth,
        }
    }
}

#[async_trait]
impl Radio for Radios {
    async fn availability(&self, id: Option<&str>) -> Availability {
        if let Some(id) = id {
            return self.of(id).availability(Some(id)).await;
        }
        let bluetooth = self.bluetooth.availability(None).await;
        let ant = self.ant.availability(None).await;
        let working = matches!(bluetooth, Availability::Ready | Availability::Starting);
        match ant {
            // Only those who have plugged a receiver in hear about it.
            Availability::ReceiverBlocked if working => ant,
            Availability::Ready if !working => ant,
            _ if !working && !self.phones.nearby().await.is_empty() => Availability::Ready,
            _ => bluetooth,
        }
    }

    fn scan(&self, id: Option<&str>) -> ScanGuard {
        match id {
            Some(id) => self.of(id).scan(Some(id)),
            None => self.bluetooth.scan(None).and(self.ant.scan(None)),
        }
    }

    async fn nearby(&self) -> Vec<Device> {
        let mut devices = self.phones.nearby().await;
        devices.extend(self.bluetooth.nearby().await);
        devices.extend(self.ant.nearby().await);
        devices
    }

    async fn known(&self, id: &str) -> bool {
        self.of(id).known(id).await
    }

    async fn connect(&self, id: &str, kind: Kind) -> Result<Link, ConnectError> {
        self.of(id).connect(id, kind).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed(Availability, &'static str);

    #[async_trait]
    impl Radio for Fixed {
        async fn availability(&self, _: Option<&str>) -> Availability {
            self.0
        }
        fn scan(&self, _: Option<&str>) -> ScanGuard {
            ScanGuard::nothing()
        }
        async fn nearby(&self) -> Vec<Device> {
            Vec::new()
        }
        async fn known(&self, id: &str) -> bool {
            id == self.1
        }
        async fn connect(&self, _: &str, _: Kind) -> Result<Link, ConnectError> {
            Err(ConnectError::Failed)
        }
    }

    fn radios(bluetooth: Availability, ant: Availability) -> Radios {
        Radios {
            bluetooth: Arc::new(Fixed(bluetooth, "AA:BB")),
            ant: Arc::new(Fixed(ant, "ant:7")),
            phones: Arc::new(Hub::default()),
        }
    }

    #[tokio::test]
    async fn every_sensor_is_looked_for_where_it_lives() {
        let radios = radios(Availability::Ready, Availability::NoReceiver);
        assert!(radios.known("AA:BB").await);
        assert!(radios.known("ant:7").await);
        assert!(!radios.known("phone:7").await);
        // A strap in Bluetooth does not care about a missing receiver, and the other way round.
        let of = |id| radios.availability(Some(id));
        assert_eq!(of("AA:BB").await, Availability::Ready);
        assert_eq!(of("ant:7").await, Availability::NoReceiver);
        assert_eq!(of("phone:7").await, Availability::Ready);
    }

    #[tokio::test]
    async fn a_search_complains_only_about_what_helps() {
        use Availability::{NoAdapter, NoReceiver, Ready, ReceiverBlocked};
        for (bluetooth, ant, expected) in [
            (Ready, NoReceiver, Ready),
            (Ready, ReceiverBlocked, ReceiverBlocked),
            (NoAdapter, NoReceiver, NoAdapter),
            (NoAdapter, Ready, Ready),
        ] {
            let found = radios(bluetooth, ant).availability(None).await;
            assert_eq!(found, expected, "{bluetooth:?} {ant:?}");
        }
    }
}
