//! Which experience is played in Roblox. Roblox writes a log for every start, and joining and
//! leaving an experience are in it. Only that file is read, the game itself is not touched.

use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use serde_json::Value;

/// Names of the program, as in [`crate::games`].
pub const PROGRAMS: [&str; 2] = ["robloxplayerbeta", "robloxplayer"];

const ADDRESS: &str = "https://games.roblox.com";

const JOINED: &str = "[FLog::GameJoinLoadTime]";
/// The places of one experience share this number.
const NUMBER: &str = "universeid:";
const LEFT: [&str; 2] = [
    "[FLog::Network] Time to disconnect replication data",
    "[FLog::SingleSurfaceApp] returnToLuaApp:",
];

pub struct Log {
    dir: Option<PathBuf>,
    /// The file that is being read and how much of it is done.
    file: Option<(PathBuf, u64)>,
    experience: Option<u64>,
}

impl Default for Log {
    fn default() -> Self {
        Self::at(folder())
    }
}

fn folder() -> Option<PathBuf> {
    if cfg!(windows) {
        Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Roblox/logs"))
    } else {
        Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/Logs/Roblox"))
    }
}

impl Log {
    fn at(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            file: None,
            experience: None,
        }
    }

    /// The number of the experience that is played now. `started` is when Roblox was started, in
    /// Unix seconds: older logs are about earlier games.
    pub fn experience(&mut self, started: u64) -> Option<u64> {
        // The clock of the file system and that of the programs may differ a little.
        let since = SystemTime::UNIX_EPOCH + Duration::from_secs(started.saturating_sub(5));
        let newest = self.dir.as_deref().and_then(|dir| newest(dir, since));
        if newest.as_ref() != self.file.as_ref().map(|(path, _)| path) {
            self.experience = None;
            self.file = newest.map(|path| (path, 0));
        }
        if let Err(error) = self.read() {
            log::warn!("the log of Roblox is not read: {error}");
        }
        self.experience
    }

    /// Reads what was added since the last time.
    fn read(&mut self) -> io::Result<()> {
        let Some((path, done)) = &mut self.file else {
            return Ok(());
        };
        let mut file = BufReader::new(File::open(path)?);
        file.seek(SeekFrom::Start(*done))?;
        let mut line = Vec::new();
        loop {
            line.clear();
            let length = file.read_until(b'\n', &mut line)?;
            // The end of the last line is still to come.
            if line.last() != Some(&b'\n') {
                return Ok(());
            }
            *done += length as u64;
            let line = String::from_utf8_lossy(&line);
            if line.contains(JOINED) {
                self.experience = number(&line).or(self.experience);
            } else if LEFT.iter().any(|left| line.contains(left)) {
                self.experience = None;
            }
        }
    }
}

fn number(line: &str) -> Option<u64> {
    let (_, rest) = line.split_once(NUMBER)?;
    let end = rest.find(|c: char| !c.is_ascii_digit());
    let number = rest[..end.unwrap_or(rest.len())].parse().ok();
    number.filter(|n| *n != 0)
}

/// Studio and the installer have their logs in the same folder.
fn newest(dir: &Path, since: SystemTime) -> Option<PathBuf> {
    let files = fs::read_dir(dir).ok()?.flatten();
    let logs = files.filter_map(|file| {
        let name = file.file_name().to_string_lossy().to_lowercase();
        let player = name.contains("player") && !name.contains("installer");
        if !player || !name.ends_with(".log") {
            return None;
        }
        let about = file.metadata().ok()?;
        let created = about.created().or_else(|_| about.modified()).ok()?;
        (created >= since).then(|| (created, file.path()))
    });
    logs.max().map(|(_, path)| path)
}

/// Asks Roblox what the experience is called. The log has only the number.
pub async fn name(experience: u64) -> Option<String> {
    name_from(ADDRESS, experience).await
}

async fn name_from(address: &str, experience: u64) -> Option<String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .ok()?;
    let url = format!("{address}/v1/games?universeIds={experience}");
    let answer = client.get(url).send().await.ok()?;
    let answer: Value = answer.error_for_status().ok()?.json().await.ok()?;
    let name = plain(answer["data"][0]["name"].as_str()?);
    (!name.is_empty()).then_some(name)
}

