//! The settings file.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{sim::Scenario, themes::Looks, zones::MaxHr};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    Simulator {
        #[serde(default)]
        scenario: Scenario,
    },
    Bluetooth {
        /// Bluetooth address on Windows and Linux, an identifier made up by the system on macOS.
        id: String,
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub source: Option<Source>,
    pub overlay: Overlay,
    /// Port of the OBS page. Chosen once and then kept, because the link is saved in OBS.
    pub port: Option<u16>,
    pub looks: Looks,
    pub max_hr: MaxHr,
    /// Whether sessions are written to the history.
    pub record: bool,
    pub hotkeys: Hotkeys,
    /// `None` follows the system.
    pub language: Option<Language>,
    /// Closing the window leaves HeartDeck in the tray.
    pub close_to_tray: bool,
    /// The first-run guide was finished or skipped.
    pub onboarded: bool,
    /// Ask GitHub about new versions. The only request HeartDeck makes to the internet.
    pub check_updates: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    Ru,
    En,
}

/// Combinations like `Control+Alt+KeyH`. Empty means that there is none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    /// Starts and ends arranging of the overlay.
    pub edit: String,
    /// Shows and hides the overlay.
    pub toggle: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            edit: "Control+Alt+KeyH".into(),
            toggle: "Control+Alt+KeyJ".into(),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            source: None,
            overlay: Overlay::default(),
            port: None,
            looks: Looks::default(),
            max_hr: MaxHr::default(),
            record: true,
            hotkeys: Hotkeys::default(),
            language: None,
            close_to_tray: true,
            onboarded: false,
            check_updates: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overlay {
    pub visible: bool,
    /// Top left corner in physical pixels. `None` until the user moves the window.
    pub position: Option<(i32, i32)>,
    /// Size in logical pixels.
    pub size: (f64, f64),
}

pub const DEFAULT_SIZE: (f64, f64) = (220.0, 88.0);
pub const MIN_SIZE: (f64, f64) = (100.0, 40.0);

impl Default for Overlay {
    fn default() -> Self {
        Self {
            visible: true,
            position: None,
            size: DEFAULT_SIZE,
        }
    }
}

pub struct Store {
    path: PathBuf,
    settings: Settings,
}

impl Store {
    /// A missing file gives the defaults. An unreadable one is kept aside, not overwritten.
    pub fn open(dir: &Path) -> Self {
        let path = dir.join("settings.json");
        let settings = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                log::warn!("settings.json is damaged, using defaults: {error}");
                let _ = fs::rename(&path, path.with_extension("damaged.json"));
                Settings::default()
            }),
            Err(_) => Settings::default(),
        };
        Self { path, settings }
    }

    pub fn get(&self) -> &Settings {
        &self.settings
    }

    /// Applies a change and saves it if anything is different.
    pub fn update(&mut self, change: impl FnOnce(&mut Settings)) -> io::Result<()> {
        let mut next = self.settings.clone();
        change(&mut next);
        if next == self.settings {
            return Ok(());
        }
        self.settings = next;
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        // Written next to the real file and moved over it, so a crash cannot leave half a file.
        let temporary = self.path.with_extension("json.tmp");
        fs::write(&temporary, serde_json::to_vec_pretty(&self.settings)?)?;
        fs::rename(&temporary, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("new");
        let mut store = Store::open(&nested);
        assert_eq!(store.get(), &Settings::default());
        store
            .update(|s| {
                s.overlay.position = Some((-1200, 40));
                s.source = Some(Source::Simulator {
                    scenario: Scenario::Spike,
                });
            })
            .unwrap();
        assert_eq!(Store::open(&nested).get(), store.get());
    }

    #[test]
    fn damaged_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("settings.json"), "{oops").unwrap();
        assert_eq!(Store::open(dir.path()).get(), &Settings::default());
        assert!(dir.path().join("settings.damaged.json").exists());
    }

    #[test]
    fn unknown_and_missing_fields_are_fine() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("settings.json"),
            r#"{"future":1,"overlay":{"visible":false}}"#,
        )
        .unwrap();
        let store = Store::open(dir.path());
        assert!(!store.get().overlay.visible);
        assert_eq!(store.get().overlay.size, DEFAULT_SIZE);
    }
}
