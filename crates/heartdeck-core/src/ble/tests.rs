use std::sync::{Arc, Mutex};

use super::*;
use crate::{
    engine::Engine,
    settings::Source,
    state::{HrState, SourceKind},
};

/// A radio with one sensor, "strap", controlled by the test.
struct FakeRadio {
    availability: Mutex<Availability>,
    present: Mutex<bool>,
    result: Mutex<Result<(), ConnectError>>,
    link: Mutex<Option<mpsc::Sender<LinkEvent>>>,
    scans: watch::Sender<usize>,
    connects: Mutex<u32>,
    /// Connections made while there was one already. Real sensors refuse those.
    doubles: Mutex<u32>,
}

impl FakeRadio {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            availability: Mutex::new(Availability::Ready),
            present: Mutex::new(true),
            result: Mutex::new(Ok(())),
            link: Mutex::new(None),
            scans: watch::Sender::new(0),
            connects: Mutex::new(0),
            doubles: Mutex::new(0),
        })
    }

    async fn send(&self, event: LinkEvent) {
        let link = self.link.lock().unwrap().clone();
        link.expect("connected").send(event).await.unwrap();
    }

    async fn beat(&self, bpm: u8) {
        self.send(LinkEvent::Data(vec![0, bpm])).await;
    }

    fn drop_link(&self) {
        *self.link.lock().unwrap() = None;
    }

    fn connects(&self) -> u32 {
        *self.connects.lock().unwrap()
    }
}

#[async_trait]
impl Radio for FakeRadio {
    async fn availability(&self, _: Option<&str>) -> Availability {
        *self.availability.lock().unwrap()
    }
    fn scan(&self, _: Option<&str>) -> ScanGuard {
        ScanGuard::new(&self.scans)
    }
    async fn nearby(&self) -> Vec<Device> {
        if !*self.present.lock().unwrap() {
            return Vec::new();
        }
        vec![Device {
            id: "strap".into(),
            name: Some("HRM 1".into()),
            rssi: Some(-50),
            kind: Kind::Heart,
        }]
    }
    async fn known(&self, id: &str) -> bool {
        id == "strap" && *self.present.lock().unwrap()
    }
    async fn connect(&self, _: &str, _: Kind) -> Result<Link, ConnectError> {
        *self.connects.lock().unwrap() += 1;
        (*self.result.lock().unwrap())?;
        let old = self.link.lock().unwrap().clone();
        if old.is_some_and(|link| !link.is_closed()) {
            *self.doubles.lock().unwrap() += 1;
        }
        let (tx, events) = mpsc::channel(8);
        *self.link.lock().unwrap() = Some(tx);
        Ok(Link {
            events,
            worker: tokio::spawn(async {}),
        })
    }
}

struct Bench {
    radio: Arc<FakeRadio>,
    engine: Engine,
    state: watch::Receiver<HrState>,
}

impl Bench {
    fn new() -> Self {
        let radio = FakeRadio::new();
        let engine = Engine::new(tokio::runtime::Handle::current(), radio.clone());
        let state = engine.subscribe();
        Self {
            radio,
            engine,
            state,
        }
    }

    fn start(&mut self) {
        self.engine.set_source(Some(Source::Bluetooth {
            id: "strap".into(),
            name: "HRM 1".into(),
        }));
    }

    /// Fails instead of hanging when the state never comes.
    async fn until(&mut self, status: Status) -> HrState {
        let wait = self.state.wait_for(|s| s.status == status);
        match timeout(Duration::from_secs(300), wait).await {
            Ok(state) => state.unwrap().clone(),
            Err(_) => panic!("never reached {status:?}"),
        }
    }

