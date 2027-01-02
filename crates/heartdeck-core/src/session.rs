//! Recording of the heart rate and what can be told from it afterwards.
//!
//! One session is one small text file named after its start in Unix milliseconds:
//!
//! ```text
//! {"v":1,"device":"Polar H10"}
//! 0 72
//! 1004 73
//! 2010 -
//! ```
//!
//! A line is the time since the start in milliseconds and the heart rate, or `-` when there is
//! none any more. Lines go to the file one by one, so a crash loses at most the last of them.
//!
//! Everything else starts with `@`, and readers skip what they do not know:
//!
//! ```text
//! 2010 @game Counter-Strike 2     the game that is played from now on, nothing if none
//! 2010 @rr 833,840                milliseconds between beats
//! 5300 @kill                      also @death, @round, @tilt and @complete
//! 6000 @try 12 128 Stereo Madness  attempt (0 in practice), number and name of a level
//! 7000 @at 43                      percent of the level reached by now
//! 8000 @start                      an effort of a workout begins
//! 9000 @work 4 120 95 168          a finished effort of a workout: zone, its seconds, those in the
//!                                  zone, average heart rate or `-`
//! 69000 @fall 171 143              heart rate at the end of that effort and a minute later
//! 70000 @belt 1234.5 10.5 2       meters run, speed in km/h and incline in percent
//! 90000 @distance 5200            meters that the user has added by hand, the last one counts
//! ```

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use chrono::{DateTime, Local, TimeZone};
use serde::{Deserialize, Serialize};

use crate::{
    fit::{self, Activity, Lap, LapKind, Sport, Spot, Summary},
    run::{self, Board},
    state::{HrState, SourceKind},
    workout::{Effort, Event, Fall},
    zones,
};

/// Without a heart rate for this long the session is over and the next value starts a new one.
const END_AFTER_MS: u64 = 10 * 60 * 1000;
/// A value is not trusted for longer than this: sensors send one about every second.
const HOLD_MS: u64 = 5000;
/// How long the last value before a break counts.
const LAST_MS: u64 = 1000;
/// Treadmills send a message about every second.
const BELT_EVERY_MS: u64 = 900;
/// Anything shorter is a test of the sensor, not a session.
const SHORTEST_MS: u64 = 30_000;
/// How often the system is asked to really put the file on the disk, in case the power goes out.
const SYNC_EVERY_MS: u64 = 30_000;

#[derive(Serialize, Deserialize)]
struct Header {
    v: u32,
    device: Option<String>,
    /// Number of the sensor: two of the same model have one name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sensor: Option<String>,
    /// Maximum heart rate of the person, if it is not the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max: Option<u16>,
}

/// Something that happened, shown on the chart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Kill,
    Death,
    /// The end of a round or of a match.
    Round,
    /// The user was angry.
    Tilt,
    /// A level is done.
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    Start,
    Move,
    Death,
    Complete,
}

/// Something that happened in a level that is passed from 0 to 100 percent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub kind: StepKind,
    /// Number and name.
    pub level: String,
    /// Zero in practice, which says nothing about the level as a whole.
    pub attempt: u32,
    pub percent: Option<u8>,
}

const MARKS: [(&str, Mark); 5] = [
    ("@kill", Mark::Kill),
    ("@death", Mark::Death),
    ("@round", Mark::Round),
    ("@tilt", Mark::Tilt),
    ("@complete", Mark::Complete),
];

#[derive(Debug, Clone, Copy, PartialEq)]
struct Sample {
    at: u64,
    bpm: Option<u16>,
}

struct Running {
    start: u64,
    file: File,
    device: Option<String>,
    owner: Owner,
    last: Sample,
    /// The attempt that was written last.
    attempt: String,
    /// When the treadmill was written last, and whether it was moving.
    belt: (u64, bool),
    /// Time of the last real heart rate.
    pulse: u64,
    synced: u64,
}

/// Whose sensor is recorded.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Owner {
    pub sensor: Option<String>,
    /// `None` for the user, whose maximum is in the settings and may be corrected later.
    pub max_hr: Option<u16>,
}

pub struct Recorder {
    dir: PathBuf,
    owner: Owner,
    enabled: bool,
    running: Option<Running>,
    /// The game that is played now.
    game: Option<String>,
    /// After a disk error nothing is written until the source changes, instead of failing every second.
    failed: bool,
}

impl Recorder {
    pub fn new(dir: PathBuf, enabled: bool) -> Self {
        Self {
            dir,
            owner: Owner::default(),
            enabled,
            running: None,
            game: None,
            failed: false,
        }
    }

