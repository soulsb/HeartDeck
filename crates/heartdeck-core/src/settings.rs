//! The settings file.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    effects::Effects, games::Game, gsi::ValveGame, sim::Scenario, themes::Looks,
    treadmill::Treadmill, workout::Plan, zones::MaxHr,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    Simulator {
        #[serde(default)]
        scenario: Scenario,
    },
    Bluetooth {
        /// Bluetooth address on Windows and Linux, an identifier made up by the system on macOS.
        /// Sensors that come another way have a prefix, see [`crate::radios`].
        id: String,
        name: String,
    },
}

/// How many colors `ui/people.js` has.
pub const COLORS: u8 = 6;

/// A sensor of the user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    /// What the sensor calls itself.
    pub name: String,
    /// What the user calls it; empty means the name above.
    #[serde(default)]
    pub alias: String,
    /// `None` until the user picks one; the interface then guesses from the name.
    #[serde(default)]
    pub kind: Option<DeviceKind>,
    /// Worn by somebody else and shown next to the main sensor.
    #[serde(default)]
    pub together: bool,
    /// Number of a color in `ui/people.js`. `None` takes a free one.
    #[serde(default)]
    pub color: Option<u8>,
    /// Age of that person, for their zones. `None` takes the zones of the user.
    #[serde(default)]
    pub age: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Strap,
    Armband,
    Watch,
    /// Passes on what its own sensor says.
    Phone,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub source: Option<Source>,
    /// Sensors that were used at least once, in the order they were added.
    pub devices: Vec<Device>,
    pub treadmill: Option<Treadmill>,
    pub overlay: Overlay,
    /// Port of the OBS page. Chosen once and then kept, because the link is saved in OBS.
    pub port: Option<u16>,
    /// The big screen on a phone.
    pub phone: Phone,
    pub looks: Looks,
    pub max_hr: MaxHr,
    /// Whether sessions are written to the history.
    pub record: bool,
    pub hotkeys: Hotkeys,
    pub effects: Effects,
    /// Interval training.
    pub workout: Plan,
    /// Games the user has added to the known ones.
    pub games: Vec<Game>,
    pub events: GameEvents,
    /// What Roblox calls its experiences, by number. Kept, so that each is asked for only once and
    /// has one name in the whole history.
    pub roblox: BTreeMap<u64, String>,
    pub links: Links,
    /// `None` follows the system.
    pub language: Option<Language>,
    /// `None` follows the system.
    pub appearance: Option<Appearance>,
    pub accent: Accent,
    /// Closing the window leaves HeartDeck in the tray.
    pub close_to_tray: bool,
    /// The first-run guide was finished or skipped.
    pub onboarded: bool,
    /// Ask GitHub about new versions. The only request HeartDeck makes to the internet on its own.
    pub check_updates: bool,
}

/// Whether phones in the local network may open the big screen. The port and the key are kept, so
/// that a link saved on the phone goes on working.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Phone {
    pub on: bool,
    pub port: Option<u16>,
    /// The secret part of the link, made when it is first needed.
    pub key: String,
}

/// Games whose kills, deaths and rounds are marked in the history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameEvents {
    /// These two need a file in the folder of the game, so they wait for the user.
    pub cs2: bool,
    pub dota: bool,
    pub lol: bool,
    /// Needs a mod in the game, and without it nothing happens.
    pub geometry_dash: bool,
    /// Every experience counts as a game of its own. Asks Roblox for its name, so it waits for
    /// the user.
    pub roblox: bool,
    /// The key in the files for the games, made when it is first needed.
    pub key: String,
}

impl GameEvents {
    pub fn valve(&mut self, game: ValveGame) -> &mut bool {
        match game {
            ValveGame::Cs2 => &mut self.cs2,
            ValveGame::Dota => &mut self.dota,
        }
    }
}

impl Default for GameEvents {
    fn default() -> Self {
        Self {
            cs2: false,
            dota: false,
            lol: true,
            geometry_dash: true,
            roblox: false,
            key: String::new(),
        }
    }
}

/// Other programs and services that get the heart rate. Each one only if the user wants it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Links {
    pub vrchat: bool,
    pub discord: bool,
    pub twitch: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    Ru,
    En,
}

/// Colors of the settings window. The pulse above the game has its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    Light,
    Dark,
}

/// The main color of the settings window. The colors themselves are in `ui/main.css`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Accent {
    /// The color of the logo.
    Green,
    Red,
    Blue,
    Orange,
}

/// Combinations like `Control+Alt+KeyH`. Empty means that there is none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    /// Starts and ends arranging of the overlay.
    pub edit: String,
    /// Shows and hides the overlay.
    pub toggle: String,
    /// Starts and stops the challenge.
    pub challenge: String,
    /// Marks the moment of a tilt in the history.
    pub tilt: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self {
            edit: "Control+Alt+KeyH".into(),
            toggle: "Control+Alt+KeyJ".into(),
            challenge: String::new(),
            tilt: String::new(),
        }
    }
}

impl Settings {
    /// Adds the chosen sensor to the list. What the user wrote about a known one stays.
    fn remember_source(&mut self) {
        let Some(Source::Bluetooth { id, name }) = &self.source else {
            return;
        };
        match self.devices.iter_mut().find(|d| d.id == *id) {
            Some(known) => known.name.clone_from(name),
            None => self.devices.push(Device {
                id: id.clone(),
                name: name.clone(),
                alias: String::new(),
                kind: None,
                together: false,
                color: None,
                age: None,
            }),
        }
    }

