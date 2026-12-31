//! Built-in themes and themes from the user's folder. The format is described in `docs/themes.md`.
//!
//! This module only reads files. What makes a foreign theme harmless is in `ui/overlay/stage.js`.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Grows when old themes stop working.
const API: u32 = 1;
const MAX_FILE: u64 = 512 * 1024;
const DEFAULT: &str = "heart";

macro_rules! theme_files {
    ($id:literal) => {
        [
            include_str!(concat!("../../../themes/", $id, "/theme.json")),
            include_str!(concat!("../../../themes/", $id, "/theme.html")),
            include_str!(concat!("../../../themes/", $id, "/theme.css")),
        ]
    };
}

const BUILT_IN: [(&str, [&str; 3]); 4] = [
    ("heart", theme_files!("heart")),
    ("minimal", theme_files!("minimal")),
    ("ecg", theme_files!("ecg")),
    ("neon", theme_files!("neon")),
];
const TEMPLATE: [&str; 3] = theme_files!("template");
const FILES: [&str; 3] = ["theme.json", "theme.html", "theme.css"];

/// How one place (the game window or OBS) looks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: String,
    pub color: String,
    pub text: String,
    /// Name of an installed font; empty means the system one.
    pub font: String,
    pub scale: f64,
    pub opacity: f64,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            theme: DEFAULT.into(),
            color: "#ff3b52".into(),
            text: "#ffffff".into(),
            font: String::new(),
            scale: 1.0,
            opacity: 1.0,
        }
    }
}

