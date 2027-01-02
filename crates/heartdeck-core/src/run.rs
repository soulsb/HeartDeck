//! A run on a treadmill: how far, how long and how fast. It begins by itself when the belt moves.

use serde::Serialize;
use tokio::sync::watch;

use crate::{state::Status, treadmill::Belt};

/// A full kilometer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Kilometer {
    /// Which one it was. Zero before the first.
    pub number: u32,
    pub seconds: u32,
    /// How many seconds longer than the one before, so less than zero is faster.
    pub change: Option<i32>,
}

/// What the big screen shows, on a phone too.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Board {
    /// The belt is moving.
    pub moving: bool,
    pub meters: f64,
    /// Time with a moving belt.
    pub seconds: u32,
    /// Kilometers per hour. `None` while the treadmill is not connected.
    pub speed: Option<f64>,
    /// Percent.
    pub incline: Option<f64>,
    /// Meters up.
    pub climb: f64,
    /// Seconds for a kilometer, now and over the whole run.
    pub pace: Option<u32>,
    pub average: Option<u32>,
    /// The latest one. A page celebrates every new number.
    pub kilometer: Kilometer,
    /// Whether that is heard too.
    pub sound: bool,
}

/// Slower is a belt that is stopping.
const MOVES: f64 = 0.3;
/// The console gives meters, but some treadmills round them more.
const TRUST_M: f64 = 60.0;
/// A longer silence says nothing about the speed in between.
const SILENCE_MS: u64 = 5000;
/// A break of this length ends the run, as it ends a session.
const END_AFTER_MS: u64 = 10 * 60 * 1000;
/// Faster than anybody, in meters per second.
const FASTEST: f64 = 12.5;

/// Time for a kilometer. Nothing useful can be said about a crawl.
pub fn pace(meters: f64, seconds: f64) -> Option<u32> {
    let pace = seconds / meters * 1000.0;
    (meters >= 10.0 && pace <= 3600.0).then(|| pace.round() as u32)
}

struct Run {
    /// Time of the last message, and of the last one with a moving belt.
    last: u64,
    moved: u64,
    speed: f64,
    connected: bool,
    incline: Option<f64>,
    /// The console, until it turns out to stand still while the belt moves.
    total: Option<u32>,
    trusted: bool,
    /// Meters up to the last change on the console, and those since then by the speed.
    sure: f64,
    guessed: f64,
    meters: f64,
    climb: f64,
    moving_ms: u64,
    /// Time of the run at the last full kilometer.
    split_ms: u64,
    kilometer: Kilometer,
}

impl Run {
    fn new(belt: &Belt, now: u64) -> Self {
        Self {
            last: now,
            moved: now,
            speed: belt.speed.unwrap_or_default(),
            connected: true,
            incline: belt.incline,
            total: belt.total,
            trusted: true,
            sure: 0.0,
            guessed: 0.0,
            meters: 0.0,
            climb: 0.0,
            moving_ms: 0,
            split_ms: 0,
            kilometer: Kilometer {
                number: 0,
                seconds: 0,
                change: None,
            },
        }
    }

