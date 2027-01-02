//! Writes a session as a FIT activity file, the format of Garmin that Strava and others read too.
//!
//! The messages and their fields follow <https://developer.garmin.com/fit/file-types/activity/>.
//! Numbers below are those of the public FIT profile.

use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sport {
    Game,
    Cardio,
    Treadmill,
    IndoorBike,
    Strength,
    Other,
}

impl Sport {
    /// `sport` and `sub_sport` of the profile.
    fn codes(self) -> (u8, u8) {
        match self {
            Self::Game => (63, 77),
            Self::Cardio => (10, 26),
            Self::Treadmill => (1, 1),
            Self::IndoorBike => (2, 6),
            Self::Strength => (10, 20),
            Self::Other => (0, 0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LapKind {
    Active,
    Rest,
    WarmUp,
    CoolDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub min: u16,
    pub average: u16,
    pub max: u16,
}

/// Times are milliseconds from the start of the session.
#[derive(Debug, Clone, PartialEq)]
pub struct Lap {
    pub from: u64,
    pub to: u64,
    pub kind: LapKind,
    pub summary: Option<Summary>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Activity {
    /// Unix milliseconds.
    pub start: u64,
    /// Seconds to add to get the local time.
    pub offset_s: i32,
    pub sport: Sport,
    pub summary: Option<Summary>,
    pub laps: Vec<Lap>,
    pub beats: Vec<(u64, u16)>,
}

/// 1989-12-31 in Unix seconds.
const EPOCH: u64 = 631_065_600;
/// A longer break without a heart rate is a pause of the activity, a shorter one just has no
/// values.
const PAUSE_S: u32 = 60;
/// The field has no value.
const NO_BPM: u8 = 0xFF;
/// For programs without a number of their own.
const MANUFACTURER: u16 = 255;

enum Value<'a> {
    Enum(u8),
    U8(u8),
    U16(u16),
    U32(u32),
    /// Zero means no value.
    U32z(u32),
    Text(&'a str),
}

impl Value<'_> {
    fn bytes(&self) -> Vec<u8> {
        match self {
            Self::Enum(v) | Self::U8(v) => vec![*v],
            Self::U16(v) => v.to_le_bytes().into(),
            Self::U32(v) | Self::U32z(v) => v.to_le_bytes().into(),
            Self::Text(v) => [v.as_bytes(), &[0]].concat(),
        }
    }

    fn base_type(&self) -> u8 {
        match self {
            Self::Enum(_) => 0x00,
            Self::U8(_) => 0x02,
            Self::U16(_) => 0x84,
            Self::U32(_) => 0x86,
            Self::U32z(_) => 0x8C,
            Self::Text(_) => 0x07,
        }
    }
}

#[derive(Default)]
struct Writer {
    data: Vec<u8>,
    /// Definitions in the file. The place in the list is the number that messages refer to.
    known: Vec<Vec<u8>>,
}

impl Writer {
    fn message(&mut self, number: u16, fields: &[(u8, Value)]) {
        let values: Vec<_> = fields.iter().map(|(_, value)| value.bytes()).collect();
        let mut definition = vec![0, 0];
        definition.extend(number.to_le_bytes());
        definition.push(fields.len() as u8);
        for ((field, value), bytes) in fields.iter().zip(&values) {
            definition.extend([*field, bytes.len() as u8, value.base_type()]);
        }
        let place = self.known.iter().position(|known| *known == definition);
        let place = place.unwrap_or_else(|| {
            let place = self.known.len();
            assert!(place < 16, "the format has room for 16 definitions");
            self.data.push(0x40 | place as u8);
            self.data.extend(&definition);
            self.known.push(definition);
            place
        });
        self.data.push(place as u8);
        self.data.extend(values.concat());
    }

    fn timer(&mut self, at: u32, starts: bool) {
        self.message(
            21,
            &[
                (253, Value::U32(at)),
                (0, Value::Enum(0)),
                (1, Value::Enum(if starts { 0 } else { 4 })),
                (4, Value::U8(0)),
            ],
        );
    }

    fn done(self) -> Vec<u8> {
        let mut file = vec![14, 0x10];
        file.extend(2132u16.to_le_bytes());
        file.extend((self.data.len() as u32).to_le_bytes());
        file.extend(b".FIT");
        file.extend(crc(&file).to_le_bytes());
        file.extend(self.data);
        file.extend(crc(&file).to_le_bytes());
        file
    }
}

fn crc(data: &[u8]) -> u16 {
    data.iter().fold(0, |mut crc: u16, byte| {
        crc ^= u16::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ if crc & 1 == 1 { 0xA001 } else { 0 };
        }
        crc
    })
}

/// Lowest, average and highest heart rate for the given numbers of fields.
fn rates(summary: Option<Summary>, fields: [u8; 3]) -> [(u8, Value<'static>); 3] {
    let [min, average, max] = summary.map_or([NO_BPM; 3], |s| [s.min, s.average, s.max].map(rate));
    let [a, b, c] = fields;
    [
        (a, Value::U8(min)),
        (b, Value::U8(average)),
        (c, Value::U8(max)),
    ]
}

fn rate(bpm: u16) -> u8 {
    bpm.min(254) as u8
}

/// The heart rates must not be empty.
pub fn encode(activity: &Activity) -> Vec<u8> {
    // The format counts whole seconds.
    let time = |ms: u64| ((activity.start + ms) / 1000).saturating_sub(EPOCH) as u32;
    let mut beats: Vec<(u32, u8)> = Vec::new();
    for &(at, bpm) in &activity.beats {
        let (at, bpm) = (time(at), rate(bpm));
        match beats.last_mut() {
            Some(last) if last.0 >= at => last.1 = bpm,
            _ => beats.push((at, bpm)),
        }
    }
    let first = beats.first().map_or(0, |beat| beat.0);
    let last = beats.last().map_or(0, |beat| beat.0);
    let pauses: Vec<(u32, u32)> = beats
        .windows(2)
        .map(|pair| (pair[0].0, pair[1].0))
        .filter(|(from, to)| to - from > PAUSE_S)
        .collect();
    // How long the activity went on between two moments, pauses left out.
    let going = |from: u32, to: u32| {
        let paused = pauses.iter().map(|(a, b)| {
            let (a, b) = ((*a).clamp(from, to), (*b).clamp(from, to));
            b - a
        });
        to - from - paused.sum::<u32>()
    };
    let (sport, sub_sport) = activity.sport.codes();

    let mut file = Writer::default();
    file.message(
        0,
        &[
            (0, Value::Enum(4)),
            (1, Value::U16(MANUFACTURER)),
            (2, Value::U16(0)),
            (3, Value::U32z(first)),
            (4, Value::U32(first)),
        ],
    );
    file.message(
        23,
        &[
            (253, Value::U32(first)),
            (0, Value::U8(0)),
            (2, Value::U16(MANUFACTURER)),
            (4, Value::U16(0)),
            (27, Value::Text("HeartDeck")),
        ],
    );
    file.timer(first, true);
    for (at, bpm) in &beats {
        if let Some((from, to)) = pauses.iter().find(|(_, to)| to == at) {
            file.timer(*from, false);
            file.timer(*to, true);
        }
        file.message(20, &[(253, Value::U32(*at)), (3, Value::U8(*bpm))]);
    }
    file.timer(last, false);

    let laps: Vec<_> = activity
        .laps
        .iter()
        .map(|lap| {
            let inside = |ms| time(ms).clamp(first, last);
            (inside(lap.from), inside(lap.to), lap)
        })
        .filter(|(from, to, _)| to > from)
        .collect();
    for (i, (from, to, lap)) in laps.iter().enumerate() {
        let intensity = match lap.kind {
            LapKind::Active => 0,
            LapKind::Rest => 1,
            LapKind::WarmUp => 2,
            LapKind::CoolDown => 3,
        };
        let ends = i + 1 == laps.len();
        let [min, average, max] = rates(lap.summary, [63, 15, 16]);
        file.message(
            19,
            &[
                (254, Value::U16(i as u16)),
                (253, Value::U32(*to)),
                (0, Value::Enum(9)),
                (1, Value::Enum(1)),
                (2, Value::U32(*from)),
                (7, Value::U32((to - from) * 1000)),
                (8, Value::U32(going(*from, *to) * 1000)),
                min,
                average,
                max,
                (23, Value::Enum(intensity)),
                (24, Value::Enum(if ends { 7 } else { 1 })),
                (25, Value::Enum(sport)),
                (39, Value::Enum(sub_sport)),
            ],
        );
    }
    let [min, average, max] = rates(activity.summary, [64, 16, 17]);
    let going = going(first, last) * 1000;
    file.message(
        18,
        &[
            (254, Value::U16(0)),
            (253, Value::U32(last)),
            (0, Value::Enum(8)),
            (1, Value::Enum(1)),
            (2, Value::U32(first)),
            (5, Value::Enum(sport)),
            (6, Value::Enum(sub_sport)),
            (7, Value::U32((last - first) * 1000)),
            (8, Value::U32(going)),
            min,
            average,
            max,
            (25, Value::U16(0)),
            (26, Value::U16(laps.len() as u16)),
            (28, Value::Enum(0)),
        ],
    );
    file.message(
        34,
        &[
            (253, Value::U32(last)),
            (0, Value::U32(going)),
            (1, Value::U16(1)),
            (2, Value::Enum(0)),
            (3, Value::Enum(26)),
            (4, Value::Enum(1)),
            (5, Value::U32(last.saturating_add_signed(activity.offset_s))),
        ],
    );
    file.done()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use fitparser::{profile::MesgNum, Value as Read};

    use super::*;

    const START: u64 = 1_798_654_321_400;

    /// Every message with its fields, read by a library that is not ours.
    fn read(activity: &Activity) -> Vec<(MesgNum, BTreeMap<String, Read>)> {
        let file = encode(activity);
        let messages = fitparser::from_bytes(&file).expect("a correct file");
        let fields = |m: &fitparser::FitDataRecord| {
            let fields = m.fields().iter();
            fields
                .map(|f| (f.name().into(), f.value().clone()))
                .collect()
        };
        messages.iter().map(|m| (m.kind(), fields(m))).collect()
    }

    fn activity(beats: Vec<(u64, u16)>, laps: Vec<Lap>) -> Activity {
        Activity {
            start: START,
            offset_s: 6 * 3600,
            sport: Sport::Cardio,
            summary: Some(Summary {
                min: 90,
                average: 120,
                max: 300,
            }),
            laps,
            beats,
        }
    }

    fn lap(from: u64, to: u64, kind: LapKind) -> Lap {
        let summary = None;
        Lap {
            from,
            to,
            kind,
            summary,
        }
    }

    fn unix(value: &Read) -> i64 {
        match value {
            Read::Timestamp(time) => time.timestamp(),
            other => panic!("{other:?} is not a time"),
        }
    }

    #[test]
    fn time_and_heart_rate_are_those_of_the_recording() {
        let beats: Vec<_> = (0..100).map(|s| (s * 1003, 90 + s as u16)).collect();
        let messages = read(&activity(
            beats.clone(),
            vec![lap(0, 99_297, LapKind::Active)],
        ));
        let records: Vec<_> = messages
            .iter()
            .filter(|(kind, _)| *kind == MesgNum::Record)
            .map(|(_, f)| (unix(&f["timestamp"]), f["heart_rate"].clone()))
            .collect();
        let expected: Vec<_> = beats
            .iter()
            .map(|(at, bpm)| (((START + at) / 1000) as i64, Read::UInt8(*bpm as u8)))
            .collect();
        assert_eq!(records, expected);
        let session = &messages
            .iter()
            .find(|(k, _)| *k == MesgNum::Session)
            .unwrap()
            .1;
        assert_eq!(unix(&session["start_time"]), (START / 1000) as i64);
        assert_eq!(session["total_elapsed_time"], Read::Float64(99.0));
        assert_eq!(session["total_timer_time"], Read::Float64(99.0));
        assert_eq!(session["sport"], Read::String("training".into()));
        // One byte has no room for more.
        assert_eq!(session["max_heart_rate"], Read::UInt8(254));
        let kinds: Vec<_> = messages.iter().map(|(kind, _)| *kind).collect();
        assert_eq!(
            kinds[..3],
            [MesgNum::FileId, MesgNum::DeviceInfo, MesgNum::Event]
        );
        let end = [
            MesgNum::Event,
            MesgNum::Lap,
            MesgNum::Session,
            MesgNum::Activity,
        ];
        assert_eq!(kinds[kinds.len() - 4..], end);
    }

    #[test]
    fn a_long_break_is_a_pause_and_laps_fill_the_session() {
        let before = (0..100).map(|s| (s * 1000, 100));
        let after = (400..500).map(|s| (s * 1000, 100));
        // A short break without a pause.
        let beats = before
            .chain(after)
            .filter(|(at, _)| !(20_000..50_000).contains(at));
        let laps = vec![
            lap(0, 60_000, LapKind::WarmUp),
            lap(60_000, 450_000, LapKind::Active),
            lap(450_000, 450_100, LapKind::Rest),
            lap(450_100, 499_000, LapKind::CoolDown),
        ];
        let messages = read(&activity(beats.collect(), laps));
        let times = |kind: MesgNum| -> Vec<(f64, f64)> {
            let all = messages.iter().filter(|(k, _)| *k == kind);
            let number = |v: &Read| match v {
                Read::Float64(number) => *number,
                other => panic!("{other:?} is not a length"),
            };
            all.map(|(_, f)| {
                (
                    number(&f["total_elapsed_time"]),
                    number(&f["total_timer_time"]),
                )
            })
            .collect()
        };
        assert_eq!(times(MesgNum::Session), [(499.0, 198.0)]);
        // The empty lap is left out.
        assert_eq!(
            times(MesgNum::Lap),
            [(60.0, 60.0), (390.0, 89.0), (49.0, 49.0)]
        );
        let events = messages
            .iter()
            .filter(|(k, _)| *k == MesgNum::Event)
            .count();
        assert_eq!(events, 4);
    }
}
