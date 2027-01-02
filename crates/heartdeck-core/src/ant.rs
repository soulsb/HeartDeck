//! ANT+ heart rate monitors, through a USB receiver.
//!
//! The receiver runs in its scanning mode: one channel hears every monitor nearby, so several
//! people need no more than one receiver. It is only open while somebody looks for a monitor or
//! listens to one, and other programs can have it the rest of the time.

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use async_trait::async_trait;
use nusb::{
    descriptors::TransferType,
    transfer::{Buffer, Bulk, Direction, In, Out},
    Endpoint,
};
use tokio::{
    sync::{mpsc, watch},
    time::{sleep, timeout, Instant},
};

use crate::{
    ble::{Availability, ConnectError, Device, Kind, Link, LinkEvent, Radio, ScanGuard},
    hrs::{self, Measurement},
    radios::ANT,
};

const VENDOR: u16 = 0x0FCF;
/// ANTUSB2 and ANTUSB-m, also sold under the names of Garmin, Suunto and others.
const PRODUCTS: [u16; 2] = [0x1008, 0x1009];

/// The key of the ANT+ network. The same for all devices and printed in many open programs.
const NETWORK_KEY: [u8; 8] = [0xB9, 0xA5, 0x21, 0xFB, 0xBD, 0x72, 0xC3, 0x45];
/// 2457 MHz, as an offset from 2400.
const FREQUENCY: u8 = 57;
const HEART_RATE_MONITOR: u8 = 120;

const SYNC: u8 = 0xA4;
const RESPONSE: u8 = 0x40;
const ASSIGN_CHANNEL: u8 = 0x42;
const CHANNEL_FREQUENCY: u8 = 0x45;
const NETWORK: u8 = 0x46;
const RESET: u8 = 0x4A;
const BROADCAST: u8 = 0x4E;
const CHANNEL_ID: u8 = 0x51;
const SCAN: u8 = 0x5B;
const EXTENDED_MESSAGES: u8 = 0x66;

/// A monitor that has been silent for this long is not offered in the list.
const RECENT: Duration = Duration::from_secs(20);
const LOOK_AGAIN: Duration = Duration::from_secs(2);
const ANSWER: Duration = Duration::from_millis(500);

fn message(id: u8, payload: &[u8]) -> Vec<u8> {
    let mut bytes = vec![SYNC, payload.len() as u8, id];
    bytes.extend(payload);
    bytes.push(bytes.iter().fold(0, |sum, byte| sum ^ byte));
    bytes
}

/// Cuts the stream of bytes into messages. Damaged ones are skipped.
#[derive(Default)]
struct Reader(Vec<u8>);

impl Reader {
    fn feed(&mut self, bytes: &[u8]) {
        self.0.extend(bytes);
    }

    fn next(&mut self) -> Option<(u8, Vec<u8>)> {
        loop {
            let start = self.0.iter().position(|byte| *byte == SYNC);
            self.0.drain(..start.unwrap_or(self.0.len()));
            let whole = usize::from(*self.0.get(1)?) + 4;
            if whole > 64 {
                self.0.remove(0);
                continue;
            }
            let bytes = self.0.get(..whole)?;
            if bytes.iter().fold(0, |sum, byte| sum ^ byte) != 0 {
                self.0.remove(0);
                continue;
            }
            let found = (bytes[2], bytes[3..whole - 1].to_vec());
            self.0.drain(..whole);
            return Some(found);
        }
    }
}

/// What one monitor has said so far.
#[derive(Default)]
struct Monitor {
    beat: Option<(u8, u16)>,
    first: Option<u8>,
    /// Old monitors have no pages: there the first byte means nothing.
    pages: bool,
}

