//! Interval training by heart rate: a timer that goes from effort to rest and back, signals when
//! the heart rate leaves the chosen zone, and measures how far it falls in the minute after the
//! effort. Pure logic with the time passed in; the pages only draw [`State`].

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

/// The choices of the user, part of the settings file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    /// Zero for none.
    pub warm_up_s: u32,
    pub work_s: u32,
    /// The zone to stay in during the effort, 1 to 5.
    pub zone: u8,
    pub rest_s: u32,
    pub rounds: u8,
    pub sound: bool,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            warm_up_s: 300,
            work_s: 120,
            zone: 4,
            rest_s: 120,
            rounds: 5,
            sound: true,
        }
    }
}

impl Plan {
    /// Keeps the numbers within what makes sense, whatever the page has sent.
    pub fn checked(self) -> Self {
        Self {
            warm_up_s: self.warm_up_s.min(3600),
            work_s: self.work_s.clamp(10, 4 * 3600),
            zone: self.zone.clamp(1, 5),
            rest_s: self.rest_s.clamp(10, 3600),
            rounds: self.rounds.clamp(1, 50),
            sound: self.sound,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// A few seconds to get to the treadmill when there is no warm-up.
    Ready,
    WarmUp,
    Work,
    Rest,
    /// The minute after the last effort.
    Recover,
    Done,
}

/// What to do to be in the zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cue {
    Faster,
    Hold,
    Slower,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalKind {
    /// The last three seconds of a part.
    Tick,
    Work,
    Rest,
    Faster,
    Slower,
    Done,
}

/// A page plays it once for every new `id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Signal {
    pub id: u32,
    pub kind: SignalKind,
}

/// One effort and what came after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Effort {
    /// The zone that was asked for.
    pub zone: u8,
    pub seconds: u32,
    pub in_zone_s: u32,
    /// `None` if there was no heart rate at all.
    pub average: Option<u16>,
    pub fall: Option<Fall>,
}

/// Heart rate at the end of an effort and a minute later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Fall {
    pub from: u16,
    pub to: u16,
}

/// What the big screen shows, on a phone too.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Board {
    pub phase: Phase,
    pub paused: bool,
    /// The effort that is going on, or the one that was last. Zero before the first.
    pub round: u8,
    pub rounds: u8,
    pub left_s: u32,
    /// The zone to stay in.
    pub target: u8,
    /// Only during an effort and with a heart rate.
    pub cue: Option<Cue>,
    /// Of the last effort.
    pub fall: Option<Fall>,
    pub sound: bool,
    pub signal: Signal,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct State {
    #[serde(flatten)]
    pub board: Board,
    pub efforts: Vec<Effort>,
}

/// For the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Started,
    /// An effort is over. Its fall is not known yet.
    Worked(Effort),
    Fell(Fall),
}

const READY_MS: u64 = 10_000;
/// How long after the effort the heart rate is read again. Also the length of the last part.
const FALL_MS: u64 = 60_000;
/// The heart rate at a moment is the average of this time before it.
const RECENT_MS: u64 = 5000;
/// A short visit to another zone is no reason for a signal.
const OUT_MS: u64 = 5000;
/// The signal is repeated while the heart rate stays outside.
const REPEAT_MS: u64 = 20_000;
/// The heart needs time to speed up, so until then only the page tells to go faster.
const SPEED_UP_MS: u64 = 60_000;
/// An effort ended by hand counts from this length.
const COUNTS_MS: u64 = 30_000;
/// Longer steps mean that the computer slept.
const LONGEST_STEP_MS: u64 = 3000;

