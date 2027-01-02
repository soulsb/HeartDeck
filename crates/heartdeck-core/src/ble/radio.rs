//! The computer's own Bluetooth, through btleplug.

use std::{
    collections::HashMap,
    pin::pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use async_trait::async_trait;
use btleplug::{
    api::{
        bleuuid::uuid_from_u16, Central, CentralEvent, CentralState, CharPropFlags, Characteristic,
        Manager as _, Peripheral as _, ScanFilter,
    },
    platform::{Adapter, Manager, Peripheral, PeripheralId},
};
use futures_util::StreamExt;
use tokio::{
    sync::{mpsc, watch, Mutex as AsyncMutex},
    task::JoinHandle,
    time::{sleep, timeout, Instant},
};

use super::{Availability, ConnectError, Device, Kind, Link, LinkEvent, Radio, ScanGuard};

const HEART_RATE_SERVICE: u16 = 0x180D;
const HEART_RATE_MEASUREMENT: u16 = 0x2A37;
const FITNESS_MACHINE_SERVICE: u16 = 0x1826;
const TREADMILL_DATA: u16 = 0x2ACD;
const BATTERY_LEVEL: u16 = 0x2A19;

/// A sensor that has been silent for this long is not offered in the list.
const RECENT: Duration = Duration::from_secs(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const GATT_TIMEOUT: Duration = Duration::from_secs(10);
const BATTERY_INTERVAL: Duration = Duration::from_secs(300);

type Seen = Arc<Mutex<HashMap<PeripheralId, Instant>>>;

/// Nothing touches Bluetooth until the first call: on macOS that is what makes the
/// permission question appear, and simulator users should never see it.
pub struct SystemRadio {
    adapter: AsyncMutex<Start>,
    scans: watch::Sender<usize>,
    /// Connections that are being made. Some adapters connect badly while they scan, and another
    /// sensor may be looked for at the same time.
    connecting: watch::Sender<usize>,
    seen: Seen,
    /// The same failure repeats every second while there is no adapter; one line is enough.
    failure_logged: AtomicBool,
}

enum Start {
    Not,
    Running(JoinHandle<btleplug::Result<Option<Adapter>>>),
    Done(Adapter),
}

impl Default for SystemRadio {
    fn default() -> Self {
        Self {
            adapter: AsyncMutex::new(Start::Not),
            scans: watch::Sender::new(0),
            connecting: watch::Sender::new(0),
            seen: Seen::default(),
            failure_logged: AtomicBool::new(false),
        }
    }
}

impl SystemRadio {
    /// Starting can take as long as the user thinks about the permission question,
    /// so it runs on the side and callers get `Starting` until it is over.
    async fn adapter(&self) -> Result<Adapter, Availability> {
        let mut start = self.adapter.lock().await;
        if let Start::Done(adapter) = &*start {
            return Ok(adapter.clone());
        }
        if matches!(*start, Start::Not) {
            *start = Start::Running(tokio::spawn(async {
                Ok(Manager::new().await?.adapters().await?.into_iter().next())
            }));
        }
        let Start::Running(task) = &mut *start else {
            unreachable!("handled above")
        };
        let Ok(result) = timeout(Duration::from_millis(300), task).await else {
            return Err(Availability::Starting);
        };
        match result {
            Ok(Ok(Some(adapter))) => {
                *start = Start::Done(adapter.clone());
                tokio::spawn(watch_adapter(
                    adapter.clone(),
                    self.scans.subscribe(),
                    self.connecting.subscribe(),
                    self.seen.clone(),
                ));
                Ok(adapter)
            }
            other => {
                // A dongle may be plugged in later, so the next call tries again.
                *start = Start::Not;
                if let Ok(Err(error)) = other {
                    if !self.failure_logged.swap(true, Ordering::Relaxed) {
                        log::warn!("Bluetooth did not start: {error}");
                    }
                }
                Err(Availability::NoAdapter)
            }
        }
    }

    async fn find(&self, id: &str) -> Option<Peripheral> {
        let adapter = self.adapter().await.ok()?;
        let all = adapter.peripherals().await.ok()?;
        all.into_iter().find(|p| p.id().to_string() == id)
    }
}

#[async_trait]
impl Radio for SystemRadio {
    async fn availability(&self, _: Option<&str>) -> Availability {
        if permission_denied() {
            return Availability::NoPermission;
        }
        let adapter = match self.adapter().await {
            Ok(adapter) => adapter,
            Err(problem) => return problem,
        };
        match adapter.adapter_state().await {
            Ok(CentralState::PoweredOn) => Availability::Ready,
            Ok(CentralState::PoweredOff) => Availability::Off,
            _ => Availability::Starting,
        }
    }

    fn scan(&self, _: Option<&str>) -> ScanGuard {
        ScanGuard::new(&self.scans)
    }

    async fn nearby(&self) -> Vec<Device> {
        let Ok(adapter) = self.adapter().await else {
            return Vec::new();
        };
        let mut devices = Vec::new();
        for peripheral in adapter.peripherals().await.unwrap_or_default() {
            let id = peripheral.id();
            let seen = self.seen.lock().unwrap().get(&id).copied();
            if seen.is_none_or(|at| at.elapsed() > RECENT) {
                continue;
            }
            let Ok(Some(properties)) = peripheral.properties().await else {
                continue;
            };
            let offers = |service| properties.services.contains(&uuid_from_u16(service));
            // Many treadmills have a Bluetooth module that tells its service only after connecting.
            let module = |name: &String| name.starts_with("FS-");
            let kind = if offers(FITNESS_MACHINE_SERVICE)
                || properties
                    .service_data
                    .contains_key(&uuid_from_u16(FITNESS_MACHINE_SERVICE))
                || properties.local_name.as_ref().is_some_and(module)
            {
                Some(Kind::Treadmill)
            } else {
                // On macOS the scan itself is filtered.
                (cfg!(target_os = "macos") || offers(HEART_RATE_SERVICE)).then_some(Kind::Heart)
            };
            if let Some(kind) = kind {
                devices.push(Device {
                    id: id.to_string(),
                    name: properties.local_name.filter(|n| !n.trim().is_empty()),
                    rssi: properties.rssi,
                    kind,
                });
            }
        }
        devices
    }

    async fn known(&self, id: &str) -> bool {
        self.find(id).await.is_some()
    }

    async fn connect(&self, id: &str, kind: Kind) -> Result<Link, ConnectError> {
        let adapter = self.adapter().await.map_err(|_| ConnectError::Failed)?;
        let peripheral = self.find(id).await.ok_or(ConnectError::Failed)?;
        let _quiet = ScanGuard::new(&self.connecting);
        let opened = open(&adapter, &peripheral, kind).await;
        if opened.is_err() {
            let _ = timeout(GATT_TIMEOUT, peripheral.disconnect()).await;
        }
        opened
    }
}

/// Turns scanning on and off and remembers when each device was last heard.
async fn watch_adapter(
    adapter: Adapter,
    mut scans: watch::Receiver<usize>,
    mut connecting: watch::Receiver<usize>,
    seen: Seen,
) {
    // Windows drops the part of the advertisement that holds the name when a filter is set.
    let filter = if cfg!(target_os = "windows") {
        ScanFilter::default()
    } else {
        ScanFilter {
            services: [HEART_RATE_SERVICE, FITNESS_MACHINE_SERVICE]
                .map(uuid_from_u16)
                .into(),
        }
    };
    let Ok(mut events) = adapter.events().await else {
        return;
    };
    let mut scanning = false;
    loop {
        let quiet = *connecting.borrow_and_update() > 0;
        let wanted = *scans.borrow_and_update() > 0 && !quiet;
        let mut retry = false;
        if wanted != scanning {
            let result = if wanted {
                adapter.start_scan(filter.clone()).await
            } else {
                adapter.stop_scan().await
            };
            // Fails while Bluetooth is off; it has to be repeated once it is back.
            retry = wanted && result.is_err();
            scanning = wanted && !retry;
        }
        let pause = sleep(if retry {
            Duration::from_secs(2)
        } else {
            Duration::MAX
        });
        let mut pause = pin!(pause);
        loop {
            tokio::select! {
                changed = scans.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    break;
                }
                changed = connecting.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    break;
                }
                _ = &mut pause => break,
                event = events.next() => match event {
                    None => return,
                    Some(CentralEvent::StateUpdate(state)) => {
                        // Switching Bluetooth off ends the scan without telling us.
                        if state != CentralState::PoweredOn {
                            let _ = adapter.stop_scan().await;
                        }
                        scanning = false;
                        break;
                    }
                    Some(
                        CentralEvent::DeviceDiscovered(id)
                        | CentralEvent::DeviceUpdated(id)
                        | CentralEvent::RssiUpdate { id, .. }
                        | CentralEvent::ServicesAdvertisement { id, .. },
                    ) => {
                        seen.lock().unwrap().insert(id, Instant::now());
                    }
                    Some(_) => {}
                }
            }
        }
    }
}