    /// Another sensor starts a session of its own.
    pub fn set_owner(&mut self, owner: Owner) {
        if self.owner.sensor != owner.sensor {
            self.finish();
        }
        self.owner = owner;
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.finish();
        }
    }

    /// Takes every new state. The error is reported once per problem.
    pub fn feed(&mut self, state: &HrState) -> io::Result<()> {
        let real = !matches!(state.source, None | Some(SourceKind::Simulator));
        let owner = &self.owner;
        let same_device =
            |r: &Running| real && r.device == state.device && r.owner.sensor == owner.sensor;
        if !self.running.as_ref().is_some_and(same_device) {
            self.finish();
            if !real {
                self.failed = false;
            }
        }
        if !real || !self.enabled || self.failed {
            return Ok(());
        }
        let result = self.write(state);
        if result.is_err() {
            self.failed = true;
            self.finish();
        }
        result
    }

    /// Remembers which game is played from now on. Works before a session has started too.
    pub fn set_game(&mut self, game: Option<String>, now: u64) -> io::Result<()> {
        if self.game == game {
            return Ok(());
        }
        // A line of the file must stay one line.
        self.game = game.map(|name| name.replace(['\n', '\r'], " "));
        // A game that is started again writes its level again.
        if let Some(running) = &mut self.running {
            running.attempt.clear();
        }
        let line = game_line(self.game.as_deref());
        self.note(now, &line)
    }

    /// Puts a mark on the current session. Without one there is nothing to mark.
    pub fn mark(&mut self, mark: Mark, now: u64) -> io::Result<()> {
        let name = MARKS
            .iter()
            .find(|(_, m)| *m == mark)
            .map(|(name, _)| *name);
        self.note(now, name.unwrap_or_default())
    }

    /// Writes down the way through a level. Every step says where it is, so a session may start in
    /// the middle of an attempt.
    pub fn step(&mut self, step: &Step, now: u64) -> io::Result<()> {
        let Some(running) = &mut self.running else {
            return Ok(());
        };
        let attempt = format!("@try {} {}", step.attempt, step.level);
        if running.attempt != attempt {
            running.attempt.clone_from(&attempt);
            self.note(now, &attempt)?;
        }
        if let (1.., Some(percent)) = (step.attempt, step.percent) {
            self.note(now, &format!("@at {percent}"))?;
        }
        match step.kind {
            StepKind::Start | StepKind::Move => Ok(()),
            StepKind::Death => self.mark(Mark::Death, now),
            StepKind::Complete => self.mark(Mark::Complete, now),
        }
    }

    /// Writes down what a workout has found out.
    pub fn workout(&mut self, event: &Event, now: u64) -> io::Result<()> {
        let line = match event {
            Event::Started => "@start".into(),
            Event::Worked(effort) => {
                let average = effort.average.map_or("-".into(), |bpm| bpm.to_string());
                let Effort {
                    zone,
                    seconds,
                    in_zone_s,
                    ..
                } = effort;
                format!("@work {zone} {seconds} {in_zone_s} {average}")
            }
            Event::Fell(Fall { from, to }) => format!("@fall {from} {to}"),
        };
        self.note(now, &line)
    }

    /// Writes down where the run is. Called more often than is needed.
    pub fn run(&mut self, board: &Board, now: u64) -> io::Result<()> {
        let Some(running) = &mut self.running else {
            return Ok(());
        };
        let (at, moved) = running.belt;
        // Standing is written once.
        let due = if moved {
            !board.moving || now.saturating_sub(at) >= BELT_EVERY_MS
        } else {
            board.moving
        };
        if !due {
            return Ok(());
        }
        running.belt = (now, board.moving);
        let speed = board.speed.filter(|_| board.moving).unwrap_or_default();
        let incline = board.incline.unwrap_or_default();
        self.note(now, &format!("@belt {} {speed} {incline}", board.meters))
    }

    fn note(&mut self, now: u64, text: &str) -> io::Result<()> {
        match &mut self.running {
            Some(running) => {
                let at = now.saturating_sub(running.start).max(running.last.at);
                running.file.write_all(format!("{at} {text}\n").as_bytes())
            }
            None => Ok(()),
        }
    }

    fn write(&mut self, state: &HrState) -> io::Result<()> {
        let now = state.updated_at;
        let expired = |r: &Running| now.saturating_sub(r.start + r.pulse) > END_AFTER_MS;
        if state.bpm.is_some() && self.running.as_ref().is_some_and(expired) {
            self.finish();
        }
        let running = match &mut self.running {
            Some(running) => running,
            None if state.bpm.is_none() => return Ok(()),
            None => {
                self.running
                    .insert(create(&self.dir, state, &self.owner, self.game.as_deref())?)
            }
        };
        // The clock of the computer may be set back in the middle of a session.
        let at = now.saturating_sub(running.start).max(running.last.at);
        if state.bpm.is_none() && running.last.bpm.is_none() {
            return Ok(());
        }
        running.last = Sample { at, bpm: state.bpm };
        let line = match state.bpm {
            Some(bpm) => {
                running.pulse = at;
                let beats: Vec<_> = state.rr_ms.iter().map(u16::to_string).collect();
                match beats.as_slice() {
                    [] => format!("{at} {bpm}\n"),
                    beats => format!("{at} {bpm}\n{at} @rr {}\n", beats.join(",")),
                }
            }
            None => format!("{at} -\n"),
        };
        running.file.write_all(line.as_bytes())?;
        if at - running.synced > SYNC_EVERY_MS {
            running.synced = at;
            running.file.sync_data()?;
        }
        Ok(())
    }

    /// Ends the current session. A very short one is thrown away.
    pub fn finish(&mut self) {
        let Some(running) = self.running.take() else {
            return;
        };
        drop(running.file);
        if running.pulse < SHORTEST_MS {
            let _ = fs::remove_file(path(&self.dir, running.start));
        }
    }

    /// Start of the session that is being recorded now.
    fn live(&self, now: u64) -> Option<u64> {
        let running = self.running.as_ref()?;
        (now.saturating_sub(running.start + running.pulse) <= END_AFTER_MS).then_some(running.start)
    }

    pub fn history(&self) -> History {
        let now = Local::now().timestamp_millis() as u64;
        History {
            dir: self.dir.clone(),
            live: self.live(now),
            others: Vec::new(),
        }
    }

    /// Lets go of the session if it is this one, because its file is about to be deleted.
    pub fn forget(&mut self, id: u64) {
        if self.running.as_ref().is_some_and(|r| r.start == id) {
            self.running = None;
        }
    }

    /// Lets go of any session.
    pub fn forget_all(&mut self) {
        self.running = None;
    }

    /// Keeps how far the user ran, for a treadmill that does not tell it. Zero takes it away.
    pub fn add_distance(&mut self, id: u64, meters: f64) -> io::Result<()> {
        // Without `create`: a session that was deleted meanwhile must not come back.
        let mut file = OpenOptions::new().append(true).open(path(&self.dir, id))?;
        let meters = meters.clamp(0.0, 500_000.0).round();
        let at = self.running.as_ref().filter(|r| r.start == id);
        let at = at.map_or(0, |r| r.last.at);
        file.write_all(format!("{at} @distance {meters}\n").as_bytes())
    }

    pub fn delete(&mut self, id: u64) -> io::Result<()> {
        self.forget(id);
        fs::remove_file(path(&self.dir, id))
    }

    /// Deletes the whole history, the current session included. It goes on as a new one.
    pub fn delete_all(&mut self) -> io::Result<()> {
        self.running = None;
        for id in ids(&self.dir) {
            fs::remove_file(path(&self.dir, id))?;
        }
        Ok(())
    }
}

/// Local start time in a form that every system allows in a file name.
pub fn file_time(id: u64) -> String {
    let start = DateTime::from_timestamp_millis(id as i64).unwrap_or_default();
    start
        .with_timezone(&Local)
        .format("%Y-%m-%d %H-%M")
        .to_string()
}

fn path(dir: &Path, id: u64) -> PathBuf {
    dir.join(format!("{id}.txt"))
}

fn ids(dir: &Path) -> Vec<u64> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .filter_map(|e| e.file_name().to_str()?.strip_suffix(".txt")?.parse().ok())
        .collect()
}

fn game_line(game: Option<&str>) -> String {
    format!("@game {}", game.unwrap_or_default())
}

fn create(dir: &Path, state: &HrState, owner: &Owner, game: Option<&str>) -> io::Result<Running> {
    fs::create_dir_all(dir)?;
    let mut start = state.updated_at;
    let mut file = loop {
        let mut options = OpenOptions::new();
        match options.create_new(true).append(true).open(path(dir, start)) {
            // Two sensors may begin in the same millisecond.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => start += 1,
            result => break result?,
        }
    };
    let header = Header {
        v: 1,
        device: state.device.clone(),
        sensor: owner.sensor.clone(),
        max: owner.max_hr,
    };
    let mut head = format!("{}\n", serde_json::to_string(&header)?);
    if game.is_some() {
        head += &format!("0 {}\n", game_line(game));
    }
    file.write_all(head.as_bytes())?;
    Ok(Running {
        start,
        file,
        device: state.device.clone(),
        owner: owner.clone(),
        last: Sample { at: 0, bpm: None },
        attempt: String::new(),
        belt: (0, false),
        pulse: 0,
        synced: 0,
    })
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stats {
    /// Time from the first to the last heart rate, breaks included.
    pub duration_ms: u64,
    /// Time with a heart rate. The average and the zones count only this.
    pub measured_ms: u64,
    pub min: u16,
    pub average: u16,
    pub max: u16,
    pub zones_ms: [u64; 5],
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionInfo {
    /// Start in Unix milliseconds.
    pub id: u64,
    pub device: Option<String>,
    pub sensor: Option<String>,
    /// Still being recorded.
    pub live: bool,
    pub stats: Stats,
    /// Games in the order they were first played.
    pub games: Vec<GameStats>,
    pub run: Option<RunStats>,
}

/// The run of a session.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunStats {
    pub meters: f64,
    /// Time with a moving belt.
    pub moving_ms: u64,
    /// Meters up.
    pub climb: f64,
    /// Seconds for a kilometer.
    pub pace: Option<u32>,
    /// The fastest full kilometer, in seconds.
    pub best: Option<u32>,
    /// The user has added the distance, so nothing is known about the speed on the way.
    pub by_hand: bool,
}

/// A kilometer of a run. The last one may be shorter.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Split {
    pub meters: f64,
    pub seconds: f64,
    pub pace: Option<u32>,
    /// Average heart rate.
    pub bpm: Option<u16>,
    #[serde(skip)]
    to: u64,
}