struct Run {
    plan: Plan,
    phase: Phase,
    paused: bool,
    round: u8,
    left_ms: u64,
    last: u64,
    recent: VecDeque<(u64, u16)>,
    cue: Option<Cue>,
    /// The zone was reached in this effort.
    reached: bool,
    /// Which way the heart rate left the zone, for how long, and when the next signal is due.
    out: Option<(Cue, u64, u64)>,
    work_ms: u64,
    in_zone_ms: u64,
    /// Sum of heart rate by milliseconds, and the milliseconds with one.
    beats: (u64, u64),
    /// Heart rate at the end of the effort and the time since then.
    falling: Option<(u16, u64)>,
    efforts: Vec<Effort>,
    signal: Signal,
}

impl Run {
    fn new(plan: Plan, now: u64, id: u32) -> Self {
        let (phase, left_ms) = match plan.warm_up_s {
            0 => (Phase::Ready, READY_MS),
            seconds => (Phase::WarmUp, u64::from(seconds) * 1000),
        };
        Self {
            plan,
            phase,
            paused: false,
            round: 0,
            left_ms,
            last: now,
            recent: VecDeque::new(),
            cue: None,
            reached: false,
            out: None,
            work_ms: 0,
            in_zone_ms: 0,
            beats: (0, 0),
            falling: None,
            efforts: Vec::new(),
            signal: Signal {
                id,
                kind: SignalKind::Tick,
            },
        }
    }

    fn signal(&mut self, kind: SignalKind) {
        self.signal = Signal {
            id: self.signal.id + 1,
            kind,
        };
    }

    fn step(&mut self, now: u64, bpm: Option<u16>, zone: Option<u8>) -> Vec<Event> {
        let mut events = Vec::new();
        let gap = now.saturating_sub(self.last);
        self.last = now;
        if self.paused || self.phase == Phase::Done {
            return events;
        }
        if let Some(bpm) = bpm {
            self.recent.push_back((now, bpm));
        }
        // The clock of the computer may also be set back.
        self.recent
            .retain(|(at, _)| *at <= now && now - at <= RECENT_MS);
        if gap > LONGEST_STEP_MS {
            self.falling = None;
        }
        let mut passed = gap.min(LONGEST_STEP_MS);
        // A step may end one part and begin the next.
        loop {
            let part = passed.min(self.left_ms);
            let before = self.left_ms;
            self.left_ms -= part;
            passed -= part;
            self.fall(part, &mut events);
            if self.phase == Phase::Work {
                self.work(part, bpm, zone);
            }
            if self.left_ms > 0 {
                let seconds = self.left_ms.div_ceil(1000);
                if seconds <= 3 && seconds < before.div_ceil(1000) {
                    self.signal(SignalKind::Tick);
                }
                break;
            }
            self.next(&mut events);
            if self.phase == Phase::Done {
                break;
            }
        }
        events
    }

    fn work(&mut self, passed: u64, bpm: Option<u16>, zone: Option<u8>) {
        self.work_ms += passed;
        let (Some(bpm), Some(zone)) = (bpm, zone) else {
            self.cue = None;
            return;
        };
        self.beats.0 += u64::from(bpm) * passed;
        self.beats.1 += passed;
        let cue = match zone.cmp(&self.plan.zone) {
            std::cmp::Ordering::Less => Cue::Faster,
            std::cmp::Ordering::Equal => Cue::Hold,
            std::cmp::Ordering::Greater => Cue::Slower,
        };
        self.cue = Some(cue);
        if cue == Cue::Hold {
            self.in_zone_ms += passed;
            self.reached = true;
            self.out = None;
            return;
        }
        let (time, due) = match self.out {
            Some((way, time, due)) if way == cue => (time + passed, due),
            _ => (passed, OUT_MS),
        };
        let late = cue == Cue::Slower || self.reached || self.work_ms >= SPEED_UP_MS;
        // At the very end the countdown is more important.
        let fires = time >= due && late && self.left_ms > OUT_MS;
        self.out = Some((cue, time, if fires { time + REPEAT_MS } else { due }));
        if fires {
            self.signal(match cue {
                Cue::Slower => SignalKind::Slower,
                _ => SignalKind::Faster,
            });
        }
    }

