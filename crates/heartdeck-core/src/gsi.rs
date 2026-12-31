//! Events of Counter-Strike 2 and Dota 2 through Valve's Game State Integration: the game itself
//! sends its state to a local address it finds in a small file. HeartDeck writes that file only
//! when the user switches the game on, and deletes it when they switch it off.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::session::Mark;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValveGame {
    Cs2,
    Dota,
}

const FILE: &str = "gamestate_integration_heartdeck.cfg";

impl ValveGame {
    pub const ALL: [Self; 2] = [Self::Cs2, Self::Dota];

    fn app(self) -> u64 {
        match self {
            Self::Cs2 => 730,
            Self::Dota => 570,
        }
    }

    /// The folder inside a Steam library that exists only when the game is installed, and the
    /// one inside it where the file belongs.
    fn folders(self) -> (&'static str, &'static str) {
        match self {
            Self::Cs2 => (
                "steamapps/common/Counter-Strike Global Offensive/game/csgo/cfg",
                "",
            ),
            Self::Dota => (
                "steamapps/common/dota 2 beta/game/dota/cfg",
                "gamestate_integration",
            ),
        }
    }

    /// Where the file goes, or `None` if the game is not installed.
    fn place(self, libraries: &[PathBuf]) -> Option<PathBuf> {
        let (game, own) = self.folders();
        let folder = libraries
            .iter()
            .map(|l| l.join(game))
            .find(|f| f.is_dir())?;
        Some(folder.join(own))
    }

    pub fn installed(self) -> bool {
        self.place(&libraries()).is_some()
    }

    /// Lets the game send its events here, or stops that.
    pub fn connect(self, on: bool, port: u16, token: &str) -> io::Result<()> {
        self.write(&libraries(), on, port, token)
    }

    fn write(self, libraries: &[PathBuf], on: bool, port: u16, token: &str) -> io::Result<()> {
        let folder = self.place(libraries).ok_or(io::ErrorKind::NotFound)?;
        let file = folder.join(FILE);
        if !on {
            return match fs::remove_file(file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let text = config(port, token);
        if fs::read_to_string(&file).is_ok_and(|old| old == text) {
            return Ok(());
        }
        fs::create_dir_all(folder)?;
        fs::write(file, text)
    }
}

fn config(port: u16, token: &str) -> String {
    format!(
        r#""HeartDeck"
{{
  "uri" "http://127.0.0.1:{port}/gsi"
  "timeout" "2.0"
  "buffer" "0.1"
  "throttle" "0.2"
  "heartbeat" "30.0"
  "auth" {{ "token" "{token}" }}
  "data"
  {{
    "provider" "1"
    "map" "1"
    "round" "1"
    "player" "1"
    "player_id" "1"
    "player_match_stats" "1"
  }}
}}
"#
    )
}

/// Folders where Steam keeps games.
fn libraries() -> Vec<PathBuf> {
    steam().map_or(Vec::new(), |steam| libraries_of(&steam))
}

fn libraries_of(steam: &Path) -> Vec<PathBuf> {
    let list = fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
    let mut found = vec![steam.to_path_buf()];
    for line in list.lines() {
        // `"path"		"D:\\Games"`
        let mut parts = line.split('"').skip(1).step_by(2);
        if let (Some("path"), Some(path)) = (parts.next(), parts.next()) {
            found.push(path.replace("\\\\", "\\").into());
        }
    }
    found
}

#[cfg(windows)]
fn steam() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};

    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let mut path = [0u16; 1024];
    let mut size = size_of_val(&path) as u32;
    // SAFETY: the strings end with zero and the size is that of the buffer.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide("Software\\Valve\\Steam").as_ptr(),
            wide("SteamPath").as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            path.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let length = path.iter().position(|&c| c == 0)?;
    (result == 0).then(|| String::from_utf16_lossy(&path[..length]).into())
}

