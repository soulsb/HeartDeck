//! Notices a long tense stretch: the heart rate stays well above what was calm for this person
//! today, and the time between beats varies much less than it did then.
//!
//! This is a guess about a mood, not a medical measurement. Both signs are needed, because a
//! heart rate alone also rises from walking or coffee. A sensor that does not send the time
//! between beats therefore never causes the advice.

use std::collections::VecDeque;

use crate::state::HrState;

const MINUTE_MS: u64 = 60_000;
/// How much of the past tells what is calm.
const MEMORY: usize = 90;
/// Minutes needed before anything can be said.
const LEARN: usize = 8;
/// All of the latest minutes have to be tense.
const TENSE: usize = 6;
const HIGHER: f64 = 1.15;
const STEADIER: f64 = 0.75;
/// Beats needed for a trustworthy minute.
const BEATS: usize = 25;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Minute {
    bpm: f64,
    /// Root mean square of the differences between neighbouring intervals, in milliseconds.
    rmssd: f64,
}

#[derive(Default)]
pub struct Tilt {
    device: Option<String>,
    started: Option<u64>,
    beats: Vec<u16>,
    minutes: VecDeque<Minute>,
    last: Option<u64>,
}

impl Tilt {
    /// Takes a new state and tells whether it is time for the advice.
    pub fn feed(&mut self, state: &HrState, pause_ms: u64, on: bool) -> bool {
        if state.device != self.device {
            // Another sensor may be another person.
            *self = Self {
                device: state.device.clone(),
                last: self.last,
                ..Self::default()
            };
        }
        if state.bpm.is_none() {
            // Neighbouring beats are no longer neighbours.
            self.started = None;
            self.beats.clear();
            return false;
        }
        let now = state.updated_at;
        let started = *self.started.get_or_insert(now);
        self.beats.extend(&state.rr_ms);
        if now.saturating_sub(started) < MINUTE_MS {
            return false;
        }
        self.started = Some(now);
        let Some(minute) = measure(&std::mem::take(&mut self.beats)) else {
            return false;
        };
        self.minutes.push_back(minute);
        if self.minutes.len() > MEMORY {
            self.minutes.pop_front();
        }
        let rested = self
            .last
            .is_none_or(|last| now.saturating_sub(last) >= pause_ms);
        let fires = on && rested && self.tense();
        if fires {
            self.last = Some(now);
        }
        fires
    }

    fn tense(&self) -> bool {
        let Some(past) = self.minutes.len().checked_sub(TENSE) else {
            return false;
        };
        if past < LEARN {
            return false;
        }
        let mut calm: Vec<Minute> = self.minutes.iter().take(past).copied().collect();
        calm.sort_by(|a, b| a.bpm.total_cmp(&b.bpm));
        calm.truncate((past / 3).max(4));
        let bpm = calm.iter().map(|m| m.bpm).sum::<f64>() / calm.len() as f64;
        calm.sort_by(|a, b| a.rmssd.total_cmp(&b.rmssd));
        let rmssd = calm[calm.len() / 2].rmssd;
        let latest = self.minutes.iter().skip(past);
        latest
            .into_iter()
            .all(|m| m.bpm >= bpm * HIGHER && m.rmssd <= rmssd * STEADIER)
    }
}

fn measure(beats: &[u16]) -> Option<Minute> {
    let real = |rr: u16| (270..=2000).contains(&rr);
    let mut squares = Vec::new();
    for pair in beats.windows(2) {
        let (a, b) = (f64::from(pair[0]), f64::from(pair[1]));
        // A jump of a fifth is a missed or an extra beat, not a change of rhythm.
        if real(pair[0]) && real(pair[1]) && (a - b).abs() <= 0.2 * a {
            squares.push((a - b).powi(2));
        }
    }
    if squares.len() < BEATS {
        return None;
    }
    let real: Vec<f64> = beats
        .iter()
        .filter(|rr| real(**rr))
        .map(|rr| f64::from(*rr))
        .collect();
    Some(Minute {
        bpm: 60_000.0 * real.len() as f64 / real.iter().sum::<f64>(),
        rmssd: (squares.iter().sum::<f64>() / squares.len() as f64).sqrt(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAUSE: u64 = 30 * MINUTE_MS;

    #[derive(Default)]
    struct Player {
        tilt: Tilt,
        now: u64,
        beat: u32,
        with_beats: bool,
    }

    impl Player {
        fn new() -> Self {
            Self {
                with_beats: true,
                ..Self::default()
            }
        }

        /// `sway` is how far neighbouring beats differ. Returns the minutes of the advice.
        fn live(&mut self, minutes: u64, bpm: u16, sway: u16) -> Vec<u64> {
            let mut advice = Vec::new();
            let end = self.now + minutes * MINUTE_MS;
            while self.now < end {
                self.beat += 1;
                let rr = 60_000 / bpm + if self.beat.is_multiple_of(2) { sway } else { 0 };
                self.now += u64::from(rr);
                let state = HrState {
                    bpm: Some(bpm),
                    rr_ms: if self.with_beats { vec![rr] } else { vec![] },
                    updated_at: self.now,
                    ..HrState::default()
                };
                if self.tilt.feed(&state, PAUSE, true) {
                    advice.push(self.now / MINUTE_MS);
                }
            }
            advice
        }
    }

    #[test]
    fn a_long_tense_stretch_gives_one_advice_per_pause() {
        let mut player = Player::new();
        assert!(player.live(20, 75, 40).is_empty());
        let advice = player.live(40, 100, 10);
        assert_eq!(advice.len(), 2, "{advice:?}");
        assert!((25..=28).contains(&advice[0]) && advice[1] - advice[0] >= 30);
    }

    #[test]
    fn short_excitement_and_a_calm_evening_give_none() {
        let mut player = Player::new();
        for _ in 0..10 {
            assert!(player.live(8, 75, 40).is_empty());
            assert!(player.live(3, 110, 8).is_empty());
        }
    }

    #[test]
    fn a_higher_pulse_that_still_varies_is_not_tilt() {
        let mut player = Player::new();
        player.live(20, 75, 40);
        assert!(player.live(30, 100, 40).is_empty());
    }

    #[test]
    fn without_the_time_between_beats_there_is_no_guess() {
        let mut player = Player::new();
        player.with_beats = false;
        player.live(20, 75, 40);
        assert!(player.live(30, 110, 5).is_empty());
    }

    #[test]
    fn missed_beats_are_ignored() {
        let mut beats = [800, 820].repeat(20);
        let clean = measure(&beats).unwrap();
        beats.extend([1620, 800, 5, 820]);
        assert!((measure(&beats).unwrap().rmssd - clean.rmssd).abs() < 1.0);
    }
}