    /// Changes what the user calls the sensor and what it is.
    pub fn describe_device(&mut self, id: &str, alias: &str, kind: Option<DeviceKind>) {
        if let Some(device) = self.devices.iter_mut().find(|d| d.id == id) {
            device.alias = alias.trim().chars().take(40).collect();
            device.kind = kind;
        }
    }

    /// Adds the sensor of another person.
    pub fn add_friend(&mut self, id: &str, name: &str) {
        if !self.devices.iter().any(|d| d.id == id) {
            self.devices.push(Device {
                id: id.into(),
                name: name.into(),
                alias: String::new(),
                kind: None,
                together: false,
                color: None,
                age: None,
            });
        }
        self.share_device(id, true, None, None);
    }

    /// Changes whether and how the sensor is shown next to the main one.
    pub fn share_device(&mut self, id: &str, together: bool, color: Option<u8>, age: Option<u8>) {
        if let Some(device) = self.devices.iter_mut().find(|d| d.id == id) {
            device.together = together;
            device.color = color.filter(|color| *color < COLORS);
            device.age = age.map(|age| age.clamp(5, 110));
        }
    }

    /// Adds a game or changes the name of a known one.
    pub fn add_game(&mut self, program: &str, name: &str) {
        let (program, name) = (program.trim(), name.trim());
        if program.is_empty() || name.is_empty() {
            return;
        }
        self.remove_game(program);
        self.games.push(Game {
            program: program.into(),
            name: name.chars().take(60).collect(),
        });
    }

    pub fn remove_game(&mut self, program: &str) {
        self.games.retain(|game| game.program != program);
    }

    /// Also stops using the sensor if it is the current one.
    pub fn forget_device(&mut self, id: &str) {
        self.devices.retain(|d| d.id != id);
        if matches!(&self.source, Some(Source::Bluetooth { id: used, .. }) if used == id) {
            self.source = None;
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            source: None,
            devices: Vec::new(),
            treadmill: None,
            overlay: Overlay::default(),
            port: None,
            phone: Phone::default(),
            looks: Looks::default(),
            max_hr: MaxHr::default(),
            record: true,
            hotkeys: Hotkeys::default(),
            effects: Effects::default(),
            workout: Plan::default(),
            games: Vec::new(),
            events: GameEvents::default(),
            roblox: BTreeMap::new(),
            links: Links::default(),
            language: None,
            appearance: None,
            accent: Accent::Green,
            close_to_tray: true,
            onboarded: false,
            check_updates: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overlay {
    pub visible: bool,
    /// Top left corner in physical pixels. `None` until the user moves the window.
    pub position: Option<(i32, i32)>,
    /// The corner it was sent to. `None` if it was moved by hand.
    pub corner: Option<Corner>,
    /// Size in logical pixels.
    pub size: (f64, f64),
}

pub const DEFAULT_SIZE: (f64, f64) = (220.0, 88.0);
pub const MIN_SIZE: (f64, f64) = (100.0, 40.0);
/// The slider ends here. By hand the window can be made larger.
pub const MAX_WIDTH: f64 = 600.0;

impl Default for Overlay {
    fn default() -> Self {
        Self {
            visible: true,
            position: None,
            corner: None,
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
        let mut settings = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                log::warn!("settings.json is damaged, using defaults: {error}");
                let _ = fs::rename(&path, path.with_extension("damaged.json"));
                Settings::default()
            }),
            Err(_) => Settings::default(),
        };
        // Older versions knew only the current sensor.
        settings.remember_source();
        Self { path, settings }
    }

    pub fn get(&self) -> &Settings {
        &self.settings
    }

    /// Applies a change and saves it if anything is different.
    pub fn update(&mut self, change: impl FnOnce(&mut Settings)) -> io::Result<()> {
        let mut next = self.settings.clone();
        change(&mut next);
        next.remember_source();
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

    #[test]
    fn sensors_are_remembered_with_their_names() {
        let dir = tempfile::tempdir().unwrap();
        // A file of an older version, with a sensor but without the list.
        fs::write(
            dir.path().join("settings.json"),
            r#"{"source":{"kind":"bluetooth","id":"a","name":"Belt 1"}}"#,
        )
        .unwrap();
        let mut store = Store::open(dir.path());
        store
            .update(|s| s.describe_device("a", "  My belt ", Some(DeviceKind::Strap)))
            .unwrap();
        let use_sensor = |id: &str| {
            Some(Source::Bluetooth {
                id: id.into(),
                name: format!("Sensor {id}"),
            })
        };
        store.update(|s| s.source = use_sensor("b")).unwrap();
        store.update(|s| s.source = use_sensor("a")).unwrap();
        let store = Store::open(dir.path());
        let mut settings = store.get().clone();
        assert_eq!(settings.devices.len(), 2);
        assert_eq!(settings.devices[0].alias, "My belt");
        assert_eq!(settings.devices[0].name, "Sensor a");

        settings.forget_device("b");
        assert!(settings.source.is_some());
        settings.forget_device("a");
        assert_eq!((settings.source, settings.devices.len()), (None, 0));
    }
}