    async fn linked(&self) {
        while self.radio.link.lock().unwrap().is_none() {
            sleep(Duration::from_millis(10)).await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn connects_and_shows_pulse_and_battery() {
    let mut b = Bench::new();
    b.start();
    b.linked().await;
    assert_eq!(*b.radio.scans.borrow(), 0, "no scanning while connected");
    b.radio.send(LinkEvent::Battery(90)).await;
    b.radio.beat(72).await;
    let s = b.until(Status::Connected).await;
    assert_eq!((s.bpm, s.battery), (Some(72), Some(90)));
    assert_eq!(s.source, Some(SourceKind::Bluetooth));
    assert_eq!(s.device.as_deref(), Some("HRM 1"));
}

#[tokio::test(start_paused = true)]
async fn returns_by_itself_after_the_strap_was_taken_off() {
    let mut b = Bench::new();
    b.start();
    b.linked().await;
    b.radio.beat(72).await;
    b.until(Status::Connected).await;

    *b.radio.present.lock().unwrap() = false;
    b.radio.drop_link();
    assert_eq!(b.until(Status::Reconnecting).await.bpm, None);
    // Even after a long break it is still a lost connection, not a failed search.
    sleep(Duration::from_secs(3600)).await;
    assert_eq!(b.state.borrow().status, Status::Reconnecting);

    *b.radio.present.lock().unwrap() = true;
    b.linked().await;
    b.radio.beat(75).await;
    assert_eq!(b.until(Status::Connected).await.bpm, Some(75));
}

#[tokio::test(start_paused = true)]
async fn missing_sensor_is_reported_and_still_awaited() {
    let mut b = Bench::new();
    *b.radio.present.lock().unwrap() = false;
    b.start();
    b.until(Status::Searching).await;
    b.until(Status::NotFound).await;
    *b.radio.present.lock().unwrap() = true;
    b.linked().await;
    b.radio.beat(70).await;
    b.until(Status::Connected).await;
}

#[tokio::test(start_paused = true)]
async fn bluetooth_problems_have_their_own_states() {
    for (availability, status) in [
        (Availability::Off, Status::BluetoothOff),
        (Availability::NoPermission, Status::NoPermission),
        (Availability::NoAdapter, Status::NoAdapter),
    ] {
        let mut b = Bench::new();
        *b.radio.availability.lock().unwrap() = availability;
        b.start();
        b.until(status).await;
        assert_eq!(b.radio.connects(), 0);
        *b.radio.availability.lock().unwrap() = Availability::Ready;
        b.linked().await;
    }
}

#[tokio::test(start_paused = true)]
async fn silence_hides_the_number_and_then_reconnects() {
    let mut b = Bench::new();
    b.start();
    b.linked().await;
    b.radio.beat(72).await;
    b.until(Status::Connected).await;
    // The link is open, but nothing arrives.
    let start = Instant::now();
    assert_eq!(b.until(Status::Reconnecting).await.bpm, None);
    assert!(start.elapsed() <= Duration::from_secs(6));
    assert_eq!(b.radio.connects(), 1);
    sleep(Duration::from_secs(30)).await;
    assert!(b.radio.connects() >= 2);
}

#[tokio::test(start_paused = true)]
async fn failed_connections_are_retried_without_a_storm() {
    let mut b = Bench::new();
    *b.radio.result.lock().unwrap() = Err(ConnectError::Failed);
    b.start();
    b.until(Status::NotFound).await;
    sleep(Duration::from_secs(60)).await;
    let connects = b.radio.connects();
    assert!((10..=30).contains(&connects), "{connects}");
    *b.radio.result.lock().unwrap() = Ok(());
    b.linked().await;
}

#[tokio::test(start_paused = true)]
async fn a_device_without_heart_rate_is_named_as_such() {
    let mut b = Bench::new();
    *b.radio.result.lock().unwrap() = Err(ConnectError::Unsupported);
    b.start();
    b.until(Status::Unsupported).await;
}

#[tokio::test(start_paused = true)]
async fn turning_off_closes_the_link() {
    let mut b = Bench::new();
    b.start();
    b.linked().await;
    b.radio.beat(72).await;
    b.until(Status::Connected).await;
    b.engine.set_source(None);
    b.until(Status::Idle).await;
    let link = b.radio.link.lock().unwrap().clone().unwrap();
    assert!(link.is_closed());
    assert_eq!(*b.radio.scans.borrow(), 0);
}

#[tokio::test(start_paused = true)]
async fn search_lists_sensors_and_stops_by_itself() {
    let mut b = Bench::new();
    let mut search = b.engine.subscribe_search();
    b.engine.set_searching(true);
    let found = search.wait_for(|s| !s.devices.is_empty()).await.unwrap();
    assert_eq!(found.devices[0].id, "strap");
    drop(found);
    assert_eq!(*b.radio.scans.borrow(), 1);
    let done = search.wait_for(|s| !s.active).await.unwrap();
    assert_eq!(done.devices.len(), 1, "the list stays usable");
    drop(done);
    assert_eq!(*b.radio.scans.borrow(), 0);

    b.engine.set_searching(true);
    search.wait_for(|s| s.active).await.unwrap();
    b.engine.set_searching(false);
    search.wait_for(|s| !s.active).await.unwrap();
    sleep(Duration::from_secs(1)).await;
    assert_eq!(*b.radio.scans.borrow(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_sensor_changes_its_place_without_a_second_connection() {
    let mut b = Bench::new();
    let strap = || Source::Bluetooth {
        id: "strap".into(),
        name: "HRM 1".into(),
    };
    let extra = || crate::engine::Extra {
        id: "strap".into(),
        source: strap(),
        max_hr: 180,
    };
    let mut members = b.engine.subscribe_members();
    b.engine.switch(None, vec![extra()]);
    for round in 1..=3 {
        while b.radio.connects() < round * 2 - 1 {
            sleep(POLL).await;
        }
        sleep(POLL).await;
        b.radio.beat(90).await;
        let heart = |m: &Vec<crate::engine::Member>| m.len() == 1 && m[0].heart.bpm == Some(90);
        members.wait_for(heart).await.unwrap();

        b.engine.switch(Some(strap()), Vec::new());
        while b.radio.connects() < round * 2 {
            sleep(POLL).await;
        }
        sleep(POLL).await;
        b.radio.beat(91).await;
        assert_eq!(b.until(Status::Connected).await.bpm, Some(91));
        b.engine.switch(None, vec![extra()]);
    }
    assert_eq!(*b.radio.doubles.lock().unwrap(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_treadmill_that_stands_still_stays_connected() {
    use crate::treadmill::{encode, Packet};
    let mut b = Bench::new();
    let mut belt = b.engine.subscribe_belt();
    b.engine.set_treadmill(Some(Source::Bluetooth {
        id: "strap".into(),
        name: "N5".into(),
    }));
    b.linked().await;
    let packet = Packet {
        speed: Some(8.5),
        ..Packet::default()
    };
    b.radio.send(LinkEvent::Data(encode(&packet))).await;
    belt.wait_for(|b| b.speed == Some(8.5)).await.unwrap();
    sleep(Duration::from_secs(300)).await;
    assert_eq!(b.radio.connects(), 1);
    assert_eq!(belt.borrow().status, Status::Connected);
    b.radio.drop_link();
    let lost = belt.wait_for(|b| b.status != Status::Connected).await;
    assert_eq!(lost.unwrap().speed, None);
}
