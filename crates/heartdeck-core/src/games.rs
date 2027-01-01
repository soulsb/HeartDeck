//! Which game is running. Only names of running programs are read, never their memory or
//! windows, so there is nothing an anti-cheat could object to.

use serde::{Deserialize, Serialize};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// A game the user has added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    /// Name of the program without `.exe`.
    pub program: String,
    pub name: String,
}

/// The game that is running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playing {
    /// Lower case, without `.exe`.
    pub program: String,
    pub name: String,
    /// Unix seconds.
    pub started: u64,
}

/// A running program the user can pick as a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Program {
    pub program: String,
    /// Name to suggest.
    pub name: String,
}

pub const CS2: &str = "Counter-Strike 2";
pub const DOTA: &str = "Dota 2";
pub const LOL: &str = "League of Legends";

/// Lower case, without `.exe`. The names are those of the game itself, not of its launcher.
const KNOWN: &[(&str, &str)] = &[
    ("cs2", CS2),
    ("dota2", DOTA),
    ("league of legends", LOL),
    ("leagueoflegends", LOL),
    ("valorant-win64-shipping", "VALORANT"),
    ("r5apex", "Apex Legends"),
    ("r5apex_dx12", "Apex Legends"),
    ("fortniteclient-win64-shipping", "Fortnite"),
    ("tslgame", "PUBG"),
    ("overwatch", "Overwatch"),
    ("rainbowsix", "Rainbow Six Siege"),
    ("rainbowsix_vulkan", "Rainbow Six Siege"),
    ("rainbowsix_be", "Rainbow Six Siege"),
    ("cod", "Call of Duty"),
    ("marvel-win64-shipping", "Marvel Rivals"),
    ("deadlock", "Deadlock"),
    ("project8", "Deadlock"),
    ("discovery", "THE FINALS"),
    ("escapefromtarkov", "Escape from Tarkov"),
    ("deltaforceclient-win64-shipping", "Delta Force"),
    ("pioneergame", "ARC Raiders"),
    ("bf6", "Battlefield 6"),
    ("bf2042", "Battlefield 2042"),
    ("bfv", "Battlefield V"),
    ("bf1", "Battlefield 1"),
    ("destiny2", "Destiny 2"),
    ("warframe.x64", "Warframe"),
    ("helldivers2", "HELLDIVERS 2"),
    ("rocketleague", "Rocket League"),
    ("fc26", "EA SPORTS FC 26"),
    ("fc25", "EA SPORTS FC 25"),
    ("nba2k26", "NBA 2K26"),
    ("aces", "War Thunder"),
    ("worldoftanks", "World of Tanks"),
    ("tanki", "Мир танков"),
    ("worldofwarships64", "World of Warships"),
    ("gta5", "GTA V"),
    ("gta5_enhanced", "GTA V"),
    ("rdr2", "Red Dead Redemption 2"),
    ("cyberpunk2077", "Cyberpunk 2077"),
    ("witcher3", "The Witcher 3"),
    ("eldenring", "ELDEN RING"),
    ("nightreign", "ELDEN RING NIGHTREIGN"),
    ("darksoulsiii", "DARK SOULS III"),
    ("sekiro", "Sekiro"),
    ("b1-win64-shipping", "Black Myth: Wukong"),
    ("bg3", "Baldur's Gate 3"),
    ("bg3_dx11", "Baldur's Gate 3"),
    ("hollow_knight", "Hollow Knight"),
    ("hollow knight silksong", "Hollow Knight: Silksong"),
    ("genshinimpact", "Genshin Impact"),
    ("starrail", "Honkai: Star Rail"),
    ("zenlesszonezero", "Zenless Zone Zero"),
    ("wow", "World of Warcraft"),
    ("wowclassic", "World of Warcraft Classic"),
    ("diablo iv", "Diablo IV"),
    ("pathofexile", "Path of Exile"),
    ("pathofexilesteam", "Path of Exile"),
    ("lostark", "Lost Ark"),
    ("sc2_x64", "StarCraft II"),
    ("hearthstone", "Hearthstone"),
    ("robloxplayerbeta", "Roblox"),
    ("robloxplayer", "Roblox"),
    ("minecraft.windows", "Minecraft"),
    ("terraria", "Terraria"),
    ("rustclient", "Rust"),
    ("dayz_x64", "DayZ"),
    ("deadbydaylight-win64-shipping", "Dead by Daylight"),
    ("deadbydaylight-egs-shipping", "Dead by Daylight"),
    ("phasmophobia", "Phasmophobia"),
    ("lethal company", "Lethal Company"),
    ("repo", "R.E.P.O."),
    ("peak", "PEAK"),
    ("among us", "Among Us"),
    ("fallguys_client_game", "Fall Guys"),
    ("geometrydash", "Geometry Dash"),
    ("osu!", "osu!"),
    ("beat saber", "Beat Saber"),
    ("vrchat", "VRChat"),
    ("tekken8", "TEKKEN 8"),
    ("polaris-win64-shipping", "TEKKEN 8"),
    ("streetfighter6", "Street Fighter 6"),
    ("mk12", "Mortal Kombat 1"),
    ("forzahorizon5", "Forza Horizon 5"),
    ("acs", "Assetto Corsa"),
    ("cities2", "Cities: Skylines II"),
    ("civilizationvi", "Civilization VI"),
    ("stalker2-win64-shipping", "S.T.A.L.K.E.R. 2"),
];

/// Minecraft is a Java program like any other, only its arguments tell it apart.
const JAVA: [&str; 2] = ["javaw", "java"];

