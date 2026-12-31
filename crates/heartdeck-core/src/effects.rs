//! What happens around the pulse: the alert above a limit, the challenge for the stream, the
//! sound of the heart and the advice to rest. Pure logic with the time passed in; the pages in
//! `ui/overlay` only draw [`Show`].

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::{state::HrState, tilt::Tilt};

/// The choices of the user, part of the settings file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Effects {
    pub alert: Alert,
    pub sound: Sound,
    pub challenge: Rules,
    pub rest: Rest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alert {
    pub on: bool,
    pub limit: u16,
}

/// The heartbeat that can be heard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    /// In the window above the game.
    pub overlay: bool,
    /// On the page for OBS.
    pub obs: bool,
    pub volume: f64,
    /// Only while the heart rate is at the limit of the alert or above it.
    pub only_high: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// The heart rate has to stay below this.
    pub limit: u16,
    pub minutes: u16,
    /// What the player does after losing, in their own words.
    pub penalty: String,
}

/// Advice to take a break after a long tense stretch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rest {
    pub on: bool,
    /// The advice does not come more often than this.
    pub every_min: u16,
}

impl Default for Alert {
    fn default() -> Self {
        Self {
            on: false,
            limit: 130,
        }
    }
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            overlay: false,
            obs: false,
            volume: 0.5,
            only_high: false,
        }
    }
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            limit: 110,
            minutes: 10,
            penalty: String::new(),
        }
    }
}

impl Default for Rest {
    fn default() -> Self {
        Self {
            on: false,
            every_min: 30,
        }
    }
}

impl Effects {
    /// Keeps the numbers within what makes sense, whatever the page has sent.
    pub fn checked(mut self) -> Self {
        self.alert.limit = self.alert.limit.clamp(40, 240);
        self.challenge.limit = self.challenge.limit.clamp(40, 240);
        self.challenge.minutes = self.challenge.minutes.clamp(1, 600);
        self.challenge.penalty = self.challenge.penalty.trim().chars().take(60).collect();
        self.rest.every_min = self.rest.every_min.clamp(10, 240);
        self.sound.volume = if self.sound.volume.is_finite() {
            self.sound.volume.clamp(0.05, 1.0)
        } else {
            0.5
        };
        self
    }
}