    fn fall(&mut self, passed: u64, events: &mut Vec<Event>) {
        let Some((from, time)) = &mut self.falling else {
            return;
        };
        *time += passed;
        if *time < FALL_MS {
            return;
        }
        let from = *from;
        self.falling = None;
        if let (Some(to), Some(effort)) = (self.recent_bpm(), self.efforts.last_mut()) {
            let fall = Fall { from, to };
            effort.fall = Some(fall);
            events.push(Event::Fell(fall));
        }
    }

    fn recent_bpm(&self) -> Option<u16> {
        let count = self.recent.len() as u32;
        let sum: u32 = self.recent.iter().map(|(_, bpm)| u32::from(*bpm)).sum();
        (count > 0).then(|| ((sum + count / 2) / count) as u16)
    }

    /// The current part is over.
    fn next(&mut self, events: &mut Vec<Event>) {
        match self.phase {
            Phase::Ready | Phase::WarmUp | Phase::Rest => {
                self.phase = Phase::Work;
                self.round += 1;
                self.left_ms = u64::from(self.plan.work_s) * 1000;
                (self.work_ms, self.in_zone_ms, self.beats) = (0, 0, (0, 0));
                (self.reached, self.out, self.falling) = (false, None, None);
                self.signal(SignalKind::Work);
                events.push(Event::Started);
            }
            Phase::Work => {
                self.end_work(events);
                if self.round < self.plan.rounds {
                    self.phase = Phase::Rest;
                    self.left_ms = u64::from(self.plan.rest_s) * 1000;
                    self.signal(SignalKind::Rest);
                } else {
                    self.recover();
                }
            }
            Phase::Recover | Phase::Done => self.done(),
        }
    }

    fn end_work(&mut self, events: &mut Vec<Event>) {
        let (sum, time) = self.beats;
        let seconds = |ms: u64| ((ms + 500) / 1000) as u32;
        let effort = Effort {
            zone: self.plan.zone,
            seconds: seconds(self.work_ms),
            in_zone_s: seconds(self.in_zone_ms),
            average: (time > 0).then(|| ((sum + time / 2) / time) as u16),
            fall: None,
        };
        self.efforts.push(effort);
        events.push(Event::Worked(effort));
        self.cue = None;
        // A pause makes the last heart rate old.
        self.falling = self
            .recent_bpm()
            .filter(|_| !self.paused)
            .map(|bpm| (bpm, 0));
    }

    /// The rest of the minute after the last effort, if there is anything to measure in it.
    fn recover(&mut self) {
        let Some((_, time)) = self.falling else {
            return self.done();
        };
        self.phase = Phase::Recover;
        self.left_ms = FALL_MS - time;
        self.signal(SignalKind::Rest);
    }

    fn done(&mut self) {
        self.phase = Phase::Done;
        self.left_ms = 0;
        self.paused = false;
        self.falling = None;
        self.signal(SignalKind::Done);
    }

    fn state(&self) -> State {
        State {
            board: Board {
                phase: self.phase,
                paused: self.paused,
                round: self.round,
                rounds: self.plan.rounds,
                left_s: self.left_ms.div_ceil(1000) as u32,
                target: self.plan.zone,
                cue: self.cue.filter(|_| !self.paused),
                fall: self.efforts.last().and_then(|effort| effort.fall),
                sound: self.plan.sound,
                signal: self.signal,
            },
            efforts: self.efforts.clone(),
        }
    }
}

#[derive(Default)]
pub struct Workout {
    run: Option<Run>,
    state: watch::Sender<Option<State>>,
}

impl Workout {
    pub fn subscribe(&self) -> watch::Receiver<Option<State>> {
        self.state.subscribe()
    }

    pub fn start(&mut self, plan: Plan, now: u64) {
        // Pages know a signal by its number, so the numbers go on.
        let id = self.run.as_ref().map_or(0, |run| run.signal.id);
        self.run = Some(Run::new(plan, now, id));
        self.publish();
    }