fn plain(program: &str) -> String {
    let lower = program.trim().to_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_string()
}

fn title(program: &str, own: &[Game]) -> Option<String> {
    let program = plain(program);
    let mine = own.iter().find(|game| plain(&game.program) == program);
    mine.map(|game| game.name.clone()).or_else(|| {
        let known = KNOWN.iter().find(|(name, _)| *name == program)?;
        Some(known.1.into())
    })
}

#[derive(Default)]
pub struct Watcher {
    system: System,
}

impl Watcher {
    /// The game that was started last, if any is running.
    pub fn current(&mut self, own: &[Game]) -> Option<Playing> {
        let light = ProcessRefreshKind::nothing().without_tasks();
        self.system
            .refresh_processes_specifics(ProcessesToUpdate::All, true, light);
        let java: Vec<_> = self
            .system
            .processes()
            .iter()
            .filter(|(_, p)| JAVA.contains(&plain(&p.name().to_string_lossy()).as_str()))
            .map(|(pid, _)| *pid)
            .collect();
        if !java.is_empty() {
            let arguments = light.with_cmd(UpdateKind::OnlyIfNotSet);
            self.system.refresh_processes_specifics(
                ProcessesToUpdate::Some(&java),
                false,
                arguments,
            );
        }
        let games = self.system.processes().values().filter_map(|process| {
            let program = process.name().to_string_lossy();
            let name = title(&program, own).or_else(|| {
                let arguments = process.cmd().iter();
                let minecraft = JAVA.contains(&plain(&program).as_str())
                    && arguments
                        .map(|a| a.to_string_lossy().to_lowercase())
                        .any(|a| a.contains("net.minecraft") || a.contains(".minecraft"));
                minecraft.then(|| "Minecraft".to_string())
            })?;
            Some(Playing {
                program: plain(&program),
                name,
                started: process.start_time(),
            })
        });
        games.max_by(|a, b| (a.started, &a.name).cmp(&(b.started, &b.name)))
    }

    /// Programs that may be games, the heaviest first. Those of the system are left out.
    pub fn programs(&mut self, own: &[Game]) -> Vec<Program> {
        let full = ProcessRefreshKind::nothing()
            .without_tasks()
            .with_memory()
            .with_exe(UpdateKind::OnlyIfNotSet);
        self.system
            .refresh_processes_specifics(ProcessesToUpdate::All, true, full);
        let mut running: Vec<_> = self
            .system
            .processes()
            .values()
            .filter(|p| {
                let place = p.exe().map(|e| e.to_string_lossy().to_lowercase());
                place.is_some_and(|place| !of_the_system(&place))
            })
            .map(|p| (p.memory(), p.name().to_string_lossy().into_owned()))
            .collect();
        running.sort_by(|a, b| b.cmp(a));
        let mut programs: Vec<Program> = Vec::new();
        for (_, name) in running {
            let program = name.strip_suffix(".exe").unwrap_or(&name).to_string();
            let seen = programs.iter().any(|p| p.program == program);
            if seen || title(&program, own).is_some() || plain(&program) == "heartdeck" {
                continue;
            }
            programs.push(Program {
                name: program.clone(),
                program,
            });
        }
        programs.truncate(30);
        programs
    }
}

fn of_the_system(place: &str) -> bool {
    [
        "c:\\windows\\",
        "\\windowsapps\\microsoft",
        "\\edgewebview\\",
        "/system/",
        "/usr/",
        "/sbin/",
        "/library/apple/",
        ".xpc/",
        ".appex/",
    ]
    .iter()
    .any(|part| place.contains(part))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_games_and_own_ones() {
        let own = [
            Game {
                program: "MyGame".into(),
                name: "My game".into(),
            },
            Game {
                program: "cs2".into(),
                name: "Counter-Strike with friends".into(),
            },
        ];
        assert_eq!(title("Dota2.exe", &own).as_deref(), Some("Dota 2"));
        assert_eq!(title("mygame.EXE", &own).as_deref(), Some("My game"));
        // The user's own name wins.
        assert_eq!(
            title("cs2", &own).as_deref(),
            Some("Counter-Strike with friends")
        );
        assert_eq!(title("explorer.exe", &own), None);
    }

    #[test]
    fn the_table_has_no_mistakes() {
        for (i, (program, _)) in KNOWN.iter().enumerate() {
            assert_eq!(*program, plain(program));
            assert!(!KNOWN[..i].iter().any(|(p, _)| p == program), "{program}");
        }
    }

    #[test]
    fn a_running_program_is_found_until_it_ends() {
        let mut watcher = Watcher::default();
        let name = "heartdeck-game";
        let own = [Game {
            program: name.into(),
            name: "Test".into(),
        }];
        assert_eq!(watcher.current(&own), None);
        // A copy of any program that waits is a good enough game.
        let dir = tempfile::tempdir().unwrap();
        let (source, wait) = if cfg!(windows) {
            (
                "C:\\Windows\\System32\\ping.exe",
                ["-n", "60", "127.0.0.1"].as_slice(),
            )
        } else {
            ("/bin/sleep", ["60"].as_slice())
        };
        let game = dir
            .path()
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(source, &game).unwrap();
        let mut child = std::process::Command::new(&game)
            .args(wait)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        // The new program needs a moment to get its name.
        let found = (0..50).find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            watcher.current(&own)
        });
        child.kill().unwrap();
        child.wait().unwrap();
        let found = found.expect("the game is found");
        assert_eq!(
            (found.program.as_str(), found.name.as_str()),
            (name, "Test")
        );
        assert_eq!(watcher.current(&own), None);
    }
}