/// The part of a session spent in one game.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GameStats {
    pub name: String,
    pub stats: Stats,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SessionDetails {
    #[serde(flatten)]
    pub info: SessionInfo,
    /// Lowest heart rate of each zone.
    pub borders: [u16; 5],
    /// Pieces of the chart without breaks inside: milliseconds from the start and heart rate.
    pub segments: Vec<Vec<(u64, f32)>>,
    pub marks: Vec<(u64, Mark)>,
    /// From when to when which game was played.
    pub plays: Vec<(u64, u64, String)>,
    /// Those with the most attempts first.
    pub levels: Vec<Level>,
    /// Where the game is at the end of the recording.
    pub playing: Option<Playing>,
    /// Finished efforts of workouts.
    pub efforts: Vec<Effort>,
    pub splits: Vec<Split>,
}

/// The level that is played now.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Playing {
    pub name: String,
    /// Its place in the list of levels. `None` if it was only practiced so far.
    pub level: Option<usize>,
    pub practice: bool,
    /// Percent of the current attempt.
    pub percent: Option<u8>,
}

/// All attempts at one level, practice left out.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Level {
    /// Number and name, because names alone repeat.
    pub key: String,
    pub name: String,
    pub attempts: u32,
    /// The farthest percent, if the level has percents.
    pub best: Option<u8>,
    pub completed: bool,
    pub deaths: u32,
    pub parts: Vec<Part>,
    /// Every attempt from the first to the last.
    pub tries: Vec<Try>,
}

/// One attempt at a level.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Try {
    /// Milliseconds from the start of the session.
    pub at: u64,
    /// The farthest percent, if the level has percents.
    pub percent: Option<u8>,
    /// Highest heart rate.
    pub bpm: Option<u16>,
    pub end: Option<End>,
}

/// How an attempt ended. Leaving the level is no end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    Death,
    Complete,
}

/// A piece of a level, [`PART`] percent long.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Part {
    pub from: u8,
    /// Average over all attempts that came here.
    pub bpm: u16,
    pub deaths: u32,
}

pub const PART: u8 = 5;

/// One file as it was read.
struct Record {
    info: SessionInfo,
    max_hr: u16,
    samples: Vec<Sample>,
    marks: Vec<(u64, Mark)>,
    plays: Vec<(u64, u64, String)>,
    levels: Vec<Level>,
    playing: Option<Playing>,
    efforts: Vec<Effort>,
    /// From when to when each of them went on.
    spans: Vec<(u64, u64)>,
    course: Vec<Spot>,
    splits: Vec<Split>,
}

/// Reads saved sessions. Does not hold the recorder, so slow disks do not delay the recording.
pub struct History {
    dir: PathBuf,
    live: Option<u64>,
    /// Sessions of other people that are going on.
    others: Vec<u64>,
}

impl History {
    /// Takes in what another recorder is writing.
    pub fn with(mut self, other: &Recorder) -> Self {
        self.others.extend(other.history().live);
        self
    }

    /// Newest first. A file that cannot be read is skipped.
    pub fn list(&self, max_hr: u16) -> Vec<SessionInfo> {
        let mut ids = ids(&self.dir);
        ids.sort_unstable_by(|a, b| b.cmp(a));
        ids.into_iter()
            .filter_map(|id| Some(self.read(id, max_hr).ok()?.info))
            .filter(|info| info.live || info.stats.duration_ms >= SHORTEST_MS)
            .collect()
    }

    pub fn details(&self, id: u64, max_hr: u16, points: u64) -> io::Result<SessionDetails> {
        let Record {
            info,
            max_hr,
            samples,
            marks,
            plays,
            levels,
            playing,
            efforts,
            splits,
            ..
        } = self.read(id, max_hr)?;
        let lowest = |zone| (0..=max_hr).find(|&bpm| zones::zone(bpm, max_hr) == zone);
        Ok(SessionDetails {
            segments: segments(&samples, info.stats.duration_ms / points.max(1)),
            borders: [1, 2, 3, 4, 5].map(|zone| lowest(zone).unwrap_or(max_hr)),
            info,
            marks,
            plays,
            levels,
            playing,
            efforts,
            splits,
        })
    }

    /// The session that is being recorded now.
    pub fn live(&self, max_hr: u16, points: u64) -> Option<SessionDetails> {
        self.details(self.live?, max_hr, points).ok()
    }

    /// The whole session as a table for Excel and similar programs.
    pub fn csv(&self, id: u64, max_hr: u16, russian: bool) -> io::Result<String> {
        self.csv_in(&Local, id, max_hr, russian)
    }

    fn csv_in<Z: TimeZone>(
        &self,
        zone: &Z,
        id: u64,
        max_hr: u16,
        russian: bool,
    ) -> io::Result<String>
    where
        Z::Offset: std::fmt::Display,
    {
        let Record {
            samples,
            max_hr,
            course,
            info,
            ..
        } = self.read(id, max_hr)?;
        // Without a treadmill the last two columns are left out.
        let belt = info.run.is_some_and(|run| !run.by_hand);
        // Excel splits columns by the separator of the system language and needs the byte
        // order mark to read anything but Latin letters.
        let (separator, titles) = if russian {
            (
                ';',
                [
                    "Время",
                    "Секунды от начала",
                    "Пульс, уд/мин",
                    "Зона",
                    "Дистанция, м",
                    "Скорость, км/ч",
                ],
            )
        } else {
            (
                ',',
                [
                    "Time",
                    "Seconds from start",
                    "\"Heart rate, bpm\"",
                    "Zone",
                    "\"Distance, m\"",
                    "\"Speed, km/h\"",
                ],
            )
        };
        let row = |cells: [String; 6]| {
            let cells = &cells[..if belt { 6 } else { 4 }];
            cells.join(&separator.to_string()) + "\r\n"
        };
        let decimal = |number: f64| {
            let text = format!("{number:.1}");
            if russian {
                text.replace('.', ",")
            } else {
                text
            }
        };
        let mut csv = String::from('\u{feff}') + &row(titles.map(String::from));
        for Sample { at, bpm } in samples {
            let time = DateTime::from_timestamp_millis((id + at) as i64).unwrap_or_default();
            let spot = fit::place(&course, at);
            csv += &row([
                time.with_timezone(zone)
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string(),
                (at / 1000).to_string(),
                bpm.map_or(String::new(), |b| b.to_string()),
                bpm.map_or(String::new(), |b| zones::zone(b, max_hr).to_string()),
                spot.map_or(String::new(), |s| format!("{:.0}", s.meters)),
                spot.and_then(|s| s.speed)
                    .map_or(String::new(), |speed| decimal(speed * 3.6)),
            ]);
        }
        Ok(csv)
    }