impl Look {
    /// Keeps values that would make the pulse invisible or break the page out of the settings.
    pub fn checked(mut self) -> Self {
        let defaults = Self::default();
        let is_color = |c: &str| {
            c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
        };
        if !is_color(&self.color) {
            self.color = defaults.color;
        }
        if !is_color(&self.text) {
            self.text = defaults.text;
        }
        self.font = self.font.trim().chars().take(80).collect();
        let within = |value: f64, low: f64, high: f64| {
            if value.is_finite() {
                value.clamp(low, high)
            } else {
                1.0
            }
        };
        self.scale = within(self.scale, 0.4, 1.0);
        self.opacity = within(self.opacity, 0.2, 1.0);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Looks {
    pub overlay: Look,
    pub obs: Look,
    /// OBS looks like the overlay. `None` in files of older versions, which had no such choice.
    pub shared: Option<bool>,
}

impl Looks {
    pub fn shared(&self) -> bool {
        self.shared.unwrap_or(self.overlay == self.obs)
    }

    /// Splitting starts from the current look, so nothing jumps on the stream.
    pub fn share(&mut self, on: bool) {
        if !on && self.shared() {
            self.obs = self.overlay.clone();
        }
        self.shared = Some(on);
    }
}

#[derive(Deserialize)]
struct Manifest {
    api: u32,
    name: Value,
    #[serde(default)]
    description: Value,
    #[serde(default)]
    author: String,
    #[serde(rename = "box")]
    size: (f64, f64),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Theme {
    pub id: String,
    /// Width and height in em.
    #[serde(rename = "box")]
    pub size: (f64, f64),
    pub html: String,
    pub css: String,
}

/// A line in the theme list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ThemeInfo {
    pub id: String,
    /// A string, or an object with a string per language.
    pub name: Value,
    pub description: Value,
    pub author: String,
    pub custom: bool,
    /// Why a theme from the user's folder cannot be used.
    pub error: Option<String>,
    /// What to draw in the list. For a broken theme this is the default one.
    pub theme: Theme,
}

/// A theme together with its settings: all that is needed to draw it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct View {
    pub look: Look,
    pub theme: Theme,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Views {
    pub overlay: View,
    pub obs: View,
}

pub struct Themes {
    dir: PathBuf,
}

impl Themes {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn list(&self) -> Vec<ThemeInfo> {
        let built_in = BUILT_IN.iter().map(|(id, files)| {
            let (info, _) = parse(id, files.map(String::from)).expect("built-in themes are tested");
            info
        });
        let mut custom: Vec<_> = self
            .folders()
            .into_iter()
            .map(
                |id| match read(&self.dir.join(&id)).and_then(|files| parse(&id, files)) {
                    Ok((info, _)) => ThemeInfo {
                        custom: true,
                        ..info
                    },
                    Err(error) => ThemeInfo {
                        name: Value::String(id.clone()),
                        id,
                        description: Value::Null,
                        author: String::new(),
                        custom: true,
                        error: Some(error),
                        theme: self.load(DEFAULT),
                    },
                },
            )
            .collect();
        custom.sort_by(|a, b| a.id.cmp(&b.id));
        built_in.chain(custom).collect()
    }

    /// A theme that is gone or broken is replaced by the default, so there is always a pulse.
    pub fn load(&self, id: &str) -> Theme {
        // Only names that are really in the folder, so an id cannot point elsewhere.
        let custom = || {
            self.folders()
                .iter()
                .any(|f| f == id)
                .then(|| read(&self.dir.join(id)).and_then(|files| parse(id, files)))
        };
        let built_in = |id: &str| {
            BUILT_IN
                .iter()
                .find(|(built_in, _)| *built_in == id)
                .map(|(id, files)| parse(id, files.map(String::from)))
        };
        built_in(id)
            .or_else(custom)
            .and_then(Result::ok)
            .or_else(|| built_in(DEFAULT).and_then(Result::ok))
            .expect("the default theme is built in")
            .1
    }

    pub fn views(&self, looks: &Looks) -> Views {
        let view = |look: &Look| View {
            look: look.clone().checked(),
            theme: self.load(&look.theme),
        };
        Views {
            overlay: view(&looks.overlay),
            obs: view(if looks.shared() {
                &looks.overlay
            } else {
                &looks.obs
            }),
        }
    }

    /// Copies the template into a new folder and returns its id.
    pub fn create(&self) -> io::Result<String> {
        let id = (1..)
            .map(|n| match n {
                1 => "my-theme".to_string(),
                n => format!("my-theme-{n}"),
            })
            .find(|id| !self.dir.join(id).exists())
            .expect("the numbers do not end");
        let folder = self.dir.join(&id);
        fs::create_dir_all(&folder)?;
        for (name, content) in FILES.iter().zip(TEMPLATE) {
            fs::write(folder.join(name), content)?;
        }
        Ok(id)
    }

    /// Folders in the user's themes, except those hidden behind a built-in id.
    fn folders(&self) -> Vec<String> {
        let entries = fs::read_dir(&self.dir).into_iter().flatten().flatten();
        entries
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| !name.starts_with('.') && BUILT_IN.iter().all(|(id, _)| id != name))
            .collect()
    }
}

fn read(folder: &Path) -> Result<[String; 3], String> {
    let file = |name: &str| {
        let path = folder.join(name);
        let size = fs::metadata(&path)
            .map_err(|e| format!("{name}: {e}"))?
            .len();
        if size > MAX_FILE {
            return Err(format!("{name}: larger than {} KB", MAX_FILE / 1024));
        }
        fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))
    };
    Ok([file(FILES[0])?, file(FILES[1])?, file(FILES[2])?])
}