async fn open(
    adapter: &Adapter,
    peripheral: &Peripheral,
    kind: Kind,
) -> Result<Link, ConnectError> {
    let failed = |error: btleplug::Error| {
        log::warn!("the sensor did not connect: {error}");
        ConnectError::Failed
    };
    let mut central = adapter.events().await.map_err(failed)?;
    peripheral
        .connect_with_timeout(CONNECT_TIMEOUT)
        .await
        .map_err(failed)?;
    peripheral
        .discover_services_with_timeout(GATT_TIMEOUT)
        .await
        .map_err(failed)?;
    let characteristics = peripheral.characteristics();
    let find = |uuid: u16| {
        characteristics
            .iter()
            .find(|c| c.uuid == uuid_from_u16(uuid))
            .cloned()
    };
    let measurement = match kind {
        Kind::Heart => HEART_RATE_MEASUREMENT,
        Kind::Treadmill => TREADMILL_DATA,
    };
    let data = find(measurement).ok_or(ConnectError::Unsupported)?;
    let battery = find(BATTERY_LEVEL);
    let mut values = peripheral.notifications().await.map_err(failed)?;
    timeout(GATT_TIMEOUT, peripheral.subscribe(&data))
        .await
        .map_err(|_| ConnectError::Failed)?
        .map_err(failed)?;

    let (tx, events) = mpsc::channel(16);
    let peripheral = peripheral.clone();
    let worker = tokio::spawn(async move {
        let battery_reader = battery
            .map(|battery| tokio::spawn(read_battery(peripheral.clone(), battery, tx.clone())));
        let id = peripheral.id();
        loop {
            let event = tokio::select! {
                _ = tx.closed() => break,
                event = central.next() => match event {
                    Some(CentralEvent::DeviceDisconnected(gone)) if gone == id => break,
                    None => break,
                    Some(_) => continue,
                },
                value = values.next() => match value {
                    None => break,
                    Some(value) if value.uuid == uuid_from_u16(measurement) => {
                        LinkEvent::Data(value.value)
                    }
                    Some(value) if value.uuid == uuid_from_u16(BATTERY_LEVEL) => {
                        match value.value.first() {
                            Some(percent) => LinkEvent::Battery(*percent),
                            None => continue,
                        }
                    }
                    Some(_) => continue,
                },
            };
            if tx.send(event).await.is_err() {
                break;
            }
        }
        if let Some(reader) = battery_reader {
            reader.abort();
        }
        let _ = timeout(GATT_TIMEOUT, peripheral.disconnect()).await;
    });
    Ok(Link { events, worker })
}

/// Many sensors only answer when asked, so notifications alone are not enough.
async fn read_battery(
    peripheral: Peripheral,
    battery: Characteristic,
    out: mpsc::Sender<LinkEvent>,
) {
    if battery.properties.contains(CharPropFlags::NOTIFY) {
        let _ = timeout(GATT_TIMEOUT, peripheral.subscribe(&battery)).await;
    }
    loop {
        if let Ok(Ok(value)) = timeout(GATT_TIMEOUT, peripheral.read(&battery)).await {
            if let Some(percent) = value.first() {
                if out.send(LinkEvent::Battery(*percent)).await.is_err() {
                    return;
                }
            }
        }
        sleep(BATTERY_INTERVAL).await;
    }
}

#[cfg(target_os = "macos")]
fn permission_denied() -> bool {
    use objc2_core_bluetooth::{CBManager, CBManagerAuthorization};
    // SAFETY: a class property without preconditions.
    let status = unsafe { CBManager::authorization_class() };
    status == CBManagerAuthorization::Denied || status == CBManagerAuthorization::Restricted
}

#[cfg(not(target_os = "macos"))]
fn permission_denied() -> bool {
    false
}