    /// The whole session as a FIT file, which Strava, Garmin Connect and others read.
    pub fn fit(&self, id: u64, max_hr: u16, sport: Sport) -> io::Result<Vec<u8>> {
        let record = self.read(id, max_hr)?;
        let (samples, max_hr) = (&record.samples, record.max_hr);
        let summary = |from: u64, to: u64| {
            let inside = |s: &&Sample| (from..to).contains(&s.at);
            let part: Vec<_> = samples.iter().filter(inside).copied().collect();
            stats(&part, max_hr).map(|s| Summary {
                min: s.min,
                average: s.average,
                max: s.max,
            })
        };
        let beats: Vec<_> = samples
            .iter()
            .filter_map(|s| Some((s.at, s.bpm?)))
            .collect();
        let (Some(&(first, _)), Some(&(last, _))) = (beats.first(), beats.last()) else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        // Everything around the efforts is a lap too: together they make the whole session.
        let mut parts = Vec::new();
        let mut from = first;
        for (i, &(start, end)) in record.spans.iter().enumerate() {
            let kind = if i == 0 {
                LapKind::WarmUp
            } else {
                LapKind::Rest
            };
            parts.push((from, start, kind));
            parts.push((start, end, LapKind::Active));
            from = end;
        }
        let kind = match record.spans.len() {
            0 => LapKind::Active,
            _ => LapKind::CoolDown,
        };
        // A run without intervals gets a lap for every kilometer.
        if record.spans.is_empty() {
            for split in record.splits.iter().filter(|s| s.to > first && s.to < last) {
                parts.push((from, split.to, LapKind::Active));
                from = split.to;
            }
        }
        parts.push((from, last, kind));
        let laps = parts.into_iter().map(|(from, to, kind)| Lap {
            from,
            to,
            kind,
            summary: summary(from, to + u64::from(to == last)),
        });
        let start = DateTime::from_timestamp_millis(id as i64).unwrap_or_default();
        Ok(fit::encode(&Activity {
            start: id,
            offset_s: start.with_timezone(&Local).offset().local_minus_utc(),
            sport,
            summary: summary(first, last + 1),
            laps: laps.collect(),
            beats,
            course: record.course,
            climb: record.info.run.map_or(0.0, |run| run.climb),
            by_distance: record.spans.is_empty() && !record.splits.is_empty(),
        }))
    }

    fn read(&self, id: u64, max_hr: u16) -> io::Result<Record> {
        let text = String::from_utf8_lossy(&fs::read(path(&self.dir, id))?).into_owned();
        // What follows the last line end was cut off by a crash.
        let whole = text.rsplit_once('\n').map_or("", |(whole, _)| whole);
        let mut lines = whole.lines();
        let header: Header = serde_json::from_str(lines.next().unwrap_or_default())?;
        let max_hr = header.max.unwrap_or(max_hr);
        let (mut samples, mut marks, mut switches) = (Vec::new(), Vec::new(), Vec::new());
        let mut levels = Levels::default();
        let mut efforts: Vec<Effort> = Vec::new();
        let (mut began, mut spans) = (None, Vec::new());
        let (mut belt, mut added) = (Vec::new(), None);
        for (at, text) in lines.filter_map(|line| line.split_once(' ')) {
            let Ok(at) = at.parse() else { continue };
            let fresh = |s: &&Sample| s.at <= at && at - s.at <= HOLD_MS;
            let bpm = samples.last().filter(fresh).and_then(|s: &Sample| s.bpm);
            if let Some(name) = text.strip_prefix("@game") {
                let name = name.trim();
                if switches.last().is_some_and(|(_, last)| *last != name) {
                    levels.leave();
                }
                switches.push((at, name));
            } else if let Some(attempt) = text.strip_prefix("@try ") {
                levels.attempt(attempt, at, bpm);
            } else if let Some(percent) = text.strip_prefix("@at ") {
                levels.reach(percent, bpm);
            } else if let Some(effort) = text.strip_prefix("@work ") {
                if let (Some(effort), Some(from)) = (parse_effort(effort), began.take()) {
                    efforts.push(effort);
                    spans.push((from, at));
                }
            } else if let Some(text) = text.strip_prefix("@belt ") {
                belt.extend(parse_belt(at, text));
            } else if let Some(text) = text.strip_prefix("@distance ") {
                added = text.parse().ok().filter(|m: &f64| *m > 0.0);
            } else if text == "@start" {
                began = Some(at);
            } else if let Some(fall) = text.strip_prefix("@fall ") {
                if let Some(effort) = efforts.last_mut() {
                    effort.fall = parse_fall(fall);
                }
            } else if let Some((_, mark)) = MARKS.iter().find(|(name, _)| *name == text) {
                marks.push((at, *mark));
                levels.mark(*mark);
            } else if let Some(bpm) = parse_bpm(text) {
                samples.push(Sample { at, bpm });
                levels.beat(bpm);
            }
        }
        let stats = stats(&samples, max_hr).ok_or(io::ErrorKind::InvalidData)?;
        let end = samples.last().map_or(0, |s| s.at + 1);
        let plays: Vec<_> = switches
            .iter()
            .enumerate()
            .map(|(i, (from, name))| {
                let to = switches.get(i + 1).map_or(end, |(at, _)| *at);
                (*from, to.max(*from), name.to_string())
            })
            .filter(|(_, _, name)| !name.is_empty())
            .collect();
        let way = way(&belt);
        let (run, course, splits) = match (added, way.last()) {
            (_, Some(end)) if end.meters >= SHORTEST_RUN_M => {
                let splits = splits(&way, &samples);
                let whole = splits.iter().filter(|s| s.meters >= 1000.0);
                let run = RunStats {
                    meters: end.meters.round(),
                    moving_ms: end.moving_ms,
                    climb: end.climb.round(),
                    pace: run::pace(end.meters, end.moving_ms as f64 / 1000.0),
                    best: whole.map(|s| s.seconds.round() as u32).min(),
                    by_hand: false,
                };
                (Some(run), way.iter().map(|w| w.spot).collect(), splits)
            }
            (Some(meters), _) => {
                let first = samples.iter().find(|s| s.bpm.is_some());
                let seconds = stats.duration_ms as f64 / 1000.0;
                let spot = |at, far| Spot {
                    at,
                    meters: far,
                    speed: Some(meters / seconds.max(1.0)),
                    incline: None,
                };
                let from = first.map_or(0, |s| s.at);
                let course = vec![spot(from, 0.0), spot(from + stats.duration_ms, meters)];
                let run = RunStats {
                    meters,
                    moving_ms: stats.duration_ms,
                    climb: 0.0,
                    pace: run::pace(meters, seconds),
                    best: None,
                    by_hand: true,
                };
                (Some(run), course, Vec::new())
            }
            _ => (None, Vec::new(), Vec::new()),
        };
        let info = SessionInfo {
            id,
            device: header.device,
            sensor: header.sensor,
            live: self.live == Some(id) || self.others.contains(&id),
            stats,
            games: games(&samples, &plays, max_hr),
            run,
        };
        let (levels, playing) = levels.done();
        Ok(Record {
            info,
            max_hr,
            samples,
            marks,
            plays,
            levels,
            playing,
            efforts,
            spans,
            course,
            splits,
        })
    }
}

/// A run shorter than this is somebody trying the treadmill.
const SHORTEST_RUN_M: f64 = 50.0;

/// What was known about the treadmill at a moment.
#[derive(Debug, Clone, Copy)]
struct Belt {
    at: u64,
    meters: f64,
    /// Kilometers per hour.
    speed: f64,
    incline: f64,
}

fn parse_belt(at: u64, text: &str) -> Option<Belt> {
    let mut numbers = text
        .split(' ')
        .map(|n| n.parse().ok().filter(|n: &f64| n.is_finite()));
    Some(Belt {
        at,
        meters: numbers.next()??,
        speed: numbers.next()??,
        incline: numbers.next()??,
    })
}

/// How far the run was at a moment, counted from the start of the session.
struct Way {
    spot: Spot,
    meters: f64,
    moving_ms: u64,
    climb: f64,
}

fn way(belt: &[Belt]) -> Vec<Way> {
    let (mut meters, mut moving_ms, mut climb) = (0.0, 0, 0.0);
    let mut before: Option<&Belt> = None;
    belt.iter()
        .map(|now| {
            if let Some(before) = before {
                // A new run in the same session begins at zero.
                let gained = (now.meters - before.meters).max(0.0);
                meters += gained;
                climb += gained * now.incline.max(0.0) / 100.0;
                if before.speed > 0.0 {
                    moving_ms += now.at.saturating_sub(before.at);
                }
            }
            before = Some(now);
            Way {
                spot: Spot {
                    at: now.at,
                    meters,
                    speed: Some(now.speed / 3.6),
                    incline: Some(now.incline),
                },
                meters,
                moving_ms,
                climb,
            }
        })
        .collect()
}