fn parse(id: &str, [json, html, css]: [String; 3]) -> Result<(ThemeInfo, Theme), String> {
    // Windows Notepad may save a byte order mark.
    let manifest: Manifest = serde_json::from_str(json.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("theme.json: {e}"))?;
    if manifest.api != API {
        return Err(format!("theme.json: api {} is not supported", manifest.api));
    }
    let (width, height) = manifest.size;
    if !(0.5..=100.0).contains(&width) || !(0.5..=100.0).contains(&height) {
        return Err("theme.json: box must be two numbers from 0.5 to 100".into());
    }
    let theme = Theme {
        id: id.into(),
        size: manifest.size,
        html,
        css,
    };
    let info = ThemeInfo {
        id: id.into(),
        name: manifest.name,
        description: manifest.description,
        author: manifest.author,
        custom: false,
        error: None,
        theme: theme.clone(),
    };
    Ok((info, theme))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bench() -> (tempfile::TempDir, Themes) {
        let dir = tempfile::tempdir().unwrap();
        let themes = Themes::new(dir.path().join("themes"));
        (dir, themes)
    }

    #[test]
    fn built_in_themes_are_valid() {
        let (_dir, themes) = bench();
        let ids: Vec<_> = themes.list().into_iter().map(|t| t.id).collect();
        assert_eq!(ids, ["heart", "minimal", "ecg", "neon"]);
        for id in ids {
            let theme = themes.load(&id);
            assert_eq!(theme.id, id);
            assert!(theme.html.contains("data-bind=\"bpm\""));
        }
    }

    #[test]
    fn a_new_theme_is_listed_and_loads() {
        let (_dir, themes) = bench();
        assert_eq!(themes.create().unwrap(), "my-theme");
        assert_eq!(themes.create().unwrap(), "my-theme-2");
        let info = themes.list().pop().unwrap();
        assert_eq!(
            (info.id.as_str(), info.custom, info.error),
            ("my-theme-2", true, None)
        );
        assert_eq!(themes.load("my-theme").css, TEMPLATE[2]);
    }

    #[test]
    fn broken_themes_are_explained_and_replaced() {
        let (_dir, themes) = bench();
        let folder = themes.dir().join(themes.create().unwrap());
        for (json, reason) in [
            ("{", "theme.json"),
            (r#"{"api":2,"name":"x","box":[1,1]}"#, "api 2"),
            (r#"{"api":1,"name":"x","box":[0,1]}"#, "box"),
        ] {
            fs::write(folder.join("theme.json"), json).unwrap();
            let error = themes.list().pop().unwrap().error.unwrap();
            assert!(error.contains(reason), "{error}");
            assert_eq!(themes.load("my-theme").id, "heart");
        }
        fs::remove_file(folder.join("theme.css")).unwrap();
        assert!(themes
            .list()
            .pop()
            .unwrap()
            .error
            .unwrap()
            .contains("theme.css"));
    }

    #[test]
    fn an_id_cannot_leave_the_folder() {
        let (dir, themes) = bench();
        themes.create().unwrap();
        fs::rename(themes.dir().join("my-theme"), dir.path().join("outside")).unwrap();
        assert_eq!(themes.load("../outside").id, "heart");
        assert_eq!(themes.load("").id, "heart");
    }

    #[test]
    fn obs_follows_the_overlay_until_it_gets_its_own_look() {
        let (_dir, themes) = bench();
        let neon = Look {
            theme: "neon".into(),
            ..Look::default()
        };
        let mut looks = Looks::default();
        looks.share(true);
        looks.overlay = neon.clone();
        assert_eq!(themes.views(&looks).obs.theme.id, "neon");
        looks.share(false);
        looks.overlay = Look::default();
        assert_eq!(themes.views(&looks).obs.theme.id, "neon");

        // Looks that were different before this choice existed stay different.
        let old: Looks = serde_json::from_str(r#"{"obs":{"theme":"ecg"}}"#).unwrap();
        assert_eq!(themes.views(&old).obs.theme.id, "ecg");
    }

    #[test]
    fn strange_settings_are_corrected() {
        let look = Look {
            color: "red; background: url(x)".into(),
            scale: f64::NAN,
            opacity: 0.0,
            ..Look::default()
        }
        .checked();
        assert_eq!(
            (look.color.as_str(), look.scale, look.opacity),
            ("#ff3b52", 1.0, 0.2)
        );
        assert_eq!(Look::default().checked(), Look::default());
    }
}
