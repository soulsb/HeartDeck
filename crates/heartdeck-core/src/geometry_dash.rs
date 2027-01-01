//! Events of Geometry Dash. The game has none of its own, so they come from a small mod for
//! Geode, see `mods/geometry-dash`. The mod finds HeartDeck by a file in the settings folder.

use std::{fs, io, path::Path};

use serde::Deserialize;
use serde_json::{json, Value};

use crate::session::{Step, StepKind};

const FILE: &str = "geometry-dash.json";
/// The mod sends about one event a second. More at once is not from it.
const MOST: usize = 200;

/// Tells the mod where to send events, or stops that.
pub fn connect(dir: &Path, link: Option<(u16, &str)>) -> io::Result<()> {
    let file = dir.join(FILE);
    let Some((port, key)) = link else {
        return match fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    };
    let text = json!({ "port": port, "key": key }).to_string();
    if fs::read_to_string(&file).is_ok_and(|old| old == text) {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    fs::write(file, text)
}

#[derive(Deserialize)]
struct Event {
    event: StepKind,
    /// Zero for a level that is not published.
    id: u64,
    name: String,
    /// Zero in practice.
    attempt: u32,
    /// Platformer levels have none.
    percent: Option<f32>,
}

/// `None` means that the message is not from the mod.
pub fn read(message: &Value, key: &str) -> Option<Vec<Step>> {
    if key.is_empty() || message["geometry_dash"]["key"].as_str() != Some(key) {
        return None;
    }
    let events = message["geometry_dash"]["events"].as_array()?;
    let steps = events.iter().take(MOST).filter_map(|event| {
        let event = Event::deserialize(event).ok()?;
        // A line of the file must stay one line.
        let name = event.name.split_whitespace().collect::<Vec<_>>().join(" ");
        Some(Step {
            kind: event.event,
            level: format!(
                "{} {}",
                event.id,
                name.chars().take(60).collect::<String>().trim()
            ),
            attempt: event.attempt,
            percent: event.percent.map(|p| p.clamp(0.0, 100.0) as u8),
        })
    });
    Some(steps.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_of_the_mod() {
        let message = json!({ "geometry_dash": { "key": "key", "events": [
            { "event": "start", "id": 128, "name": "Stereo\n Madness", "attempt": 3, "percent": 0.0 },
            { "event": "death", "id": 128, "name": "Stereo Madness", "attempt": 3, "percent": 42.9 },
            { "event": "complete", "id": 0, "name": "", "attempt": 1, "percent": null },
            { "event": "something new" },
        ] } });
        let steps = read(&message, "key").unwrap();
        assert_eq!(steps.len(), 3);
        assert_eq!(
            steps[1],
            Step {
                kind: StepKind::Death,
                level: "128 Stereo Madness".into(),
                attempt: 3,
                percent: Some(42),
            }
        );
        assert_eq!(steps[0].level, steps[1].level);
        assert_eq!((steps[2].level.as_str(), steps[2].percent), ("0 ", None));
        assert_eq!(read(&message, "other"), None);
        assert_eq!(read(&message, ""), None);
        assert_eq!(read(&json!({}), ""), None);
    }

    #[test]
    fn the_file_for_the_mod() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("new");
        connect(&nested, Some((47800, "key"))).unwrap();
        let text = fs::read_to_string(nested.join(FILE)).unwrap();
        let link: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(link, json!({ "port": 47800, "key": "key" }));
        connect(&nested, None).unwrap();
        connect(&nested, None).unwrap();
        assert!(!nested.join(FILE).exists());
    }
}