/// Everything the pages have to show besides the pulse.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct Show {
    /// The latest alert. A page flashes once for every new `id`.
    pub alert: Option<Flash>,
    pub sound: Sound,
    /// The sound is on only from this heart rate.
    pub sound_from: u16,
    pub challenge: Option<Challenge>,
    /// The latest advice to rest. Not for viewers.
    pub rest: Option<Flash>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Flash {
    pub id: u32,
    /// Unix time in milliseconds.
    pub at: u64,
    pub bpm: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Running,
    /// There is no heart rate, so the clock stands still.
    Paused,
    Won,
    Lost,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Challenge {
    pub phase: Phase,
    pub limit: u16,
    pub left_s: u32,
    pub penalty: String,
    /// Results since the start of the program.
    pub won: u32,
    pub lost: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// The heart rate has reached the limit of the alert. Reported even if the alert itself is off.
    High(u16),
    /// Time to rest.
    Tense,
}

/// An alert is not repeated sooner, even if the heart rate jumps around the limit.
const ALERT_PAUSE_MS: u64 = 60_000;
/// The heart rate has to fall this far below the limit before the next alert.
const ALERT_CALM: u16 = 5;

struct Alarm {
    armed: bool,
    last: Option<u64>,
}

impl Alarm {
    fn step(&mut self, now: u64, bpm: Option<u16>, limit: u16) -> bool {
        let Some(bpm) = bpm else {
            return false;
        };
        if bpm + ALERT_CALM <= limit {
            self.armed = true;
        }
        let rested = self
            .last
            .is_none_or(|last| now.saturating_sub(last) >= ALERT_PAUSE_MS || now < last);
        let fires = bpm >= limit && self.armed && rested;
        if fires {
            self.armed = false;
            self.last = Some(now);
        }
        fires
    }
}

/// One strange value of the sensor must not end a challenge.
const LOST_AFTER_MS: u64 = 3000;
/// Longer steps mean that the computer slept.
const LONGEST_STEP_MS: u64 = 3000;

struct Game {
    rules: Rules,
    phase: Phase,
    left_ms: u64,
    over_ms: u64,
    last: Option<u64>,
}

impl Game {
    fn finished(&self) -> bool {
        matches!(self.phase, Phase::Won | Phase::Lost)
    }

    /// Only time with a heart rate counts, so taking the sensor off never wins.
    fn step(&mut self, now: u64, bpm: Option<u16>) {
        let last = self.last.replace(now);
        if self.finished() {
            return;
        }
        let Some(bpm) = bpm else {
            self.phase = Phase::Paused;
            return;
        };
        let passed = match (self.phase, last) {
            (Phase::Running, Some(last)) => now.saturating_sub(last).min(LONGEST_STEP_MS),
            _ => 0,
        };
        self.phase = Phase::Running;
        if bpm >= self.rules.limit {
            self.over_ms += passed;
            if self.over_ms >= LOST_AFTER_MS {
                self.phase = Phase::Lost;
            }
            return;
        }
        self.over_ms = 0;
        self.left_ms = self.left_ms.saturating_sub(passed);
        if self.left_ms == 0 {
            self.phase = Phase::Won;
        }
    }
}

pub struct Director {
    show: watch::Sender<Show>,
    alarm: Alarm,
    game: Option<Game>,
    won: u32,
    lost: u32,
    tilt: Tilt,
    fed: u64,
}

impl Default for Director {
    fn default() -> Self {
        Self {
            show: watch::Sender::new(Show::default()),
            alarm: Alarm {
                armed: true,
                last: None,
            },
            game: None,
            won: 0,
            lost: 0,
            tilt: Tilt::default(),
            fed: 0,
        }
    }
}

impl Director {
    pub fn subscribe(&self) -> watch::Receiver<Show> {
        self.show.subscribe()
    }

    pub fn start(&mut self, rules: Rules) {
        self.game = Some(Game {
            left_ms: u64::from(rules.minutes) * 60_000,
            rules,
            phase: Phase::Running,
            over_ms: 0,
            last: None,
        });
        self.publish(|_| {});
    }

    /// Takes the challenge off the screen. One that is still going is not counted.
    pub fn stop(&mut self) {
        self.game = None;
        self.publish(|_| {});
    }

    pub fn running(&self) -> bool {
        self.game.as_ref().is_some_and(|game| !game.finished())
    }

    pub fn forget_score(&mut self) {
        (self.won, self.lost) = (0, 0);
        self.publish(|_| {});
    }

    /// Called with every new state and once a second in between.
    pub fn step(&mut self, now: u64, state: &HrState, effects: &Effects) -> Vec<Moment> {
        let mut moments = Vec::new();
        if self.alarm.step(now, state.bpm, effects.alert.limit) {
            moments.push(Moment::High(state.bpm.unwrap_or_default()));
        }
        if let Some(game) = &mut self.game {
            let before = game.finished();
            game.step(now, state.bpm);
            if !before {
                match game.phase {
                    Phase::Won => self.won += 1,
                    Phase::Lost => self.lost += 1,
                    _ => {}
                }
            }
        }
        if self.fed != state.updated_at {
            self.fed = state.updated_at;
            let pause = u64::from(effects.rest.every_min) * 60_000;
            // Learns what is calm even while the advice is off.
            if self.tilt.feed(state, pause, effects.rest.on) {
                moments.push(Moment::Tense);
            }
        }
        let flash = |old: &Option<Flash>| {
            Some(Flash {
                id: old.map_or(1, |f| f.id + 1),
                at: now,
                bpm: state.bpm.unwrap_or_default(),
            })
        };
        self.publish(|show| {
            show.sound = effects.sound.clone();
            show.sound_from = if effects.sound.only_high {
                effects.alert.limit
            } else {
                0
            };
            for moment in &moments {
                match moment {
                    Moment::High(_) if effects.alert.on => show.alert = flash(&show.alert),
                    Moment::High(_) => {}
                    Moment::Tense => show.rest = flash(&show.rest),
                }
            }
        });
        moments
    }

    fn publish(&self, change: impl FnOnce(&mut Show)) {
        self.show.send_if_modified(|show| {
            let mut next = show.clone();
            change(&mut next);
            next.challenge = self.game.as_ref().map(|game| Challenge {
                phase: game.phase,
                limit: game.rules.limit,
                left_s: game.left_ms.div_ceil(1000) as u32,
                penalty: game.rules.penalty.clone(),
                won: self.won,
                lost: self.lost,
            });
            let changed = next != *show;
            *show = next;
            changed
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(at: u64, bpm: impl Into<Option<u16>>) -> HrState {
        HrState {
            bpm: bpm.into(),
            updated_at: at,
            ..HrState::default()
        }
    }

    /// Plays one value per second and returns the seconds of the alerts.
    fn alerts(values: impl IntoIterator<Item = Option<u16>>) -> Vec<usize> {
        let mut director = Director::default();
        let effects = Effects {
            alert: Alert {
                on: true,
                limit: 130,
            },
            ..Effects::default()
        };
        let values = values.into_iter().enumerate();
        values
            .filter(|(second, bpm)| {
                let now = 1_000_000 + *second as u64 * 1000;
                !director.step(now, &state(now, *bpm), &effects).is_empty()
            })
            .map(|(second, _)| second)
            .collect()
    }

    #[test]
    fn a_high_pulse_alerts_once() {
        let long = [100, 129].into_iter().chain([135; 600]).map(Some);
        assert_eq!(alerts(long), [2]);
    }

    #[test]
    fn jumping_around_the_limit_does_not_repeat_the_alert() {
        let nervous = (0..600).map(|i| Some(if i % 2 == 0 { 131 } else { 128 }));
        assert_eq!(alerts(nervous), [0]);
        // Really calm in between, but too often: at most once a minute.
        let waves = (0..150).map(|i| Some(if i % 10 < 5 { 140 } else { 100 }));
        assert_eq!(alerts(waves), [0, 60, 120]);
    }

    #[test]
    fn a_lost_sensor_is_not_calm() {
        let values = [Some(140)].into_iter().chain([None; 90]).chain([Some(141)]);
        assert_eq!(alerts(values), [0]);
    }

    struct Match {
        director: Director,
        now: u64,
    }

    impl Match {
        fn new(minutes: u16) -> Self {
            let mut director = Director::default();
            director.start(Rules {
                limit: 120,
                minutes,
                penalty: "10 push-ups".into(),
            });
            Self { director, now: 1 }
        }

        fn play(&mut self, seconds: u32, bpm: impl Into<Option<u16>>) -> Challenge {
            let bpm = bpm.into();
            for _ in 0..seconds {
                self.now += 1000;
                let state = state(self.now, bpm);
                self.director.step(self.now, &state, &Effects::default());
            }
            let show = self.director.show.borrow().clone();
            show.challenge.expect("there is a challenge")
        }
    }

    #[test]
    fn staying_below_wins() {
        let mut game = Match::new(1);
        let middle = game.play(31, 119);
        assert_eq!((middle.phase, middle.left_s), (Phase::Running, 30));
        let end = game.play(40, 100);
        assert_eq!((end.phase, end.won, end.lost), (Phase::Won, 1, 0));
        // What happens afterwards changes nothing.
        assert_eq!(game.play(60, 180).phase, Phase::Won);
    }

    #[test]
    fn going_above_loses_but_one_strange_value_does_not() {
        let mut game = Match::new(1);
        game.play(5, 100);
        assert_eq!(game.play(2, 220).phase, Phase::Running);
        game.play(2, 100);
        assert_eq!(game.play(2, 120).phase, Phase::Running);
        let end = game.play(2, 120);
        assert_eq!((end.phase, end.won, end.lost), (Phase::Lost, 0, 1));
        assert_eq!(end.penalty, "10 push-ups");
    }

    #[test]
    fn a_lost_sensor_never_wins() {
        let mut game = Match::new(1);
        let before = game.play(31, 100).left_s;
        let paused = game.play(3600, None);
        assert_eq!((paused.phase, paused.left_s), (Phase::Paused, before));
        // The first value after the break does not bring the missed time back.
        assert_eq!(game.play(1, 100).left_s, before);
        // The computer slept for an hour.
        game.now += 3_600_000;
        assert!(game.play(1, 100).left_s >= before - 3);
    }

    #[test]
    fn a_stopped_challenge_is_not_counted_and_the_score_stays() {
        let mut game = Match::new(1);
        game.play(70, 100);
        game.director.start(Rules::default());
        game.play(5, 100);
        game.director.stop();
        assert!(!game.director.running());
        assert_eq!(game.director.show.borrow().challenge, None);
        game.director.start(Rules::default());
        let next = game.play(1, 100);
        assert_eq!((next.won, next.lost), (1, 0));
    }

    #[test]
    fn nonsense_from_the_page_is_corrected() {
        let mut effects = Effects::default();
        effects.sound.volume = f64::NAN;
        effects.challenge.minutes = 0;
        effects.alert.limit = 9999;
        let effects = effects.checked();
        assert_eq!(effects.sound.volume, 0.5);
        assert_eq!((effects.challenge.minutes, effects.alert.limit), (1, 240));
    }
}