/// `[🎃 UPDATE] Some Game! 🎉` → `Some Game!`: such additions change every week.
fn plain(name: &str) -> String {
    let mut depth = 0;
    let outside: String = name
        .chars()
        .filter(|c| {
            match c {
                '[' => depth += 1,
                ']' => {
                    depth = (depth - 1).max(0);
                    return false;
                }
                _ => {}
            }
            depth == 0
        })
        .collect();
    let trimmed = outside
        .trim_start_matches(|c: char| !c.is_alphanumeric() && c != '(')
        .trim_end_matches(|c: char| !c.is_alphanumeric() && !"!?.)+".contains(c));
    let name = if trimmed.is_empty() { name } else { trimmed };
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    name.chars().take(60).collect::<String>().trim().to_string()
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use axum::{extract::Query, routing::get, Json, Router};
    use serde_json::json;

    use super::*;

    // Lines of real logs that people attached to posts on the Roblox forum, with other numbers.
    const JOIN: &str = "2025-10-30T16:48:34.969Z,0.969675,4250,6 [FLog::Output] ! Joining game 'e8126cb2-0000-0000-0000-c58df7e06b44' place 1085 at 10.0.0.1\n\
        2025-10-30T16:48:34.969Z,0.969675,4250,6 [FLog::GameJoinLoadTime] Report game_join_loadtime: placeid:1085, join_time:0.58182176099997373608, universeid:3918, referral_page:RequestGame, sid:07809818, clienttime:1761842914, userid:1,\n";
    const TELEPORT: &str = "2025-10-30T16:49:45.511Z,14.511832,1938,6,Info [FLog::UgcExperienceController] UgcExperienceController: doTeleport: url \n\
        2025-10-30T16:49:45.517Z,14.517838,19a4,7 [FLog::Network] Client:Disconnect\n\
        2025-10-30T16:49:45.517Z,14.517838,19a4,7 [FLog::Network] Time to disconnect replication data: 0.017800\n\
        2025-10-30T16:49:45.707Z,14.707009,19a4,6 [FLog::GameJoinLoadTime] Report game_join_loadtime: placeid:1157, join_time:0, universeid:3918, referral_page:, sid:f42e\n";
    const KICKED: &str = "2025-10-30T16:50:53.085Z,79.085289,4254,7 [FLog::Network] Time to disconnect replication data: 0.033400\n\
        2025-10-30T16:50:53.085Z,79.085289,4254,7 [FLog::Network] Sending disconnect with reason: 277\n";

    fn write(dir: &Path, name: &str, text: &str) {
        let mut options = fs::OpenOptions::new();
        let file = options.create(true).append(true).open(dir.join(name));
        file.unwrap().write_all(text.as_bytes()).unwrap();
    }

    #[test]
    fn joining_moving_and_leaving() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = Log::at(Some(dir.path().into()));
        assert_eq!(log.experience(0), None);
        let name = "0.697.0.6970925_20251030T164834Z_Player_1A2B3_last.log";
        write(dir.path(), name, "2025-10-30T16:48:34.076Z starting\n");
        assert_eq!(log.experience(0), None);
        // The line is not finished yet.
        write(dir.path(), name, &JOIN[..JOIN.len() - 30]);
        assert_eq!(log.experience(0), None);
        write(dir.path(), name, &JOIN[JOIN.len() - 30..]);
        assert_eq!(log.experience(0), Some(3918));
        write(dir.path(), name, TELEPORT);
        assert_eq!(log.experience(0), Some(3918));
        write(dir.path(), name, KICKED);
        assert_eq!(log.experience(0), None);
        write(dir.path(), name, &JOIN.replace("3918", "77"));
        assert_eq!(log.experience(0), Some(77));
    }

    #[test]
    fn other_logs_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = Log::at(Some(dir.path().into()));
        write(dir.path(), "0.697_Studio_1.log", JOIN);
        write(dir.path(), "RobloxPlayerInstaller_1.log", JOIN);
        assert_eq!(log.experience(0), None);
        write(dir.path(), "0.697_Player_1.log", JOIN);
        assert_eq!(log.experience(0), Some(3918));
        // Roblox was started again and has not made its new log yet.
        let later = SystemTime::now() + Duration::from_secs(60);
        let later = later.duration_since(SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(log.experience(later.as_secs()), None);
        assert_eq!(Log::at(None).experience(0), None);
    }

    #[test]
    fn names_without_what_changes_every_week() {
        assert_eq!(plain("[🎃 UPDATE] Some Game! 🎉"), "Some Game!");
        assert_eq!(plain("🔥 Tower (Classic)  [x2]"), "Tower (Classic)");
        assert_eq!(plain("Бег от цунами 🌊"), "Бег от цунами");
        assert_eq!(plain("[ALPHA]"), "[ALPHA]");
        assert_eq!(plain("  "), "");
    }

    #[tokio::test]
    async fn the_name_is_asked_for_by_number() {
        type Numbers = std::collections::HashMap<String, String>;
        let page = |Query(asked): Query<Numbers>| async move {
            match asked["universeIds"].as_str() {
                "3918" => Json(json!({ "data": [{ "id": 3918, "name": "[NEW] Some Game" }] })),
                _ => Json(json!({ "data": [] })),
            }
        };
        let router = Router::new().route("/v1/games", get(page));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await });
        assert_eq!(
            name_from(&address, 3918).await.as_deref(),
            Some("Some Game")
        );
        assert_eq!(name_from(&address, 1).await, None);
        server.abort();
        assert_eq!(name_from("http://127.0.0.1:1", 3918).await, None);
    }
}