/// Cuts a run into kilometers.
fn splits(way: &[Way], samples: &[Sample]) -> Vec<Split> {
    let mut splits = Vec::new();
    // Time in the session, time of the run and meters at the start of the kilometer.
    let mut from = way.first().map_or((0, 0.0, 0.0), |w| (w.spot.at, 0.0, 0.0));
    let mut add = |to: (u64, f64, f64)| {
        let inside = |s: &&Sample| (from.0..to.0).contains(&s.at);
        let beats: Vec<_> = samples.iter().filter(inside).copied().collect();
        let (seconds, meters) = ((to.1 - from.1) / 1000.0, to.2 - from.2);
        splits.push(Split {
            meters,
            seconds,
            pace: run::pace(meters, seconds),
            bpm: stats(&beats, 200).map(|s| s.average),
            to: to.0,
        });
        from = to;
    };
    let mut next = 1000.0;
    for pair in way.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        while b.meters >= next {
            let part = (next - a.meters) / (b.meters - a.meters);
            let between = |a: u64, b: u64| a as f64 + part * b.saturating_sub(a) as f64;
            add((
                between(a.spot.at, b.spot.at) as u64,
                between(a.moving_ms, b.moving_ms),
                next,
            ));
            next += 1000.0;
        }
    }
    if let Some(end) = way.last() {
        if end.meters - (next - 1000.0) >= SHORTEST_RUN_M {
            add((end.spot.at, end.moving_ms as f64, end.meters));
        }
    }
    splits
}

/// `Some(None)` is a known absence of a heart rate, `None` is not a value at all.
fn parse_bpm(text: &str) -> Option<Option<u16>> {
    match text {
        "-" => Some(None),
        bpm => bpm.parse().ok().map(Some),
    }
}

fn parse_effort(text: &str) -> Option<Effort> {
    let mut parts = text.split(' ');
    Some(Effort {
        zone: parts.next()?.parse().ok()?,
        seconds: parts.next()?.parse().ok()?,
        in_zone_s: parts.next()?.parse().ok()?,
        average: parse_bpm(parts.next()?)?,
        fall: None,
    })
}

fn parse_fall(text: &str) -> Option<Fall> {
    let (from, to) = text.split_once(' ')?;
    Some(Fall {
        from: from.parse().ok()?,
        to: to.parse().ok()?,
    })
}

/// Puts the attempts at every level together.
#[derive(Default)]
struct Levels {
    found: Vec<Tries>,
    /// The level of the current attempt. `None` in practice.
    now: Option<usize>,
    /// Number and name of the level on the screen, and whether it is practice.
    open: Option<(String, bool)>,
}

struct Tries {
    /// Number and name.
    level: String,
    tries: Vec<Try>,
    /// The percent reached last in this attempt.
    at: Option<u8>,
    best: Option<u8>,
    completed: bool,
    deaths: u32,
    /// Sum and number of heart rates, and deaths.
    parts: [(u32, u32, u32); (100 / PART) as usize],
}

fn part(percent: u8) -> usize {
    usize::from(percent.min(99) / PART)
}

impl Levels {
    fn attempt(&mut self, text: &str, at: u64, bpm: Option<u16>) {
        self.now = None;
        let Some((attempt, level)) = text.split_once(' ') else {
            return;
        };
        self.open = Some((level.into(), attempt == "0"));
        if attempt == "0" {
            return;
        }
        let known = self.found.iter().position(|tries| tries.level == level);
        let index = known.unwrap_or_else(|| {
            self.found.push(Tries {
                level: level.into(),
                tries: Vec::new(),
                at: None,
                best: None,
                completed: false,
                deaths: 0,
                parts: Default::default(),
            });
            self.found.len() - 1
        });
        self.found[index].tries.push(Try {
            at,
            percent: None,
            bpm,
            end: None,
        });
        self.found[index].at = None;
        self.now = Some(index);
    }

    /// The attempt that is not over yet.
    fn running(&mut self) -> Option<&mut Try> {
        let last = self.found[self.now?].tries.last_mut()?;
        last.end.is_none().then_some(last)
    }

    fn beat(&mut self, bpm: Option<u16>) {
        if let Some(running) = self.running() {
            running.bpm = running.bpm.max(bpm);
        }
    }

    fn reach(&mut self, percent: &str, bpm: Option<u16>) {
        let (Some(index), Ok(percent)) = (self.now, percent.parse::<u8>()) else {
            return;
        };
        if let Some(running) = self.running() {
            running.percent = running.percent.max(Some(percent));
        }
        let tries = &mut self.found[index];
        tries.at = Some(percent);
        tries.best = tries.best.max(tries.at);
        if let Some(bpm) = bpm {
            let (sum, count, _) = &mut tries.parts[part(percent)];
            *sum += u32::from(bpm);
            *count += 1;
        }
    }

    fn mark(&mut self, mark: Mark) {
        let Some(index) = self.now else { return };
        let end = match mark {
            Mark::Complete => Some(End::Complete),
            Mark::Death => Some(End::Death),
            _ => None,
        };
        if let (Some(_), Some(running)) = (end, self.running()) {
            running.end = end;
        }
        let tries = &mut self.found[index];
        match mark {
            Mark::Complete => tries.completed = true,
            Mark::Death => {
                tries.deaths += 1;
                if let Some(percent) = tries.at {
                    tries.parts[part(percent)].2 += 1;
                }
            }
            _ => {}
        }
    }

    /// Another game is played from now on.
    fn leave(&mut self) {
        self.now = None;
        self.open = None;
    }

    fn done(mut self) -> (Vec<Level>, Option<Playing>) {
        let name = |level: &str| level.split_once(' ').map_or("", |(_, name)| name).into();
        let percent = self.now.and_then(|index| self.found[index].at);
        self.found
            .sort_by_key(|tries| std::cmp::Reverse(tries.tries.len()));
        let playing = self.open.map(|(level, practice)| Playing {
            name: name(&level),
            level: self.found.iter().position(|tries| tries.level == level),
            practice,
            percent,
        });
        let levels = self
            .found
            .into_iter()
            .map(|tries| Level {
                name: name(&tries.level),
                key: tries.level,
                attempts: tries.tries.len() as u32,
                tries: tries.tries,
                best: tries.best,
                completed: tries.completed,
                deaths: tries.deaths,
                parts: (0u8..)
                    .zip(tries.parts)
                    .filter(|(_, (_, count, _))| *count > 0)
                    .map(|(i, (sum, count, deaths))| Part {
                        from: i * PART,
                        bpm: ((sum + count / 2) / count) as u16,
                        deaths,
                    })
                    .collect(),
            })
            .collect();
        (levels, playing)
    }
}

/// A game that was only looked at is left out.
fn games(samples: &[Sample], plays: &[(u64, u64, String)], max_hr: u16) -> Vec<GameStats> {
    let mut names: Vec<&String> = Vec::new();
    for (_, _, name) in plays {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let stats_of = |game: &String| {
        let mine: Vec<_> = plays.iter().filter(|(_, _, name)| name == game).collect();
        let inside = |s: &&Sample| {
            mine.iter()
                .any(|(from, to, _)| (*from..*to).contains(&s.at))
        };
        let samples: Vec<_> = samples.iter().filter(inside).copied().collect();
        stats(&samples, max_hr)
    };
    names
        .into_iter()
        .filter_map(|name| {
            Some(GameStats {
                name: name.clone(),
                stats: stats_of(name)?,
            })
        })
        .filter(|game| game.stats.measured_ms >= SHORTEST_MS)
        .collect()
}

/// How long each heart rate lasted, and whether a break follows it.
fn held(samples: &[Sample]) -> impl Iterator<Item = (Sample, u16, u64, bool)> + '_ {
    samples.iter().enumerate().filter_map(|(i, &sample)| {
        let next = samples.get(i + 1);
        let time = next.map(|n| n.at.saturating_sub(sample.at));
        let gap = !matches!(time, Some(time) if time <= HOLD_MS);
        let time = if gap { LAST_MS } else { time? };
        let ends = gap || next.is_none_or(|n| n.bpm.is_none());
        Some((sample, sample.bpm?, time, ends))
    })
}

