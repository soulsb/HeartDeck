//! Bluetooth sensors: finding them, staying connected, getting back after a loss.
//!
//! The rules live here and are tested against a fake radio; [`radio`] is the real one. Sensors that
//! come another way, over ANT+ or through a phone, are radios too, see [`crate::radios`].

pub mod radio;

use std::time::Duration;

use async_trait::async_trait;
use serde::Serialize;
use tokio::{
    sync::{mpsc, watch},
    task::JoinHandle,
    time::{sleep, timeout, Instant},
};
use tokio_util::sync::CancellationToken;

use crate::{
    hrs,
    state::{Publisher, Status},
    treadmill,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Ready,
    /// The system has not answered yet, for example the permission question is on screen.
    Starting,
    Off,
    NoAdapter,
    NoPermission,
    /// The ANT+ receiver is not plugged in.
    NoReceiver,
    /// The ANT+ receiver is there but cannot be opened.
    ReceiverBlocked,
}

impl Availability {
    fn problem(self) -> Option<Status> {
        match self {
            Self::Ready | Self::Starting => None,
            Self::Off => Some(Status::BluetoothOff),
            Self::NoAdapter => Some(Status::NoAdapter),
            Self::NoPermission => Some(Status::NoPermission),
            Self::NoReceiver => Some(Status::NoReceiver),
            Self::ReceiverBlocked => Some(Status::ReceiverBlocked),
        }
    }
}

/// What a device measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Heart,
    Treadmill,
}

impl Kind {
    /// After this long without packets the connection is considered dead even if the system
    /// has not noticed. A treadmill that stands may have nothing to say.
    fn silent(self) -> Duration {
        match self {
            Self::Heart => Duration::from_secs(20),
            Self::Treadmill => Duration::from_secs(600),
        }
    }
}

/// Takes what a device says.
pub(crate) trait Listener: Send + Sync {
    const KIND: Kind;
    fn status(&self, status: Status);
    /// Raw bytes of a measurement. Tells whether they make sense.
    fn packet(&self, bytes: &[u8]) -> bool;
    fn battery(&self, percent: u8);
}

impl Listener for Publisher {
    const KIND: Kind = Kind::Heart;
    fn status(&self, status: Status) {
        Publisher::status(self, status);
    }
    fn packet(&self, bytes: &[u8]) -> bool {
        let parsed = hrs::parse(bytes);
        let fine = parsed.is_ok();
        if let Ok(measurement) = parsed {
            self.measurement(measurement);
        }
        fine
    }
    fn battery(&self, percent: u8) {
        Publisher::battery(self, percent);
    }
}

