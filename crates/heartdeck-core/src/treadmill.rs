//! Treadmills: the standard "Treadmill Data" of Bluetooth fitness machines and what is known about
//! the belt right now. HeartDeck only listens, it never changes the speed.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::{
    sync::watch,
    time::{interval, Instant},
};
use tokio_util::sync::CancellationToken;

use crate::{
    settings::{Settings, Source},
    sim::Scenario,
    state::Status,
};

/// The treadmill of the user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Treadmill {
    pub id: String,
    pub name: String,
}

/// One message. Treadmills may spread the values over several of them.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Packet {
    /// Kilometers per hour.
    pub speed: Option<f64>,
    /// Meters on the console of the treadmill.
    pub total: Option<u32>,
    /// Percent.
    pub incline: Option<f64>,
}

/// Nobody runs faster, so it is not a speed.
const TOP_SPEED: f64 = 45.0;

/// Reads a Treadmill Data value (0x2ACD). `None` if it is cut off.
pub fn parse(bytes: &[u8]) -> Option<Packet> {
    let (flags, mut rest) = bytes.split_at_checked(2)?;
    let flags = u16::from_le_bytes(flags.try_into().ok()?);
    let has = |bit: u16| flags & (1 << bit) != 0;
    let mut take = |count: usize| {
        let (head, tail) = rest.split_at_checked(count)?;
        rest = tail;
        Some(head)
    };
    let mut packet = Packet::default();
    // The only flag that means absence.
    if !has(0) {
        let raw = take(2)?;
        let speed = f64::from(u16::from_le_bytes([raw[0], raw[1]])) / 100.0;
        packet.speed = (speed <= TOP_SPEED).then_some(speed);
    }
    if has(1) {
        take(2)?;
    }
    if has(2) {
        let raw = take(3)?;
        packet.total = Some(u32::from_le_bytes([raw[0], raw[1], raw[2], 0]));
    }
    if has(3) {
        let raw = take(4)?;
        let incline = f64::from(i16::from_le_bytes([raw[0], raw[1]])) / 10.0;
        // The largest number stands for "not known".
        packet.incline = (incline.abs() <= 60.0).then_some(incline);
    }
    Some(packet)
}

/// The opposite of [`parse`], for the simulator and the tests.
pub fn encode(packet: &Packet) -> Vec<u8> {
    let mut flags = 0u16;
    let mut body = Vec::new();
    match packet.speed {
        Some(speed) => body.extend(((speed * 100.0).round() as u16).to_le_bytes()),
        None => flags |= 1,
    }
    if let Some(total) = packet.total {
        flags |= 1 << 2;
        body.extend(&total.to_le_bytes()[..3]);
    }
    if let Some(incline) = packet.incline {
        flags |= 1 << 3;
        body.extend(((incline * 10.0).round() as i16).to_le_bytes());
        body.extend([0, 0]);
    }
    [flags.to_le_bytes().to_vec(), body].concat()
}

/// What the treadmill says now.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct Belt {
    /// `Idle` if no treadmill is chosen.
    pub status: Status,
    /// Kilometers per hour, present only while it is connected.
    pub speed: Option<f64>,
    pub incline: Option<f64>,
    pub total: Option<u32>,
    /// Unix time in milliseconds of the last message.
    pub updated_at: u64,
}

/// Writes to the shared state of the treadmill.
#[derive(Clone, Default)]
pub struct Publisher(watch::Sender<Belt>);

impl Publisher {
    pub fn subscribe(&self) -> watch::Receiver<Belt> {
        self.0.subscribe()
    }

    /// Moves to a state without a speed.
    pub fn status(&self, status: Status) {
        self.0.send_if_modified(|belt| {
            let changed = belt.status != status || belt.speed.is_some();
            belt.status = status;
            belt.speed = None;
            belt.updated_at = now_ms();
            changed
        });
    }

    /// Forgets the previous treadmill.
    pub fn reset(&self, status: Status) {
        self.0.send_replace(Belt {
            status,
            updated_at: now_ms(),
            ..Belt::default()
        });
    }