    fn feed(&mut self, belt: &Belt, now: u64) {
        let gap = now.saturating_sub(self.last);
        self.last = now;
        let speed = belt.speed.unwrap_or_default();
        let before = self.meters;
        let heard = gap <= SILENCE_MS;
        let went = self.speed > MOVES || speed > MOVES;
        if heard && went {
            self.guessed += (self.speed + speed) / 2.0 / 3.6 * gap as f64 / 1000.0;
            self.moving_ms += gap;
        }
        if let (Some(old), Some(new)) = (self.total, belt.total) {
            let gained = f64::from(new) - f64::from(old);
            let possible = FASTEST * gap.max(1000) as f64 / 1000.0 + TRUST_M;
            if self.trusted && gained > 0.0 && gained <= possible {
                self.sure += gained;
                self.guessed = 0.0;
                if !heard {
                    // The run went on while the connection was lost.
                    self.moving_ms += gap;
                }
            }
        }
        if self.guessed > TRUST_M {
            self.trusted = self.total.is_none();
            self.sure += self.guessed;
            self.guessed = 0.0;
        }
        self.total = belt.total.or(self.total);
        // What was shown once is not taken back.
        self.meters = self.meters.max(self.sure + self.guessed);
        let gained = self.meters - before;
        self.climb += gained * self.incline.unwrap_or_default().max(0.0) / 100.0;
        self.speed = speed;
        self.connected = belt.status == Status::Connected && belt.speed.is_some();
        self.incline = belt.incline;
        if speed > MOVES {
            self.moved = now;
        }
        let full = (self.meters / 1000.0) as u32;
        if full > self.kilometer.number {
            let over = (self.meters - f64::from(full) * 1000.0) / gained.max(0.001);
            let crossed = self.moving_ms - (over.min(1.0) * gap as f64) as u64;
            let crossed = crossed.max(self.split_ms);
            // After a lost connection there may be more than one.
            let count = u64::from(full - self.kilometer.number);
            let seconds = ((crossed - self.split_ms) as f64 / count as f64 / 1000.0).round() as u32;
            let first = self.kilometer.number == 0;
            self.kilometer = Kilometer {
                number: full,
                seconds,
                change: (!first).then(|| seconds as i32 - self.kilometer.seconds as i32),
            };
            self.split_ms = crossed;
        }
    }

    fn board(&self, sound: bool) -> Board {
        let moving = self.connected && self.speed > MOVES;
        let seconds = self.moving_ms as f64 / 1000.0;
        let round = |value: f64| (value * 10.0).round() / 10.0;
        Board {
            moving,
            meters: round(self.meters),
            seconds: seconds as u32,
            speed: self.connected.then_some(self.speed),
            incline: self.incline,
            climb: round(self.climb),
            pace: moving.then(|| pace(self.speed * 1000.0, 3600.0)).flatten(),
            average: pace(self.meters, seconds),
            kilometer: self.kilometer,
            sound,
        }
    }
}

/// Follows the treadmill and keeps the current run.
#[derive(Default)]
pub struct Runner {
    run: Option<Run>,
    sound: bool,
    board: watch::Sender<Option<Board>>,
}

impl Runner {
    pub fn subscribe(&self) -> watch::Receiver<Option<Board>> {
        self.board.subscribe()
    }

    pub fn set_sound(&mut self, on: bool) {
        self.sound = on;
    }

    /// Takes every state of the treadmill.
    pub fn feed(&mut self, belt: &Belt, now: u64) {
        if belt.status == Status::Idle {
            self.finish();
            return;
        }
        self.expire(now);
        match &mut self.run {
            Some(run) => run.feed(belt, now),
            None if belt.speed.is_some_and(|speed| speed > MOVES) => {
                self.run = Some(Run::new(belt, now));
            }
            None => {}
        }
        self.publish();
    }

    /// Notices that nothing comes any more. Called every second.
    pub fn tick(&mut self, now: u64) {
        self.expire(now);
        if let Some(run) = &mut self.run {
            // A stopped treadmill may say nothing at all.
            if now.saturating_sub(run.last) > SILENCE_MS {
                run.speed = 0.0;
            }
        }
        self.publish();
    }

    fn expire(&mut self, now: u64) {
        let over = |run: &Run| now.saturating_sub(run.moved) > END_AFTER_MS;
        if self.run.as_ref().is_some_and(over) {
            self.run = None;
        }
    }

    /// The next step on the belt begins a new run.
    pub fn finish(&mut self) {
        self.run = None;
        self.publish();
    }