impl Monitor {
    /// Nothing for a message that repeats the last beat: monitors send four messages a second.
    fn hear(&mut self, data: [u8; 8]) -> Vec<LinkEvent> {
        let mut events = Vec::new();
        let first = *self.first.get_or_insert(data[0]);
        self.pages |= (first ^ data[0]) & 0x80 != 0;
        if self.pages && data[0] & 0x7F == 7 && data[1] <= 100 {
            events.push(LinkEvent::Battery(data[1]));
        }
        let (time, count, bpm) = (u16::from_le_bytes([data[4], data[5]]), data[6], data[7]);
        let before = self.beat.replace((count, time));
        if before.is_some_and(|(old, _)| old == count) {
            return events;
        }
        let rr_ms = match before {
            // After a missed beat the time between the last two is not known.
            Some((old, at)) if count.wrapping_sub(old) == 1 => {
                let units = u32::from(time.wrapping_sub(at));
                vec![((units * 1000 + 512) / 1024) as u16]
            }
            _ => Vec::new(),
        };
        events.push(LinkEvent::Data(hrs::encode(&Measurement {
            bpm: bpm.into(),
            contact: None,
            energy_kj: None,
            rr_ms: rr_ms.into_iter().filter(|ms| *ms >= 200).collect(),
        })));
        events
    }
}

/// The number of the monitor and its eight bytes.
fn broadcast(payload: &[u8]) -> Option<(u32, [u8; 8])> {
    let data: [u8; 8] = payload.get(1..9)?.try_into().ok()?;
    // The flag says that the number of the sender follows.
    let [flag, low, high, kind, transmission] = payload.get(9..14)? else {
        return None;
    };
    if flag & 0x80 == 0 || kind & 0x7F != HEART_RATE_MONITOR {
        return None;
    }
    // Four bits more, for a world with more than 65535 monitors.
    let more = u32::from(transmission >> 4) << 16;
    Some((more | u32::from(u16::from_le_bytes([*low, *high])), data))
}

#[derive(Default)]
struct Air {
    heard: HashMap<String, (Instant, Monitor)>,
    links: Vec<(String, mpsc::Sender<LinkEvent>)>,
}

impl Air {
    fn hear(&mut self, number: u32, data: [u8; 8]) {
        let id = format!("{ANT}{number}");
        let now = Instant::now();
        let (at, monitor) = self
            .heard
            .entry(id.clone())
            .or_insert((now, Monitor::default()));
        *at = now;
        let events = monitor.hear(data);
        self.links.retain(|(_, link)| !link.is_closed());
        for (_, link) in self.links.iter().filter(|(wanted, _)| *wanted == id) {
            for event in &events {
                let _ = link.try_send(event.clone());
            }
        }
    }
}

struct Shared {
    users: watch::Sender<usize>,
    state: watch::Sender<Availability>,
    air: Mutex<Air>,
}

pub struct AntRadio {
    shared: Arc<Shared>,
    started: AtomicBool,
}

impl Default for AntRadio {
    fn default() -> Self {
        Self {
            shared: Arc::new(Shared {
                users: watch::Sender::new(0),
                state: watch::Sender::new(Availability::Starting),
                air: Mutex::default(),
            }),
            started: AtomicBool::new(false),
        }
    }
}

#[async_trait]
impl Radio for AntRadio {
    async fn availability(&self, _: Option<&str>) -> Availability {
        *self.shared.state.borrow()
    }

    fn scan(&self, _: Option<&str>) -> ScanGuard {
        if !self.started.swap(true, Ordering::Relaxed) {
            tokio::spawn(work(self.shared.clone()));
        }
        ScanGuard::new(&self.shared.users)
    }

    async fn nearby(&self) -> Vec<Device> {
        let air = self.shared.air.lock().unwrap();
        let recent = air
            .heard
            .iter()
            .filter(|(_, (at, _))| at.elapsed() < RECENT);
        recent
            .map(|(id, _)| Device {
                id: id.clone(),
                name: Some(format!("ANT+ {}", &id[ANT.len()..])),
                rssi: None,
                kind: Kind::Heart,
            })
            .collect()
    }

    async fn known(&self, id: &str) -> bool {
        let air = self.shared.air.lock().unwrap();
        air.heard
            .get(id)
            .is_some_and(|(at, _)| at.elapsed() < RECENT)
    }

    async fn connect(&self, id: &str, kind: Kind) -> Result<Link, ConnectError> {
        if kind != Kind::Heart {
            return Err(ConnectError::Unsupported);
        }
        let (link, events) = mpsc::channel(16);
        self.shared
            .air
            .lock()
            .unwrap()
            .links
            .push((id.into(), link.clone()));
        let open = self.scan(Some(id));
        let worker = tokio::spawn(async move {
            link.closed().await;
            drop(open);
        });
        Ok(Link { events, worker })
    }
}