    /// Whether the clock is going.
    pub fn running(&self) -> bool {
        let going = |run: &Run| !run.paused && run.phase != Phase::Done;
        self.run.as_ref().is_some_and(going)
    }

    /// Called several times a second while the clock is going.
    pub fn step(&mut self, now: u64, bpm: Option<u16>, zone: Option<u8>) -> Vec<Event> {
        let run = self.run.as_mut();
        let events = run.map_or(Vec::new(), |run| run.step(now, bpm, zone));
        self.publish();
        events
    }

    pub fn pause(&mut self, now: u64) {
        if let Some(run) = self.run.as_mut().filter(|run| run.phase != Phase::Done) {
            run.paused = !run.paused;
            run.last = now;
            // A minute with a pause inside is not a minute.
            run.falling = None;
            run.recent.clear();
        }
        self.publish();
    }

    /// Goes on to what is left to do at the end: the minute of recovery, then the results, then
    /// nothing.
    pub fn finish(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        if let Some(run) = &mut self.run {
            let worked = run.phase == Phase::Work && run.work_ms >= COUNTS_MS;
            if worked {
                run.end_work(&mut events);
            }
            match run.phase {
                _ if worked => run.recover(),
                Phase::Rest => run.recover(),
                Phase::Done => self.run = None,
                _ if run.efforts.is_empty() => self.run = None,
                _ => {
                    run.cue = None;
                    run.done();
                }
            }
        }
        self.publish();
        events
    }