fn stats(samples: &[Sample], max_hr: u16) -> Option<Stats> {
    let mut stats = Stats {
        duration_ms: 0,
        measured_ms: 0,
        min: u16::MAX,
        average: 0,
        max: 0,
        zones_ms: [0; 5],
    };
    let mut sum = 0;
    let mut first = None;
    for (sample, bpm, time, _) in held(samples) {
        stats.duration_ms = sample.at - *first.get_or_insert(sample.at);
        stats.measured_ms += time;
        stats.min = stats.min.min(bpm);
        stats.max = stats.max.max(bpm);
        stats.zones_ms[usize::from(zones::zone(bpm, max_hr)) - 1] += time;
        sum += u64::from(bpm) * time;
    }
    first?;
    let measured = stats.measured_ms.max(1);
    stats.average = ((sum + measured / 2) / measured) as u16;
    Some(stats)
}

/// Averages values that fall into the same step, but never across a break.
fn segments(samples: &[Sample], step: u64) -> Vec<Vec<(u64, f32)>> {
    let mut segments = vec![Vec::new()];
    let mut bucket: Vec<(u64, u16)> = Vec::new();
    let flush = |bucket: &mut Vec<(u64, u16)>, segments: &mut Vec<Vec<(u64, f32)>>| {
        if let Some(&(at, _)) = bucket.first() {
            let sum: u32 = bucket.iter().map(|&(_, bpm)| u32::from(bpm)).sum();
            let average = (sum as f32 / bucket.len() as f32 * 10.0).round() / 10.0;
            segments
                .last_mut()
                .expect("there is always one")
                .push((at, average));
            bucket.clear();
        }
    };
    for (sample, bpm, _, ends) in held(samples) {
        if bucket.first().is_some_and(|(at, _)| sample.at - at >= step) {
            flush(&mut bucket, &mut segments);
        }
        bucket.push((sample.at, bpm));
        if ends {
            flush(&mut bucket, &mut segments);
            segments.push(Vec::new());
        }
    }
    segments.retain(|segment| !segment.is_empty());
    segments
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 1_798_654_321_000;

    fn state(at: u64, bpm: impl Into<Option<u16>>) -> HrState {
        HrState {
            source: Some(SourceKind::Bluetooth),
            device: Some("Strap".into()),
            bpm: bpm.into(),
            updated_at: START + at,
            ..HrState::default()
        }
    }

    fn recorder() -> (tempfile::TempDir, Recorder) {
        let dir = tempfile::tempdir().unwrap();
        let recorder = Recorder::new(dir.path().join("sessions"), true);
        (dir, recorder)
    }

    /// One value per second.
    fn play(recorder: &mut Recorder, from: u64, to: u64, bpm: u16) {
        for second in from..to {
            recorder.feed(&state(second * 1000, bpm)).unwrap();
        }
    }

    fn only(recorder: &Recorder) -> SessionDetails {
        let history = recorder.history();
        let list = history.list(200);
        assert_eq!(list.len(), 1);
        history.details(list[0].id, 200, 1000).unwrap()
    }

    #[test]
    fn two_people_have_a_session_each() {
        let (_dir, mut mine) = recorder();
        let mut friend = Recorder::new(mine.dir.clone(), true);
        friend.set_owner(Owner {
            sensor: Some("AA:2".into()),
            max_hr: Some(160),
        });
        for second in 0..60 {
            // Both start in the same millisecond, and both sensors are of the same model.
            mine.feed(&state(second * 1000, 100)).unwrap();
            friend.feed(&state(second * 1000, 150)).unwrap();
        }
        let list = mine.history().with(&friend).list(200);
        let found: Vec<_> = list
            .iter()
            .map(|s| {
                (
                    s.stats.average,
                    s.sensor.as_deref(),
                    s.stats.zones_ms[4] > 0,
                )
            })
            .collect();
        // 150 is the last zone only for the friend.
        assert_eq!(found, [(150, Some("AA:2"), true), (100, None, false)]);
        mine.finish();
        friend.finish();
        assert_eq!(mine.history().list(200).len(), 2);
    }

    #[test]
    fn a_workout_is_kept_in_the_session() {
        let (_dir, mut recorder) = recorder();
        let effort = |average, fall| Effort {
            zone: 4,
            seconds: 120,
            in_zone_s: 95,
            average,
            fall,
        };
        let fall = Fall { from: 171, to: 143 };
        play(&mut recorder, 0, 60, 100);
        for event in [
            Event::Started,
            Event::Worked(effort(Some(168), None)),
            Event::Fell(fall),
            Event::Started,
            Event::Worked(effort(None, None)),
        ] {
            recorder.workout(&event, START + 60_000).unwrap();
        }
        play(&mut recorder, 61, 90, 100);
        recorder.finish();
        let session = only(&recorder);
        let expected = [effort(Some(168), Some(fall)), effort(None, None)];
        assert_eq!(session.efforts, expected);
        assert_eq!(session.info.stats.max, 100);
        // Before, both efforts with the rest between them, and after.
        let file = recorder
            .history()
            .fit(session.info.id, 200, Sport::Game)
            .unwrap();
        assert!(fitparser::from_bytes(&file).is_ok());
    }

    /// Runs at 12 km/h with one message a second.
    fn run(recorder: &mut Recorder, seconds: std::ops::Range<u64>, bpm: u16) {
        for second in seconds {
            recorder.feed(&state(second * 1000, bpm)).unwrap();
            let board = Board {
                moving: true,
                meters: second as f64 / 0.3,
                seconds: 0,
                speed: Some(12.0),
                incline: Some(1.0),
                climb: 0.0,
                pace: None,
                average: None,
                kilometer: run::Kilometer {
                    number: 0,
                    seconds: 0,
                    change: None,
                },
                sound: false,
            };
            for late in [0, 300] {
                recorder.run(&board, START + second * 1000 + late).unwrap();
            }
        }
    }

    #[test]
    fn a_run_is_cut_into_kilometers() {
        let (dir, mut recorder) = recorder();
        // Already running when the sensor was put on.
        run(&mut recorder, 10..310, 150);
        run(&mut recorder, 310..761, 170);
        let session = only(&recorder);
        let stats = session.info.run.unwrap();
        assert_eq!((stats.meters, stats.moving_ms), (2500.0, 750_000));
        assert_eq!((stats.pace, stats.best), (Some(300), Some(300)));
        assert_eq!((stats.climb, stats.by_hand), (25.0, false));
        let splits: Vec<_> = session
            .splits
            .iter()
            .map(|s| (s.meters.round(), s.bpm))
            .collect();
        assert_eq!(
            splits,
            [(1000.0, Some(150)), (1000.0, Some(170)), (500.0, Some(170))]
        );
        let file = dir.path().join(format!("sessions/{}.txt", session.info.id));
        let text = fs::read_to_string(file).unwrap();
        assert_eq!(text.matches("@belt").count(), 751);
        let csv = recorder
            .history()
            .csv_in(&chrono::Utc, session.info.id, 200, true);
        let csv = csv.unwrap();
        let last = csv.lines().last().unwrap();
        assert!(last.ends_with(";750;170;4;2500;12,0"), "{last}");

        let fit = recorder
            .history()
            .fit(session.info.id, 200, Sport::Treadmill);
        let messages = fitparser::from_bytes(&fit.unwrap()).unwrap();
        let laps = messages
            .iter()
            .filter(|m| m.kind() == fitparser::profile::MesgNum::Lap);
        assert_eq!(laps.count(), 3);
    }

    #[test]
    fn a_distance_can_be_added_later() {
        let (_dir, mut recorder) = recorder();
        play(&mut recorder, 0, 601, 150);
        assert_eq!(only(&recorder).info.run, None);
        let id = only(&recorder).info.id;
        recorder.add_distance(id, 1000.0).unwrap();
        play(&mut recorder, 601, 602, 150);
        recorder.finish();
        recorder.add_distance(id, 2000.0).unwrap();
        let session = only(&recorder);
        let run = session.info.run.unwrap();
        assert_eq!(
            (run.meters, run.pace, run.by_hand),
            (2000.0, Some(301), true)
        );
        assert_eq!(session.info.stats.duration_ms, 601_000);
        recorder.add_distance(id, 0.0).unwrap();
        assert_eq!(only(&recorder).info.run, None);
        assert!(recorder.add_distance(1, 5.0).is_err());
    }

    #[test]
    fn minimum_average_maximum_and_zones() {
        let (_dir, mut recorder) = recorder();
        play(&mut recorder, 0, 60, 100);
        play(&mut recorder, 60, 90, 190);
        recorder.finish();
        let session = only(&recorder);
        let stats = &session.info.stats;
        assert_eq!((stats.min, stats.average, stats.max), (100, 130, 190));
        assert_eq!(stats.zones_ms, [60_000, 0, 0, 0, 30_000]);
        assert_eq!(session.info.device.as_deref(), Some("Strap"));
        assert_eq!(session.borders, [0, 120, 140, 160, 180]);
        assert_eq!(session.segments.len(), 1);
    }

    #[test]
    fn breaks_split_the_chart_and_do_not_count() {
        let (_dir, mut recorder) = recorder();
        play(&mut recorder, 0, 60, 100);
        recorder.feed(&state(60_000, None)).unwrap();
        recorder.feed(&state(61_000, None)).unwrap();
        // Five silent minutes must not make 100 heavier than 160.
        play(&mut recorder, 360, 420, 160);
        // The computer slept: there was no "no heart rate" line at all.
        play(&mut recorder, 500, 560, 130);
        recorder.finish();
        let session = only(&recorder);
        assert_eq!(session.info.stats.average, 130);
        assert_eq!(session.info.stats.measured_ms, 180_000);
        assert_eq!(session.info.stats.duration_ms, 559_000);
        let edges: Vec<_> = session
            .segments
            .iter()
            .map(|s| (s[0].0, s[s.len() - 1].0))
            .collect();
        assert_eq!(edges, [(0, 59_000), (360_000, 419_000), (500_000, 559_000)]);
    }

    #[test]
    fn uneven_packets_are_weighted_by_time() {
        let samples =
            [(0, 100), (4000, 200), (5000, 200)].map(|(at, bpm)| Sample { at, bpm: Some(bpm) });
        assert_eq!(stats(&samples, 200).unwrap().average, 133);
    }

    #[test]
    fn a_crash_keeps_everything_but_a_torn_line() {
        let (dir, mut recorder) = recorder();
        play(&mut recorder, 0, 60, 100);
        let file = path(&recorder.dir, START);
        std::mem::forget(recorder);
        let mut text = fs::read_to_string(&file).unwrap();
        text += "60000 1";
        fs::write(&file, text).unwrap();

        let recorder = Recorder::new(dir.path().join("sessions"), true);
        let session = only(&recorder);
        assert!(!session.info.live);
        assert_eq!(session.info.stats.min, 100);
        assert_eq!(session.info.stats.duration_ms, 59_000);
    }

    #[test]
    fn a_long_silence_or_another_sensor_starts_a_new_session() {
        let (_dir, mut recorder) = recorder();
        play(&mut recorder, 0, 60, 100);
        recorder.feed(&state(60_000, None)).unwrap();
        play(&mut recorder, 800, 860, 110);
        assert_eq!(recorder.history().list(200).len(), 2);
        for second in 860..920 {
            recorder
                .feed(&HrState {
                    device: Some("Other".into()),
                    ..state(second * 1000, 120)
                })
                .unwrap();
        }
        let list = recorder.history().list(200);
        let averages: Vec<_> = list.iter().map(|s| s.stats.average).collect();
        assert_eq!(averages, [120, 110, 100]);
    }

    #[test]
    fn the_simulator_short_tries_and_switched_off_recording_leave_nothing() {
        let (_dir, mut recorder) = recorder();
        for second in 0..60 {
            let simulated = HrState {
                source: Some(SourceKind::Simulator),
                ..state(second * 1000, 90)
            };
            recorder.feed(&simulated).unwrap();
        }
        play(&mut recorder, 100, 110, 90);
        recorder.feed(&HrState::default()).unwrap();
        recorder.set_enabled(false);
        play(&mut recorder, 200, 300, 90);
        assert!(ids(&recorder.dir).is_empty());
    }

    #[test]
    fn the_clock_may_go_back() {
        let (_dir, mut recorder) = recorder();
        play(&mut recorder, 100, 160, 100);
        play(&mut recorder, 50, 60, 100);
        play(&mut recorder, 160, 200, 100);
        recorder.finish();
        assert_eq!(only(&recorder).info.stats.average, 100);
    }

    #[test]
    fn deleting_everything_lets_the_current_session_go_on() {
        let (_dir, mut recorder) = recorder();
        play(&mut recorder, 0, 60, 100);
        recorder.delete_all().unwrap();
        assert!(ids(&recorder.dir).is_empty());
        play(&mut recorder, 60, 120, 150);
        assert_eq!(only(&recorder).info.stats.min, 150);
        recorder.delete(START + 60_000).unwrap();
        assert!(ids(&recorder.dir).is_empty());
    }

    #[test]
    fn games_divide_a_session() {
        let (_dir, mut recorder) = recorder();
        // The game was open before the sensor.
        recorder.set_game(Some("Dota 2".into()), START).unwrap();
        play(&mut recorder, 0, 60, 100);
        recorder.set_game(None, START + 60_000).unwrap();
        play(&mut recorder, 60, 120, 80);
        recorder
            .set_game(Some("Counter-Strike 2".into()), START + 120_000)
            .unwrap();
        play(&mut recorder, 120, 180, 150);
        recorder
            .set_game(Some("Dota 2".into()), START + 180_000)
            .unwrap();
        play(&mut recorder, 180, 240, 120);
        recorder
            .set_game(Some("Looked at".into()), START + 240_000)
            .unwrap();
        play(&mut recorder, 240, 250, 120);
        recorder.finish();
        let session = only(&recorder);
        let games: Vec<_> = session
            .info
            .games
            .iter()
            .map(|g| (g.name.as_str(), g.stats.average, g.stats.max))
            .collect();
        assert_eq!(
            games,
            [("Dota 2", 110, 120), ("Counter-Strike 2", 150, 150)]
        );
        assert_eq!(session.plays.len(), 4);
        assert_eq!(session.plays[0], (0, 60_000, "Dota 2".into()));
    }

    #[test]
    fn marks_and_beats_do_not_disturb_the_heart_rate() {
        let (_dir, mut recorder) = recorder();
        recorder.mark(Mark::Kill, START).unwrap();
        for second in 0..60 {
            let beats = HrState {
                rr_ms: vec![600, 610],
                ..state(second * 1000, 100)
            };
            recorder.feed(&beats).unwrap();
        }
        recorder.mark(Mark::Kill, START + 59_500).unwrap();
        recorder.mark(Mark::Tilt, START + 59_700).unwrap();
        recorder.finish();
        let session = only(&recorder);
        assert_eq!(session.marks, [(59_500, Mark::Kill), (59_700, Mark::Tilt)]);
        assert_eq!(session.info.stats.average, 100);
        assert_eq!(session.info.stats.measured_ms, 60_000);
        let text = fs::read_to_string(path(&recorder.dir, START)).unwrap();
        assert!(text.contains("\n1000 @rr 600,610\n"));
    }

    #[test]
    fn the_way_through_a_level() {
        let (_dir, mut recorder) = recorder();
        let step = |recorder: &mut Recorder, second: u64, kind, level: &str, attempt, percent| {
            let step = Step {
                kind,
                level: level.into(),
                attempt,
                percent,
            };
            recorder.step(&step, START + second * 1000 + 500).unwrap();
        };
        use StepKind::*;
        let (hard, easy) = ("7 Hard One", "0 ");
        // Without a session there is nothing to write to.
        step(&mut recorder, 0, Start, hard, 1, Some(0));
        play(&mut recorder, 0, 10, 100);
        // The session started in the middle of an attempt.
        step(&mut recorder, 9, Move, hard, 1, Some(12));
        play(&mut recorder, 10, 20, 140);
        step(&mut recorder, 19, Death, hard, 1, Some(14));
        step(&mut recorder, 19, Start, hard, 2, Some(0));
        play(&mut recorder, 20, 30, 150);
        step(&mut recorder, 29, Move, hard, 2, Some(97));
        step(&mut recorder, 29, Complete, hard, 2, Some(100));
        // Practice is on the chart, but not in the numbers of the level.
        step(&mut recorder, 29, Start, hard, 0, Some(0));
        step(&mut recorder, 29, Death, hard, 0, Some(60));
        // A platformer level without a name.
        step(&mut recorder, 29, Start, easy, 1, None);
        step(&mut recorder, 29, Death, easy, 1, None);
        play(&mut recorder, 30, 60, 90);
        recorder.finish();
        let session = only(&recorder);
        let kinds: Vec<_> = session.marks.iter().map(|(_, mark)| *mark).collect();
        assert_eq!(
            kinds,
            [Mark::Death, Mark::Complete, Mark::Death, Mark::Death]
        );
        let part = |from, bpm, deaths| Part { from, bpm, deaths };
        let attempt = |at, percent, bpm, end| Try {
            at,
            percent,
            bpm: Some(bpm),
            end: Some(end),
        };
        assert_eq!(
            session.levels,
            [
                Level {
                    key: hard.into(),
                    name: "Hard One".into(),
                    attempts: 2,
                    best: Some(100),
                    completed: true,
                    deaths: 1,
                    parts: vec![part(0, 140, 0), part(10, 120, 1), part(95, 150, 0)],
                    tries: vec![
                        attempt(9_500, Some(14), 140, End::Death),
                        attempt(19_500, Some(100), 150, End::Complete),
                    ],
                },
                Level {
                    key: easy.into(),
                    name: String::new(),
                    attempts: 1,
                    best: None,
                    completed: false,
                    deaths: 1,
                    parts: vec![],
                    tries: vec![attempt(29_500, None, 150, End::Death)],
                },
            ]
        );
        assert_eq!(session.info.stats.measured_ms, 60_000);
    }

    #[test]
    fn the_level_that_is_played_now() {
        let (_dir, mut recorder) = recorder();
        let step = |recorder: &mut Recorder, second: u64, level: &str, attempt, percent| {
            let step = Step {
                kind: StepKind::Move,
                level: level.into(),
                attempt,
                percent: Some(percent),
            };
            recorder.step(&step, START + second * 1000).unwrap();
        };
        // The sessions of the tests are in the past, so the real clock would call them over.
        let live = |recorder: &Recorder| {
            let live = recorder.live(START + 15_000);
            let history = History {
                live,
                ..recorder.history()
            };
            history.live(200, 100)
        };
        let playing = |recorder: &Recorder| live(recorder).expect("a session").playing;
        let now = |name: &str, level, practice, percent| {
            Some(Playing {
                name: name.into(),
                level,
                practice,
                percent,
            })
        };
        assert!(live(&recorder).is_none());
        recorder.set_game(Some("Game".into()), START).unwrap();
        play(&mut recorder, 0, 5, 100);
        assert_eq!(playing(&recorder), None);
        step(&mut recorder, 5, "1 First", 1, 40);
        assert_eq!(playing(&recorder), now("First", Some(0), false, Some(40)));
        // The list is sorted by attempts, and the level now is found in it all the same.
        step(&mut recorder, 6, "2 Second", 1, 10);
        step(&mut recorder, 7, "2 Second", 2, 20);
        step(&mut recorder, 8, "1 First", 2, 30);
        step(&mut recorder, 9, "2 Second", 3, 50);
        assert_eq!(playing(&recorder), now("Second", Some(0), false, Some(50)));
        step(&mut recorder, 10, "1 First", 0, 70);
        assert_eq!(playing(&recorder), now("First", Some(1), true, None));
        step(&mut recorder, 11, "3 Third", 0, 70);
        assert_eq!(playing(&recorder), now("Third", None, true, None));
        // Closing the game closes the level, and the same attempt opens it again.
        recorder.set_game(None, START + 12_000).unwrap();
        assert_eq!(playing(&recorder), None);
        recorder
            .set_game(Some("Game".into()), START + 13_000)
            .unwrap();
        step(&mut recorder, 14, "3 Third", 0, 70);
        assert_eq!(playing(&recorder), now("Third", None, true, None));
        recorder.finish();
        assert!(live(&recorder).is_none());
    }

    #[test]
    fn a_disk_error_is_reported_once() {
        let dir = tempfile::tempdir().unwrap();
        let blocked = dir.path().join("sessions");
        fs::write(&blocked, "not a folder").unwrap();
        let mut recorder = Recorder::new(blocked, true);
        assert!(recorder.feed(&state(0, 100)).is_err());
        assert!(recorder.feed(&state(1000, 100)).is_ok());
    }

    #[test]
    fn csv_opens_in_excel_in_both_languages() {
        let (_dir, mut recorder) = recorder();
        play(&mut recorder, 0, 1, 100);
        recorder.feed(&state(1000, None)).unwrap();
        let history = recorder.history();
        let zone = chrono::FixedOffset::east_opt(6 * 3600).unwrap();
        let csv = history.csv_in(&zone, START, 200, true).unwrap();
        assert_eq!(
            csv,
            "\u{feff}Время;Секунды от начала;Пульс, уд/мин;Зона\r\n\
             2026-12-31 00:12:01;0;100;1\r\n\
             2026-12-31 00:12:02;1;;\r\n"
        );
        let csv = history.csv_in(&zone, START, 200, false).unwrap();
        assert!(csv.contains("\"Heart rate, bpm\"") && csv.contains("00:12:01,0,100,1\r\n"));
    }

    #[test]
    fn a_long_session_is_drawn_with_few_points() {
        let (_dir, mut recorder) = recorder();
        play(&mut recorder, 0, 3600, 100);
        let details = recorder.history().details(START, 200, 400).unwrap();
        let points: usize = details.segments.iter().map(Vec::len).sum();
        assert!((200..=401).contains(&points), "{points}");
    }
}
