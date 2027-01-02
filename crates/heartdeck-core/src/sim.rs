//! A pretend sensor. It produces the same bytes as a real one, so everything after the
//! radio is exercised by it.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::time::{interval, Instant};
use tokio_util::sync::CancellationToken;

use crate::{
    hrs::{self, Measurement},
    state::{Publisher, Status},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Scenario {
    /// Goes through all the others in turn.
    #[default]
    Tour,
    Rest,
    Load,
    Spike,
    Dropout,
    /// Four people at once, see `people.rs`. Here is only the first of them.
    Friends,
    /// A run, with a treadmill, see `treadmill.rs`.
    Run,
}

/// What the pretend sensor does at one moment.
#[derive(Debug, Clone, PartialEq)]
pub enum Sample {
    Packet(Vec<u8>),
    /// The radio link is down.
    Offline,
}

const TOUR: [(Scenario, u32); 4] = [
    (Scenario::Rest, 15),
    (Scenario::Load, 60),
    (Scenario::Spike, 40),
    (Scenario::Dropout, 30),
];

impl Scenario {
    /// The sample for the given second since the start. Same input, same output.
    pub fn sample(self, second: u32) -> Sample {
        let t = f64::from(second);
        // Two slow waves that never line up, so the number breathes instead of standing still.
        let wobble = (t / 3.0).sin() * 1.6 + (t / 7.3).sin() * 1.4;
        match self {
            Scenario::Tour => {
                let mut left = second % TOUR.iter().map(|(_, len)| len).sum::<u32>();
                for (scenario, len) in TOUR {
                    if left < len {
                        return scenario.sample(left);
                    }
                    left -= len;
                }
                unreachable!("the remainder is smaller than the sum")
            }
            Scenario::Rest => worn(66.0 + wobble),
            Scenario::Load | Scenario::Friends => worn(75.0 + 90.0 * (t / 45.0).min(1.0) + wobble),
            Scenario::Run => {
                let climb = 62.0 * (t / 100.0).min(1.0);
                worn(92.0 + climb + 9.0 * ((t - 15.0) / 40.0).sin() + wobble)
            }
            Scenario::Spike => {
                let phase = f64::from(second % 20);
                let jump = match phase {
                    p if p < 8.0 => 0.0,
                    p if p < 10.0 => (p - 7.0) / 3.0,
                    p => 1.0 - (p - 10.0) / 10.0,
                };
                worn(72.0 + 78.0 * jump + wobble)
            }
            Scenario::Dropout => match second % 20 {
                0..=9 => worn(80.0 + wobble),
                10..=13 => Sample::Packet(hrs::encode(&Measurement {
                    bpm: 0,
                    contact: Some(false),
                    ..Measurement::default()
                })),
                _ => Sample::Offline,
            },
        }
    }
}

fn worn(bpm: f64) -> Sample {
    Sample::Packet(hrs::encode(&Measurement {
        bpm: bpm.round() as u16,
        contact: Some(true),
        energy_kj: None,
        rr_ms: vec![(60_000.0 / bpm).round() as u16],
    }))
}

pub(crate) async fn run(scenario: Scenario, publisher: Publisher, cancel: CancellationToken) {
    let start = Instant::now();
    let mut tick = interval(Duration::from_secs(1));
    publisher.battery(87);
    loop {
        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = tick.tick() => {}
        }
        match scenario.sample(start.elapsed().as_secs() as u32) {
            Sample::Packet(bytes) => {
                if let Ok(m) = hrs::parse(&bytes) {
                    publisher.measurement(m);
                }
            }
            Sample::Offline => publisher.status(Status::Reconnecting),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bpm(scenario: Scenario, second: u32) -> Option<u16> {
        match scenario.sample(second) {
            Sample::Packet(bytes) => Some(hrs::parse(&bytes).unwrap().bpm),
            Sample::Offline => None,
        }
    }

    #[test]
    fn rest_stays_calm() {
        for s in 0..600 {
            assert!((60..=72).contains(&bpm(Scenario::Rest, s).unwrap()));
        }
    }

    #[test]
    fn load_climbs_and_holds() {
        assert!(bpm(Scenario::Load, 0).unwrap() < 80);
        assert!(bpm(Scenario::Load, 20).unwrap() > 100);
        for s in 45..300 {
            assert!((160..=170).contains(&bpm(Scenario::Load, s).unwrap()));
        }
    }

    #[test]
    fn spike_jumps_within_three_seconds() {
        let before = bpm(Scenario::Spike, 7).unwrap();
        let peak = bpm(Scenario::Spike, 10).unwrap();
        assert!(peak > before + 60, "{before} -> {peak}");
    }

    #[test]
    fn dropout_has_all_three_phases() {
        assert!(bpm(Scenario::Dropout, 5).unwrap() > 70);
        assert_eq!(bpm(Scenario::Dropout, 11), Some(0));
        assert_eq!(bpm(Scenario::Dropout, 15), None);
        assert!(bpm(Scenario::Dropout, 20).unwrap() > 70);
    }

    #[test]
    fn tour_visits_everything_and_repeats() {
        let total: u32 = TOUR.iter().map(|(_, len)| len).sum();
        let all: Vec<_> = (0..total).map(|s| bpm(Scenario::Tour, s)).collect();
        assert!(all.contains(&None));
        assert!(all.iter().flatten().any(|b| *b > 160));
        assert_eq!(bpm(Scenario::Tour, 3), bpm(Scenario::Tour, total + 3));
    }
}