    fn publish(&self) {
        let next = self.run.as_ref().map(Run::state);
        self.state.send_if_modified(|state| {
            let changed = *state != next;
            *state = next;
            changed
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zones;

    const MAX: u16 = 200;

    struct Gym {
        workout: Workout,
        now: u64,
        events: Vec<Event>,
        signals: Vec<(u64, SignalKind)>,
        seen: u32,
    }

    impl Gym {
        /// Ten seconds to get ready, then efforts of the given length in the fourth zone: 160–179.
        fn new(work_s: u32, rest_s: u32, rounds: u8) -> Self {
            let mut workout = Workout::default();
            let plan = Plan {
                warm_up_s: 0,
                work_s,
                zone: 4,
                rest_s,
                rounds,
                sound: true,
            };
            workout.start(plan, 1_000_000);
            Self {
                workout,
                now: 1_000_000,
                events: Vec::new(),
                signals: Vec::new(),
                seen: 0,
            }
        }

        fn go(&mut self, seconds: u64, bpm: impl Into<Option<u16>>) -> Board {
            let bpm = bpm.into();
            for _ in 0..seconds * 5 {
                self.now += 200;
                let zone = bpm.map(|bpm| zones::zone(bpm, MAX));
                self.events.extend(self.workout.step(self.now, bpm, zone));
                let Some(signal) = self.state().map(|s| s.board.signal) else {
                    continue;
                };
                if signal.id != self.seen {
                    self.seen = signal.id;
                    self.signals
                        .push(((self.now - 1_000_000) / 1000, signal.kind));
                }
            }
            self.state().expect("a workout").board
        }

        fn state(&self) -> Option<State> {
            self.workout.state.borrow().clone()
        }

        fn efforts(&self) -> Vec<Effort> {
            self.state().unwrap().efforts
        }

        /// Without the countdown.
        fn heard(&mut self) -> Vec<(u64, SignalKind)> {
            let all = std::mem::take(&mut self.signals);
            let loud = |(_, kind): &(u64, SignalKind)| *kind != SignalKind::Tick;
            all.into_iter().filter(loud).collect()
        }
    }

    #[test]
    fn goes_through_all_parts() {
        let mut gym = Gym::new(60, 30, 2);
        let board = gym.go(9, 100);
        assert_eq!(
            (board.phase, board.left_s, board.round),
            (Phase::Ready, 1, 0)
        );
        let board = gym.go(1, 100);
        assert_eq!(
            (board.phase, board.left_s, board.round),
            (Phase::Work, 60, 1)
        );
        assert_eq!(gym.go(60, 170).phase, Phase::Rest);
        let board = gym.go(30, 150);
        assert_eq!((board.phase, board.round), (Phase::Work, 2));
        assert_eq!(gym.go(60, 170).phase, Phase::Recover);
        let board = gym.go(60, 130);
        assert_eq!((board.phase, board.left_s), (Phase::Done, 0));
        use SignalKind::*;
        let parts = [
            (10, Work),
            (70, Rest),
            (100, Work),
            (160, Rest),
            (220, Done),
        ];
        assert_eq!(gym.heard(), parts);
        assert!(!gym.workout.running());
    }

    #[test]
    fn counts_the_last_three_seconds() {
        let mut gym = Gym::new(60, 30, 1);
        gym.go(10, 100);
        use SignalKind::*;
        assert_eq!(gym.signals, [(7, Tick), (8, Tick), (9, Tick), (10, Work)]);
    }

    #[test]
    fn signals_when_the_heart_rate_leaves_the_zone() {
        let mut gym = Gym::new(600, 30, 1);
        gym.go(10, 100);
        assert_eq!(gym.go(30, 170).cue, Some(Cue::Hold));
        gym.heard();
        // A short visit to another zone is fine.
        assert_eq!(gym.go(4, 185).cue, Some(Cue::Slower));
        gym.go(10, 170);
        assert_eq!(gym.heard(), []);
        // At 54 seconds.
        gym.go(30, 185);
        gym.go(6, 150);
        use SignalKind::*;
        assert_eq!(gym.heard(), [(59, Slower), (79, Slower), (89, Faster)]);
    }

    #[test]
    fn gives_the_heart_time_to_speed_up() {
        let mut gym = Gym::new(600, 30, 1);
        gym.go(10, 100);
        gym.heard();
        assert_eq!(gym.go(59, 120).cue, Some(Cue::Faster));
        assert_eq!(gym.heard(), []);
        gym.go(5, 120);
        assert_eq!(gym.heard(), [(70, SignalKind::Faster)]);
    }

    #[test]
    fn measures_the_fall_in_a_minute() {
        let mut gym = Gym::new(60, 90, 2);
        gym.go(10, 100);
        gym.go(20, 150);
        gym.go(40, 175);
        gym.go(50, 160);
        gym.go(10, 140);
        let worked = Effort {
            zone: 4,
            seconds: 60,
            in_zone_s: 40,
            average: Some(167),
            fall: None,
        };
        let fall = Fall { from: 175, to: 140 };
        let events = [Event::Started, Event::Worked(worked), Event::Fell(fall)];
        assert_eq!(gym.events, events);
        assert_eq!(gym.efforts()[0].fall, Some(fall));
        // What comes later belongs to the next effort.
        gym.go(30, 90);
        assert_eq!(gym.efforts()[0].fall, Some(fall));
        gym.go(60, 178);
        gym.go(60, 138);
        assert_eq!(gym.efforts()[1].fall, Some(Fall { from: 178, to: 138 }));
    }

    #[test]
    fn a_rest_of_exactly_a_minute_is_enough_and_a_shorter_one_is_not() {
        for (rest, known) in [(60, true), (59, false)] {
            let mut gym = Gym::new(60, rest, 2);
            gym.go(10, 100);
            gym.go(60, 170);
            gym.go(61, 120);
            assert_eq!(gym.efforts()[0].fall.is_some(), known, "{rest}");
        }
    }

    #[test]
    fn the_clock_goes_on_without_a_heart_rate() {
        let mut gym = Gym::new(60, 60, 2);
        gym.go(10, 100);
        let board = gym.go(30, None);
        assert_eq!((board.left_s, board.cue), (30, None));
        gym.go(30, None);
        assert_eq!(gym.efforts()[0].average, None);
        gym.go(60, 100);
        // Nothing to compare with.
        assert_eq!(gym.efforts()[0].fall, None);
        // And nothing to wait for at the end.
        assert_eq!(gym.go(60, None).phase, Phase::Done);
    }

    #[test]
    fn a_pause_stops_the_clock_and_spoils_the_fall() {
        let mut gym = Gym::new(60, 90, 2);
        gym.go(10, 100);
        gym.go(60, 170);
        gym.go(20, 150);
        gym.workout.pause(gym.now);
        assert!(!gym.workout.running());
        let board = gym.go(300, 100);
        assert_eq!((board.paused, board.left_s), (true, 70));
        gym.workout.pause(gym.now);
        let board = gym.go(50, 90);
        assert_eq!((board.paused, board.left_s), (false, 20));
        assert_eq!(gym.efforts()[0].fall, None);
    }

    #[test]
    fn a_computer_that_slept_does_not_skip_the_workout() {
        let mut gym = Gym::new(60, 90, 2);
        gym.go(10, 100);
        gym.go(60, 170);
        gym.now += 3_600_000;
        assert!(gym.go(1, 80).left_s >= 85);
        gym.go(60, 80);
        assert_eq!(gym.efforts()[0].fall, None);
    }

    #[test]
    fn finishing_early_keeps_the_effort_and_still_measures_the_fall() {
        let mut gym = Gym::new(1800, 60, 1);
        gym.go(10, 100);
        gym.go(600, 170);
        let events = gym.workout.finish();
        assert!(matches!(events[..], [Event::Worked(e)] if e.seconds == 600));
        assert_eq!(gym.go(1, 168).phase, Phase::Recover);
        assert_eq!(gym.go(59, 130).phase, Phase::Done);
        assert_eq!(gym.efforts()[0].fall, Some(Fall { from: 170, to: 130 }));
        gym.workout.finish();
        assert_eq!(gym.state(), None);
    }

    #[test]
    fn finishing_in_a_rest_waits_only_for_the_rest_of_the_minute() {
        let mut gym = Gym::new(60, 120, 3);
        gym.go(10, 100);
        gym.go(60, 170);
        gym.go(20, 150);
        gym.workout.finish();
        assert_eq!(gym.state().unwrap().board.left_s, 40);
        gym.go(40, 125);
        assert_eq!(gym.efforts()[0].fall, Some(Fall { from: 170, to: 125 }));
        // Not in a hurry to start the next effort.
        assert_eq!(gym.go(100, 90).phase, Phase::Done);
    }

    #[test]
    fn finishing_before_anything_was_done_leaves_nothing() {
        let mut gym = Gym::new(60, 60, 3);
        gym.go(15, 100);
        assert_eq!(gym.workout.finish(), []);
        assert_eq!(gym.state(), None);
    }

    #[test]
    fn finishing_while_paused_goes_to_the_results() {
        let mut gym = Gym::new(600, 60, 3);
        gym.go(10, 100);
        gym.go(100, 170);
        gym.workout.pause(gym.now);
        gym.workout.finish();
        let board = gym.state().unwrap().board;
        assert_eq!((board.phase, board.paused), (Phase::Done, false));
        assert_eq!(gym.efforts().len(), 1);
    }

    #[test]
    fn nonsense_from_the_page_is_corrected() {
        let plan = Plan {
            warm_up_s: u32::MAX,
            work_s: 0,
            zone: 9,
            rest_s: 0,
            rounds: 0,
            sound: false,
        };
        let plan = plan.checked();
        assert_eq!((plan.warm_up_s, plan.work_s, plan.rest_s), (3600, 10, 10));
        assert_eq!((plan.zone, plan.rounds), (5, 1));
    }
}