/// The two pipes of a receiver.
#[async_trait]
trait Port: Send {
    async fn send(&mut self, bytes: Vec<u8>) -> Result<(), String>;
    async fn receive(&mut self) -> Result<Vec<u8>, String>;
}

struct Stick {
    input: Endpoint<Bulk, In>,
    output: Endpoint<Bulk, Out>,
}

/// `None` without a receiver.
async fn open() -> Option<Result<Stick, String>> {
    let mut devices = nusb::list_devices().await.ok()?;
    let ours = |d: &nusb::DeviceInfo| d.vendor_id() == VENDOR && PRODUCTS.contains(&d.product_id());
    let info = devices.find(ours)?;
    let opened = async {
        let device = info.open().await.map_err(|e| e.to_string())?;
        let interface = device.detach_and_claim_interface(0).await;
        let interface = interface.map_err(|e| e.to_string())?;
        let about = interface.descriptor().ok_or("no description")?;
        let pipe = |direction| {
            let mut pipes = about.endpoints();
            let fits = pipes.find(|pipe| {
                pipe.direction() == direction && pipe.transfer_type() == TransferType::Bulk
            });
            fits.map(|pipe| pipe.address()).ok_or("no pipe")
        };
        let (input, output) = (pipe(Direction::In)?, pipe(Direction::Out)?);
        Ok(Stick {
            input: interface.endpoint(input).map_err(|e| e.to_string())?,
            output: interface.endpoint(output).map_err(|e| e.to_string())?,
        })
    };
    Some(opened.await)
}

#[async_trait]
impl Port for Stick {
    async fn send(&mut self, bytes: Vec<u8>) -> Result<(), String> {
        self.output.submit(bytes.into());
        let sent = timeout(Duration::from_secs(1), self.output.next_complete()).await;
        let sent = sent.map_err(|_| "the receiver does not answer")?;
        sent.status.map_err(|e| e.to_string())
    }

    async fn receive(&mut self) -> Result<Vec<u8>, String> {
        // Stays valid when the caller stops waiting: the transfer goes on.
        if self.input.pending() == 0 {
            self.input.submit(Buffer::new(64));
        }
        let got = self.input.next_complete().await;
        got.status.map_err(|e| e.to_string())?;
        Ok(got.buffer.into_vec())
    }
}

/// Opens the receiver while it is needed, and again after it was pulled out.
async fn work(shared: Arc<Shared>) {
    let mut users = shared.users.subscribe();
    let mut logged = false;
    loop {
        if users.wait_for(|users| *users > 0).await.map(drop).is_err() {
            return;
        }
        match open().await {
            None => {
                shared.state.send_replace(Availability::NoReceiver);
            }
            Some(Ok(mut stick)) => {
                let result = listen(&mut stick, &shared, &mut users).await;
                if let Err(error) = result {
                    log::warn!("the ANT+ receiver stopped: {error}");
                    shared.state.send_replace(Availability::Starting);
                } else {
                    // Closed because nobody needs it. Still fine for the next time.
                    continue;
                }
            }
            Some(Err(error)) => {
                if !logged {
                    log::warn!("the ANT+ receiver does not open: {error}");
                    logged = true;
                }
                shared.state.send_replace(Availability::ReceiverBlocked);
            }
        }
        sleep(LOOK_AGAIN).await;
    }
}

async fn unused(users: &mut watch::Receiver<usize>) {
    let _ = users.wait_for(|users| *users == 0).await;
}