    pub fn packet(&self, bytes: &[u8]) -> bool {
        let Some(packet) = parse(bytes) else {
            return false;
        };
        self.0.send_modify(|belt| {
            belt.status = Status::Connected;
            belt.speed = packet.speed.or(belt.speed);
            belt.total = packet.total.or(belt.total);
            belt.incline = packet.incline.or(belt.incline);
            belt.updated_at = now_ms();
        });
        true
    }
}

fn now_ms() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_millis() as u64)
}

/// The treadmill that has to run: a pretend one in the demo of a run, none in the other demos.
pub fn source(settings: &Settings) -> Option<Source> {
    match &settings.source {
        Some(Source::Simulator { scenario }) => {
            (*scenario == Scenario::Run).then_some(Source::Simulator {
                scenario: *scenario,
            })
        }
        _ => settings.treadmill.clone().map(|t| Source::Bluetooth {
            id: t.id,
            name: t.name,
        }),
    }
}

/// A few steps to warm up, then a run that gets faster and slower.
fn pretend(second: u32) -> (f64, f64) {
    let t = f64::from(second);
    let speed: f64 = match second {
        0..=2 => 0.0,
        3..=14 => 6.0,
        _ => 11.0 + 1.5 * (t / 40.0).sin(),
    };
    let incline = f64::from(second / 45 % 4) * 0.5;
    ((speed * 10.0).round() / 10.0, incline)
}

pub(crate) async fn simulate(publisher: Publisher, cancel: CancellationToken) {
    let start = Instant::now();
    let mut tick = interval(std::time::Duration::from_secs(1));
    let (mut meters, mut before) = (0.0, 0);
    loop {
        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = tick.tick() => {}
        }
        let second = start.elapsed().as_secs() as u32;
        let (speed, incline) = pretend(second);
        meters += speed / 3.6 * f64::from(second - before);
        before = second;
        publisher.packet(&encode(&Packet {
            speed: Some(speed),
            total: Some(meters as u32),
            incline: Some(incline),
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_treadmills_send() {
        // Speed 8.00, average speed, distance 1234, incline 1.5, elapsed time.
        let bytes = [
            0x0E, 0x04, 0x20, 0x03, 0x00, 0x03, 0xD2, 0x04, 0x00, 0x0F, 0x00, 0x00, 0x00, 0x3C,
            0x00,
        ];
        let packet = Packet {
            speed: Some(8.0),
            total: Some(1234),
            incline: Some(1.5),
        };
        assert_eq!(parse(&bytes), Some(packet));
        assert_eq!(parse(&encode(&packet)), Some(packet));
        let downhill = Packet {
            incline: Some(-3.0),
            ..Packet::default()
        };
        assert_eq!(parse(&encode(&downhill)), Some(downhill));
        assert_eq!(parse(&bytes[..7]), None);
        assert_eq!(parse(&[1]), None);
        // Values that stand for "not known".
        let odd = [0x08, 0x00, 0xFF, 0xFF, 0xFF, 0x7F, 0xFF, 0x7F];
        assert_eq!(parse(&odd), Some(Packet::default()));
    }

    #[test]
    fn a_value_from_an_earlier_message_stays() {
        let publisher = Publisher::default();
        let belt = publisher.subscribe();
        let first = Packet {
            speed: Some(9.0),
            ..Packet::default()
        };
        let second = Packet {
            total: Some(40),
            ..Packet::default()
        };
        assert!(publisher.packet(&encode(&first)));
        assert!(publisher.packet(&encode(&second)));
        assert_eq!(
            (belt.borrow().speed, belt.borrow().total),
            (Some(9.0), Some(40))
        );
        publisher.status(Status::Reconnecting);
        assert_eq!(belt.borrow().speed, None);
    }

    #[test]
    fn only_the_demo_of_a_run_has_a_treadmill() {
        let mut settings = Settings {
            treadmill: Some(Treadmill {
                id: "belt".into(),
                name: "N5".into(),
            }),
            ..Settings::default()
        };
        assert!(matches!(
            source(&settings),
            Some(Source::Bluetooth { id, .. }) if id == "belt"
        ));
        let scenario = Scenario::Rest;
        settings.source = Some(Source::Simulator { scenario });
        assert_eq!(source(&settings), None);
        let scenario = Scenario::Run;
        settings.source = Some(Source::Simulator { scenario });
        assert_eq!(source(&settings), settings.source);
    }
}
