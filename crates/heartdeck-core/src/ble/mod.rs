//! Bluetooth sensors: finding them, staying connected, getting back after a loss.
//!
//! The rules live here and are tested against a fake radio; [`radio`] is the real one.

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
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Ready,
    /// The system has not answered yet, for example the permission question is on screen.
    Starting,
    Off,
    NoAdapter,
    NoPermission,
}

impl Availability {
    fn problem(self) -> Option<Status> {
        match self {
            Self::Ready | Self::Starting => None,
            Self::Off => Some(Status::BluetoothOff),
            Self::NoAdapter => Some(Status::NoAdapter),
            Self::NoPermission => Some(Status::NoPermission),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Device {
    pub id: String,
    pub name: Option<String>,
    /// Signal strength in dBm.
    pub rssi: Option<i16>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LinkEvent {
    /// Raw Heart Rate Measurement bytes.
    Heart(Vec<u8>),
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
    /// Connected, but there is no heart rate service.
    Unsupported,
}

/// Counts users: the radio scans while at least one of these exists.
pub struct ScanGuard(watch::Sender<usize>);

impl ScanGuard {
    pub fn new(users: &watch::Sender<usize>) -> Self {
        users.send_modify(|n| *n += 1);
        Self(users.clone())
    }
}

impl Drop for ScanGuard {
    fn drop(&mut self) {
        self.0.send_modify(|n| *n -= 1);
    }
}

#[async_trait]
pub trait Radio: Send + Sync + 'static {
    async fn availability(&self) -> Availability;
    fn scan(&self) -> ScanGuard;
    /// Heart rate sensors that were heard from recently.
    async fn nearby(&self) -> Vec<Device>;
    /// Whether [`Radio::connect`] can be tried with this id.
    async fn known(&self, id: &str) -> bool;
    async fn connect(&self, id: &str) -> Result<Link, ConnectError>;
}

const POLL: Duration = Duration::from_millis(500);
/// How long to look before telling the user that the sensor is not there.
const PATIENCE: Duration = Duration::from_secs(15);
const RETRY_PAUSE: Duration = Duration::from_secs(3);
/// Sensors send a packet every second. After this long the last number is no longer current.
const STALE: Duration = Duration::from_secs(5);
/// After this long without packets the connection is considered dead even if the system
/// has not noticed.
const SILENT: Duration = Duration::from_secs(20);

/// Keeps one sensor connected until cancelled.
pub(crate) async fn run(
    radio: &dyn Radio,
    id: &str,
    publisher: Publisher,
    cancel: CancellationToken,
) {
    // Everything but a live link is dropped on the spot; the link gets a proper goodbye.
    let mut session = Session {
        radio,
        id,
        publisher,
        had_pulse: false,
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
        session.publisher.status(Status::Reconnecting);
    }
}

struct Session<'a> {
    radio: &'a dyn Radio,
    id: &'a str,
    publisher: Publisher,
    had_pulse: bool,
    failures: u32,
}

impl Session<'_> {
    /// The user has seen a heart rate already: whatever goes wrong now is a lost connection,
    /// not a failed search.
    fn working_on(&self, status: Status) {
        self.publisher.status(if self.had_pulse {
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
            match self.radio.connect(self.id).await {
                Ok(link) => {
                    self.failures = 0;
                    return link;
                }
                Err(ConnectError::Unsupported) => self.publisher.status(Status::Unsupported),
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
        let _scan = self.radio.scan();
        let mut since = Instant::now();
        loop {
            if let Some(problem) = self.radio.availability().await.problem() {
                self.publisher.status(problem);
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
            let wait = if stale { SILENT } else { STALE };
            let deadline = last_packet + wait;
            match tokio::time::timeout_at(deadline, link.events.recv()).await {
                Ok(Some(LinkEvent::Heart(bytes))) => {
                    if let Ok(m) = hrs::parse(&bytes) {
                        last_packet = Instant::now();
                        stale = false;
                        self.had_pulse = true;
                        self.publisher.measurement(m);
                    }
                }
                Ok(Some(LinkEvent::Battery(percent))) => self.publisher.battery(percent),
                Ok(None) => return,
                Err(_) if stale => return,
                Err(_) => {
                    stale = true;
                    self.working_on(Status::Connecting);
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
    let scan = radio.scan();
    let start = Instant::now();
    while start.elapsed() < SEARCH_TIME {
        let problem = radio.availability().await.problem();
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