    fn publish(&self) {
        let board = self.run.as_ref().map(|run| run.board(self.sound));
        self.board.send_if_modified(|old| {
            let changed = *old != board;
            *old = board;
            changed
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn belt(speed: f64, total: Option<u32>) -> Belt {
        Belt {
            status: Status::Connected,
            speed: Some(speed),
            incline: Some(2.0),
            total,
            updated_at: 0,
        }
    }

    /// One message per second. Gives the board at the end.
    fn play(
        runner: &mut Runner,
        seconds: std::ops::Range<u64>,
        each: impl Fn(u64) -> Belt,
    ) -> Board {
        for second in seconds {
            runner.feed(&each(second), second * 1000);
        }
        let board = runner.subscribe().borrow().clone();
        board.expect("a run")
    }

    #[test]
    fn a_run_begins_with_the_belt_and_counts_from_zero() {
        let mut runner = Runner::default();
        runner.feed(&belt(0.0, Some(500)), 0);
        assert_eq!(*runner.subscribe().borrow(), None);
        // 12 km/h, and the console shows only every tenth meter.
        let console = |s: u64| Some(500 + (s as f64 / 0.3) as u32 / 10 * 10);
        let board = play(&mut runner, 0..601, |s| belt(12.0, console(s)));
        assert!((board.meters - 2000.0).abs() < 11.0, "{}", board.meters);
        assert_eq!((board.seconds, board.pace), (600, Some(300)));
        assert!((board.climb - 40.0).abs() < 1.0);
        assert!(board.average.unwrap().abs_diff(300) <= 2);
        let Kilometer {
            number,
            seconds,
            change,
        } = board.kilometer;
        assert_eq!(number, 2);
        assert!(seconds.abs_diff(300) <= 4 && change.unwrap().abs() <= 8);
    }

    #[test]
    fn a_treadmill_without_a_useful_distance_is_counted_by_its_speed() {
        for total in [None, Some(0)] {
            let mut runner = Runner::default();
            let board = play(&mut runner, 0..361, |_| belt(10.0, total));
            assert!((board.meters - 1000.0).abs() < 1.0, "{}", board.meters);
        }
    }

    #[test]
    fn standing_is_a_pause_and_a_long_one_ends_the_run() {
        let mut runner = Runner::default();
        play(&mut runner, 0..101, |_| belt(9.0, None));
        let board = play(&mut runner, 101..200, |_| belt(0.0, None));
        assert_eq!((board.moving, board.pace), (false, None));
        assert!(board.seconds <= 101 && board.meters > 240.0);
        let board = play(&mut runner, 200..301, |_| belt(9.0, None));
        assert!(board.meters > 490.0);
        for second in 301..1000 {
            runner.tick(second * 1000);
        }
        assert_eq!(*runner.subscribe().borrow(), None);
        let board = play(&mut runner, 1000..1011, |_| belt(9.0, None));
        assert!(board.meters < 30.0);
    }

    #[test]
    fn a_lost_connection_is_made_up_for_and_a_console_reset_is_not_a_loss() {
        let mut runner = Runner::default();
        let console = |s: u64| Some((s * 3) as u32);
        play(&mut runner, 0..100, |s| belt(10.8, console(s)));
        let lost = Belt {
            status: Status::Reconnecting,
            speed: None,
            ..belt(0.0, console(99))
        };
        runner.feed(&lost, 100_000);
        assert_eq!(runner.subscribe().borrow().as_ref().unwrap().speed, None);
        let board = play(&mut runner, 160..200, |s| belt(10.8, console(s)));
        assert!((board.meters - 597.0).abs() < 8.0, "{}", board.meters);
        assert!(board.seconds.abs_diff(199) <= 3, "{}", board.seconds);
        let board = play(&mut runner, 200..300, |s| belt(10.8, console(s - 200)));
        assert!((board.meters - 897.0).abs() < 12.0, "{}", board.meters);
    }

    #[test]
    fn silence_is_a_standing_belt_and_no_treadmill_is_no_run() {
        let mut runner = Runner::default();
        play(&mut runner, 0..60, |_| belt(9.0, None));
        runner.tick(70_000);
        assert!(!runner.subscribe().borrow().as_ref().unwrap().moving);
        runner.feed(&Belt::default(), 71_000);
        assert_eq!(*runner.subscribe().borrow(), None);
    }
}
