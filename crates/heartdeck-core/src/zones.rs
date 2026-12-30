//! Effort zones as shares of the maximum heart rate.

use serde::{Deserialize, Serialize};

/// Where the maximum comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum MaxHr {
    Age { age: u8 },
    Own { bpm: u16 },
}

impl Default for MaxHr {
    fn default() -> Self {
        Self::Age { age: 30 }
    }
}

impl MaxHr {
    /// By age: 208 - 0.7 * age (Tanaka, 2001). Nonsense from a hand-edited file is clamped.
    pub fn bpm(self) -> u16 {
        match self {
            Self::Age { age } => ((2080 - 7 * u16::from(age.clamp(5, 110)) + 5) / 10).max(1),
            Self::Own { bpm } => bpm.clamp(100, 240),
        }
    }
}

pub fn percent(bpm: u16, max: u16) -> u16 {
    ((u32::from(bpm) * 100 + u32::from(max) / 2) / u32::from(max.max(1))) as u16
}

/// 1 to 5. Everything below 60% is the first zone, rest included.
pub fn zone(bpm: u16, max: u16) -> u8 {
    let share = u32::from(bpm) * 100 / u32::from(max.max(1));
    match share {
        0..60 => 1,
        60..70 => 2,
        70..80 => 3,
        80..90 => 4,
        _ => 5,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maximum() {
        assert_eq!(MaxHr::Age { age: 30 }.bpm(), 187);
        assert_eq!(MaxHr::Age { age: 40 }.bpm(), 180);
        assert_eq!(MaxHr::Own { bpm: 195 }.bpm(), 195);
        assert_eq!(MaxHr::Own { bpm: 0 }.bpm(), 100);
        assert_eq!(MaxHr::Age { age: 255 }.bpm(), 131);
    }

    #[test]
    fn borders_belong_to_the_upper_zone() {
        let zones = [119, 120, 139, 140, 159, 160, 179, 180, 230].map(|bpm| zone(bpm, 200));
        assert_eq!(zones, [1, 2, 2, 3, 3, 4, 4, 5, 5]);
        assert_eq!(percent(180, 200), 90);
    }
}