/// Sets the receiver up and hears until nobody needs it.
async fn listen(
    port: &mut dyn Port,
    shared: &Shared,
    users: &mut watch::Receiver<usize>,
) -> Result<(), String> {
    let mut reader = Reader::default();
    port.send(message(RESET, &[0])).await?;
    // It needs half a second to start, and says things from before the reset meanwhile.
    let old = async { while port.receive().await.is_ok() {} };
    let _ = timeout(ANSWER, old).await;

    let mut network = vec![0];
    network.extend(NETWORK_KEY);
    for (id, payload) in [
        (NETWORK, network),
        (ASSIGN_CHANNEL, vec![0, 0, 0]),
        (CHANNEL_ID, vec![0, 0, 0, HEART_RATE_MONITOR, 0]),
        (CHANNEL_FREQUENCY, vec![0, FREQUENCY]),
        (EXTENDED_MESSAGES, vec![0, 1]),
        (SCAN, vec![0]),
    ] {
        port.send(message(id, &payload)).await?;
        let answer = timeout(ANSWER, async {
            loop {
                while let Some((kind, body)) = reader.next() {
                    if let (RESPONSE, [_, about, code]) = (kind, &body[..]) {
                        if *about == id {
                            return Ok::<u8, String>(*code);
                        }
                    }
                }
                reader.feed(&port.receive().await?);
            }
        });
        match answer.await {
            Ok(Ok(0)) => {}
            Ok(Ok(code)) => return Err(format!("it refused {id:#x} with {code:#x}")),
            Ok(Err(error)) => return Err(error),
            Err(_) => return Err(format!("no answer to {id:#x}")),
        }
    }
    shared.state.send_replace(Availability::Ready);

    loop {
        tokio::select! {
            () = unused(users) => {
                // Otherwise it goes on sending to nobody.
                return port.send(message(RESET, &[0])).await;
            }
            bytes = port.receive() => reader.feed(&bytes?),
        }
        while let Some((id, payload)) = reader.next() {
            if id == BROADCAST {
                if let Some((number, data)) = broadcast(&payload) {
                    shared.air.lock().unwrap().hear(number, data);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A message as it comes from a strap: page, battery, beat time, beat count, heart rate.
    fn beat(number: u16, page: u8, battery: u8, time: u16, count: u8, bpm: u8) -> Vec<u8> {
        let [t0, t1] = time.to_le_bytes();
        let [n0, n1] = number.to_le_bytes();
        let data = [0, page, battery, 0, 0, t0, t1, count, bpm];
        let sender = [0x80, n0, n1, HEART_RATE_MONITOR, 1];
        message(BROADCAST, &[&data[..], &sender].concat())
    }

    #[test]
    fn messages_have_the_checksum_of_the_manual() {
        assert_eq!(message(RESET, &[0]), [0xA4, 1, 0x4A, 0, 0xEF]);
        assert_eq!(
            message(CHANNEL_FREQUENCY, &[0, 57])[5],
            0xA4 ^ 2 ^ 0x45 ^ 57
        );
    }

    #[test]
    fn finds_messages_in_pieces_and_after_noise() {
        let mut reader = Reader::default();
        let good = message(BROADCAST, &[1, 2, 3]);
        let mut damaged = good.clone();
        damaged[4] ^= 1;
        let stream = [&[0, 7][..], &damaged, &[SYNC, 200], &good, &[0, 0], &good].concat();
        let mut found = 0;
        for piece in stream.chunks(3) {
            reader.feed(piece);
            while let Some(message) = reader.next() {
                assert_eq!(message, (BROADCAST, vec![1, 2, 3]));
                found += 1;
            }
        }
        assert_eq!(found, 2);
    }

    #[test]
    fn only_heart_rate_monitors_with_a_number_count() {
        let whole = beat(14491, 0, 0, 1, 1, 72);
        let payload = &whole[3..whole.len() - 1];
        assert_eq!(broadcast(payload).unwrap().0, 14491);
        assert_eq!(broadcast(&payload[..9]), None);
        let mut bike = payload.to_vec();
        bike[12] = 11;
        assert_eq!(broadcast(&bike), None);
        let mut far = payload.to_vec();
        far[13] = 0x21;
        assert_eq!(broadcast(&far).unwrap().0, 0x2_0000 + 14491);
    }

    #[test]
    fn beats_become_packets_with_the_time_between_them() {
        let mut monitor = Monitor::default();
        let mut hear = |page: u8, second: u8, time: u16, count: u8, bpm: u8| {
            let [t0, t1] = time.to_le_bytes();
            let events = monitor.hear([page, second, 0, 0, t0, t1, count, bpm]);
            let read = |event| match event {
                LinkEvent::Data(bytes) => {
                    let m = hrs::parse(&bytes).unwrap();
                    (m.bpm, m.rr_ms)
                }
                LinkEvent::Battery(percent) => (percent.into(), vec![1]),
            };
            events.into_iter().map(read).collect::<Vec<_>>()
        };
        assert_eq!(hear(7, 80, 65000, 255, 70), [(70, vec![])]);
        assert_eq!(hear(7, 80, 65000, 255, 70), [], "the same beat again");
        // Both counters go round. The page is trusted only after its highest bit has changed.
        assert_eq!(
            hear(0x87, 80, 65000u16.wrapping_add(1024), 0, 71),
            [(80, vec![1]), (71, vec![1000])]
        );
        assert_eq!(
            hear(0, 0, 3000, 3, 72),
            [(72, vec![])],
            "two beats were missed"
        );
    }

    /// Answers like a receiver and then has some messages to tell.
    struct Fake {
        out: Vec<Vec<u8>>,
        said: Vec<u8>,
        refuse: Option<u8>,
    }

    #[async_trait]
    impl Port for Fake {
        async fn send(&mut self, bytes: Vec<u8>) -> Result<(), String> {
            let id = bytes[2];
            self.said.push(id);
            if id != RESET {
                let code = if self.refuse == Some(id) { 0x28 } else { 0 };
                self.out.push(message(RESPONSE, &[0, id, code]));
            }
            if id == SCAN {
                for i in 0..3u8 {
                    self.out
                        .push(beat(14491, 0, 0, 1024 * u16::from(i), i, 90 + i));
                    self.out.push(beat(7, 0, 0, 512 * u16::from(i), i, 120 + i));
                }
            }
            Ok(())
        }
        async fn receive(&mut self) -> Result<Vec<u8>, String> {
            if self.out.is_empty() {
                std::future::pending::<()>().await;
            }
            tokio::task::yield_now().await;
            Ok(self.out.remove(0))
        }
    }

    #[tokio::test(start_paused = true)]
    async fn one_receiver_hears_everybody_until_nobody_listens() {
        let radio = AntRadio::default();
        // The real work would look for a real receiver.
        radio.started.store(true, Ordering::Relaxed);
        let mut link = radio.connect("ant:14491", Kind::Heart).await.unwrap();
        let shared = radio.shared.clone();
        let mut users = shared.users.subscribe();
        let work = tokio::spawn(async move {
            let mut fake = Fake {
                out: Vec::new(),
                said: Vec::new(),
                refuse: None,
            };
            let result = listen(&mut fake, &shared, &mut users).await;
            (result, fake.said)
        });
        let mut rates = Vec::new();
        for _ in 0..3 {
            let Some(LinkEvent::Data(bytes)) = link.events.recv().await else {
                panic!("no beat");
            };
            rates.push(hrs::parse(&bytes).unwrap().bpm);
        }
        assert_eq!(rates, [90, 91, 92]);
        assert_eq!(radio.availability(None).await, Availability::Ready);
        let mut names: Vec<_> = radio.nearby().await.into_iter().map(|d| d.name).collect();
        names.sort();
        assert_eq!(names, [Some("ANT+ 14491".into()), Some("ANT+ 7".into())]);
        assert!(radio.known("ant:7").await);

        drop(link);
        let (result, said) = work.await.unwrap();
        result.unwrap();
        assert_eq!(said.last(), Some(&RESET), "other programs can have it now");
        sleep(RECENT).await;
        assert!(!radio.known("ant:7").await);
    }

    #[tokio::test(start_paused = true)]
    async fn a_receiver_that_refuses_is_an_error() {
        let radio = AntRadio::default();
        radio.started.store(true, Ordering::Relaxed);
        let _scan = radio.scan(None);
        let mut users = radio.shared.users.subscribe();
        let mut fake = Fake {
            out: Vec::new(),
            said: Vec::new(),
            refuse: Some(SCAN),
        };
        let result = listen(&mut fake, &radio.shared, &mut users).await;
        assert!(result.unwrap_err().contains("0x5b"));
    }
}