#[cfg(not(windows))]
fn steam() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let place = if cfg!(target_os = "macos") {
        "Library/Application Support/Steam"
    } else {
        ".steam/steam"
    };
    Some(home.join(place))
}

/// A key that only the game's file has, so other programs cannot make up events.
pub fn new_token() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the system gives random numbers");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, Default, Clone, PartialEq)]
struct Seen {
    app: u64,
    /// Changes with the match, so numbers of different matches are never compared.
    map: String,
    kills: Option<u64>,
    deaths: Option<u64>,
    over: bool,
}

/// Turns states of the game into events by comparing neighbouring ones.
#[derive(Default)]
pub struct Events {
    seen: Seen,
}

impl Events {
    /// `key` is the one in the file of the game. `None` means that the message is not from it.
    pub fn feed(&mut self, message: &Value, key: &str) -> Option<Vec<Mark>> {
        if key.is_empty() || message["auth"]["token"].as_str() != Some(key) {
            return None;
        }
        let provider = &message["provider"];
        let app = provider["appid"].as_u64().unwrap_or_default();
        let game = ValveGame::ALL.into_iter().find(|g| g.app() == app)?;
        let (player, map) = (&message["player"], &message["map"]);
        // After death the game reports whoever is being watched.
        let own = |id: &Value| match (id.as_str(), provider["steamid"].as_str()) {
            (Some(id), Some(me)) => id == me,
            _ => game == ValveGame::Dota,
        };
        let own = own(&player["steamid"]);
        let number = |value: &Value| value.as_u64().filter(|_| own);
        let mut next = match game {
            ValveGame::Cs2 => Seen {
                map: map["name"].as_str().unwrap_or_default().into(),
                kills: number(&player["match_stats"]["kills"]),
                deaths: number(&player["match_stats"]["deaths"]),
                over: message["round"]["phase"] == "over",
                app,
            },
            ValveGame::Dota => Seen {
                map: map["matchid"].as_str().unwrap_or_default().into(),
                kills: number(&player["kills"]),
                deaths: number(&player["deaths"]),
                over: map["game_state"] == "DOTA_GAMERULES_STATE_POST_GAME",
                app,
            },
        };
        let mut marks = Vec::new();
        let same = self.seen.app == app && self.seen.map == next.map && !next.map.is_empty();
        if same {
            // While somebody else is watched, the own numbers wait.
            next.kills = next.kills.or(self.seen.kills);
            next.deaths = next.deaths.or(self.seen.deaths);
            let grew = |old: Option<u64>, new: Option<u64>| {
                old.zip(new).map_or(0, |(old, new)| new.saturating_sub(old))
            };
            if map["phase"] != "warmup" {
                let kills = grew(self.seen.kills, next.kills).min(5);
                marks.extend((0..kills).map(|_| Mark::Kill));
                marks.extend((grew(self.seen.deaths, next.deaths) > 0).then_some(Mark::Death));
                marks.extend((next.over && !self.seen.over).then_some(Mark::Round));
            }
        }
        self.seen = next;
        Some(marks)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn cs2(player: &str, kills: u64, deaths: u64, round: &str) -> Value {
        json!({
            "provider": { "name": "Counter-Strike: Global Offensive", "appid": 730, "steamid": "me" },
            "map": { "mode": "competitive", "name": "de_dust2", "phase": "live" },
            "round": { "phase": round },
            "player": { "steamid": player, "match_stats": { "kills": kills, "deaths": deaths } },
            "auth": { "token": "key" }
        })
    }

    #[test]
    fn a_round_of_cs2() {
        let mut events = Events::default();
        // HeartDeck was started in the middle of a match: what was before is not news.
        assert_eq!(events.feed(&cs2("me", 7, 3, "live"), "key"), Some(vec![]));
        assert_eq!(
            events.feed(&cs2("me", 9, 3, "live"), "key"),
            Some(vec![Mark::Kill, Mark::Kill])
        );
        assert_eq!(
            events.feed(&cs2("me", 9, 4, "live"), "key"),
            Some(vec![Mark::Death])
        );
        // Watching a teammate who is much better.
        assert_eq!(
            events.feed(&cs2("friend", 25, 1, "live"), "key"),
            Some(vec![])
        );
        assert_eq!(
            events.feed(&cs2("friend", 26, 1, "over"), "key"),
            Some(vec![Mark::Round])
        );
        assert_eq!(
            events.feed(&cs2("friend", 26, 1, "over"), "key"),
            Some(vec![])
        );
        assert_eq!(
            events.feed(&cs2("me", 9, 4, "freezetime"), "key"),
            Some(vec![])
        );
        assert_eq!(
            events.feed(&cs2("me", 10, 4, "live"), "key"),
            Some(vec![Mark::Kill])
        );
        // The next match on the same map starts from zero.
        assert_eq!(
            events.feed(&cs2("me", 0, 0, "freezetime"), "key"),
            Some(vec![])
        );
        assert_eq!(
            events.feed(&cs2("me", 1, 0, "live"), "key"),
            Some(vec![Mark::Kill])
        );
    }

    #[test]
    fn the_warmup_does_not_count() {
        let mut events = Events::default();
        for kills in 0..3 {
            let mut state = cs2("me", kills, 0, "live");
            state["map"]["phase"] = "warmup".into();
            assert_eq!(events.feed(&state, "key"), Some(vec![]));
        }
    }

    #[test]
    fn a_match_of_dota() {
        let mut events = Events::default();
        let state = |kills: u64, deaths: u64, state: &str| {
            json!({
                "provider": { "name": "Dota 2", "appid": 570 },
                "map": { "matchid": "123", "game_state": state },
                "player": { "steamid": "me", "kills": kills, "deaths": deaths },
                "auth": { "token": "key" }
            })
        };
        let playing = "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS";
        assert_eq!(events.feed(&state(0, 0, playing), "key"), Some(vec![]));
        assert_eq!(
            events.feed(&state(1, 0, playing), "key"),
            Some(vec![Mark::Kill])
        );
        assert_eq!(
            events.feed(&state(1, 1, playing), "key"),
            Some(vec![Mark::Death])
        );
        assert_eq!(
            events.feed(&state(1, 1, "DOTA_GAMERULES_STATE_POST_GAME"), "key"),
            Some(vec![Mark::Round])
        );
    }

    #[test]
    fn only_the_game_knows_the_key() {
        let mut stranger = cs2("me", 1, 1, "live");
        stranger["auth"]["token"] = "guess".into();
        assert_eq!(Events::default().feed(&stranger, "key"), None);
        assert_eq!(Events::default().feed(&json!({}), "key"), None);
        assert_eq!(Events::default().feed(&json!({}), ""), None);
        assert_ne!(new_token(), new_token());
    }

    #[test]
    fn the_file_is_written_to_the_right_library_and_removed() {
        let steam = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        fs::create_dir_all(steam.path().join("steamapps")).unwrap();
        let path = other.path().display().to_string().replace('\\', "\\\\");
        fs::write(
            steam.path().join("steamapps/libraryfolders.vdf"),
            format!(
                "\"libraryfolders\"\n{{\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{path}\"\n\t}}\n}}\n"
            ),
        )
        .unwrap();
        let cfg = other.path().join(ValveGame::Dota.folders().0);
        fs::create_dir_all(&cfg).unwrap();

        let libraries = libraries_of(steam.path());
        assert_eq!(ValveGame::Cs2.place(&libraries), None);
        assert!(ValveGame::Cs2.write(&libraries, true, 1, "key").is_err());
        ValveGame::Dota
            .write(&libraries, true, 47800, "key")
            .unwrap();
        let file = cfg.join("gamestate_integration").join(FILE);
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("http://127.0.0.1:47800/gsi") && text.contains("\"key\""));
        ValveGame::Dota.write(&libraries, false, 0, "").unwrap();
        ValveGame::Dota.write(&libraries, false, 0, "").unwrap();
        assert!(!file.exists());
    }
}