impl Listener for treadmill::Publisher {
    const KIND: Kind = Kind::Treadmill;
    fn status(&self, status: Status) {
        treadmill::Publisher::status(self, status);
    }
    fn packet(&self, bytes: &[u8]) -> bool {
        treadmill::Publisher::packet(self, bytes)
    }
    fn battery(&self, _: u8) {}
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Device {
    pub id: String,
    pub name: Option<String>,
    /// Signal strength in dBm.
    pub rssi: Option<i16>,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LinkEvent {
    /// Raw bytes of a measurement.
    Data(Vec<u8>),
    Battery(u8),
}

/// A live connection. `events` ends when the sensor disconnects.
pub struct Link {
    pub events: mpsc::Receiver<LinkEvent>,
    /// Finishes after the radio has let go of the sensor.
    pub worker: JoinHandle<()>,
}

impl Link {
    async fn close(self) {
        drop(self.events);
        let _ = timeout(Duration::from_secs(5), self.worker).await;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectError {
    Failed,
    /// Connected, but it does not measure what it should.
    Unsupported,
}

/// Counts users: the radio scans while at least one of these exists.
pub struct ScanGuard(Vec<watch::Sender<usize>>);

impl ScanGuard {
    pub fn new(users: &watch::Sender<usize>) -> Self {
        users.send_modify(|n| *n += 1);
        Self(vec![users.clone()])
    }

    /// For a radio that has nothing to switch on.
    pub fn nothing() -> Self {
        Self(Vec::new())
    }

    /// Holds what both hold.
    pub fn and(mut self, mut other: Self) -> Self {
        self.0.append(&mut other.0);
        self
    }
}

impl Drop for ScanGuard {
    fn drop(&mut self) {
        for users in &self.0 {
            users.send_modify(|n| *n -= 1);
        }
    }
}

#[async_trait]
pub trait Radio: Send + Sync + 'static {
    /// Whether the sensor with this id can be reached at all, or any sensor without an id.
    async fn availability(&self, id: Option<&str>) -> Availability;
    /// Listens for the sensor with this id, or for all without one.
    fn scan(&self, id: Option<&str>) -> ScanGuard;
    /// Sensors and treadmills that were heard from recently.
    async fn nearby(&self) -> Vec<Device>;
    /// Whether [`Radio::connect`] can be tried with this id.
    async fn known(&self, id: &str) -> bool;
    async fn connect(&self, id: &str, kind: Kind) -> Result<Link, ConnectError>;
}

const POLL: Duration = Duration::from_millis(500);
/// How long to look before telling the user that the sensor is not there.
const PATIENCE: Duration = Duration::from_secs(15);
const RETRY_PAUSE: Duration = Duration::from_secs(3);
/// Sensors send a packet every second. After this long the last number is no longer current.
const STALE: Duration = Duration::from_secs(5);

/// Keeps one device connected until cancelled.
pub(crate) async fn run<L: Listener>(
    radio: &dyn Radio,
    id: &str,
    listener: L,
    cancel: CancellationToken,
) {
    // Everything but a live link is dropped on the spot; the link gets a proper goodbye.
    let mut session = Session {
        radio,
        id,
        listener,
        had_data: false,
        failures: 0,
    };
    loop {
        let link = tokio::select! {
            _ = cancel.cancelled() => return,
            link = session.establish() => link,
        };
        let mut link = link;
        tokio::select! {
            _ = cancel.cancelled() => {}
            _ = session.listen(&mut link) => {}
        }
        link.close().await;
        if cancel.is_cancelled() {
            return;
        }
        session.listener.status(Status::Reconnecting);
    }
}

struct Session<'a, L> {
    radio: &'a dyn Radio,
    id: &'a str,
    listener: L,
    had_data: bool,
    failures: u32,
}

impl<L: Listener> Session<'_, L> {
    /// The user has seen a value already: whatever goes wrong now is a lost connection,
    /// not a failed search.
    fn working_on(&self, status: Status) {
        self.listener.status(if self.had_data {
            Status::Reconnecting
        } else {
            status
        });
    }

    async fn establish(&mut self) -> Link {
        loop {
            self.find().await;
            // `find` has stopped scanning: some adapters connect badly while they scan.
            if self.failures == 0 {
                self.working_on(Status::Connecting);
            }
            match self.radio.connect(self.id, L::KIND).await {
                Ok(link) => {
                    self.failures = 0;
                    return link;
                }
                Err(ConnectError::Unsupported) => self.listener.status(Status::Unsupported),
                Err(ConnectError::Failed) => {
                    self.failures += 1;
                    if self.failures >= 2 {
                        self.working_on(Status::NotFound);
                    }
                }
            }
            sleep(RETRY_PAUSE).await;
        }
    }

    async fn find(&self) {
        let _scan = self.radio.scan(Some(self.id));
        let mut since = Instant::now();
        loop {
            if let Some(problem) = self.radio.availability(Some(self.id)).await.problem() {
                self.listener.status(problem);
                since = Instant::now();
            } else if self.radio.known(self.id).await {
                return;
            } else if since.elapsed() >= PATIENCE {
                self.working_on(Status::NotFound);
            } else {
                self.working_on(Status::Searching);
            }
            sleep(POLL).await;
        }
    }

    /// Returns when the link is dead.
    async fn listen(&mut self, link: &mut Link) {
        let mut last_packet = Instant::now();
        let mut stale = false;
        loop {
            let wait = if stale { L::KIND.silent() } else { STALE };
            let deadline = last_packet + wait;
            match tokio::time::timeout_at(deadline, link.events.recv()).await {
                Ok(Some(LinkEvent::Data(bytes))) => {
                    if self.listener.packet(&bytes) {
                        last_packet = Instant::now();
                        stale = false;
                        self.had_data = true;
                    }
                }
                Ok(Some(LinkEvent::Battery(percent))) => self.listener.battery(percent),
                Ok(None) => return,
                Err(_) if stale => return,
                Err(_) => {
                    stale = true;
                    if L::KIND == Kind::Heart {
                        self.working_on(Status::Connecting);
                    }
                }
            }
        }
    }
}

/// What the "find a sensor" list shows.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct Search {
    pub active: bool,
    /// Set when Bluetooth itself cannot be used.
    pub problem: Option<Status>,
    pub devices: Vec<Device>,
}

/// Long enough to put the strap on, short enough not to scan all evening.
const SEARCH_TIME: Duration = Duration::from_secs(60);

pub(crate) async fn search(radio: &dyn Radio, out: &watch::Sender<Search>) {
    out.send_replace(Search {
        active: true,
        ..Search::default()
    });
    let scan = radio.scan(None);
    let start = Instant::now();
    while start.elapsed() < SEARCH_TIME {
        let problem = radio.availability(None).await.problem();
        let mut devices = radio.nearby().await;
        // A stable order: a list that jumps with the signal strength is hard to click.
        devices.sort_by(|a, b| {
            (a.name.is_none(), &a.name, &a.id).cmp(&(b.name.is_none(), &b.name, &b.id))
        });
        let next = Search {
            active: true,
            problem,
            devices,
        };
        out.send_if_modified(|current| {
            let changed = *current != next;
            *current = next;
            changed
        });
        sleep(POLL).await;
    }
    drop(scan);
    out.send_modify(|s| s.active = false);
}

#[cfg(test)]
mod tests;
