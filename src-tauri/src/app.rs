//! Shared application state and the commands the interface can call.

use std::{
    ffi::OsStr,
    path::Path,
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
};

use heartdeck_core::{
    ble::{radio::SystemRadio, Search},
    engine::Engine,
    server::{Server, ServerStatus},
    session::{self, Recorder, SessionDetails, SessionInfo},
    settings::{Overlay, Settings, Source, Store, DEFAULT_SIZE},
    state::HrState,
    themes::{Look, ThemeInfo, Themes, View, Views},
    zones::MaxHr,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tokio::sync::watch;

use crate::overlay;

pub struct App {
    store: Mutex<Store>,
    engine: Mutex<Engine>,
    server: Mutex<Server>,
    recorder: Mutex<Recorder>,
    themes: Themes,
    views: watch::Sender<Views>,
    obs_view: watch::Sender<View>,
    editing: AtomicBool,
    hotkey_failed: AtomicBool,
}

/// Everything the interface shows except the heart rate itself.
#[derive(Serialize, Clone)]
pub struct Snapshot {
    version: &'static str,
    source: Option<Source>,
    overlay_visible: bool,
    overlay_editing: bool,
    hotkey_failed: bool,
    heart: HrState,
    search: Search,
    server: ServerStatus,
    views: Views,
    max_hr: MaxHr,
    /// The maximum that follows from `max_hr`.
    max_bpm: u16,
    record: bool,
}

impl App {
    pub fn new(config_dir: &Path) -> Self {
        let store = Store::open(config_dir);
        let themes = Themes::new(config_dir.join("themes"));
        let views = themes.views(&store.get().looks);
        let recorder = Recorder::new(config_dir.join("sessions"), store.get().record);
        let engine = Engine::new(
            tauri::async_runtime::handle().inner().clone(),
            Arc::new(SystemRadio::default()),
        );
        engine.set_max_hr(store.get().max_hr.bpm());
        Self {
            store: Mutex::new(store),
            themes,
            obs_view: watch::Sender::new(views.obs.clone()),
            views: watch::Sender::new(views),
            engine: Mutex::new(engine),
            recorder: Mutex::new(recorder),
            server: Mutex::new(Server::default()),
            editing: AtomicBool::new(false),
            hotkey_failed: AtomicBool::new(false),
        }
    }

    pub fn settings(&self) -> Settings {
        self.store.lock().unwrap().get().clone()
    }

    pub fn engine(&self) -> MutexGuard<'_, Engine> {
        self.engine.lock().unwrap()
    }

    pub fn recorder(&self) -> MutexGuard<'_, Recorder> {
        self.recorder.lock().unwrap()
    }

    pub fn record(&self, state: &HrState) {
        if let Err(error) = self.recorder().feed(state) {
            eprintln!("the session is not recorded: {error}");
        }
    }

    fn max_bpm(&self) -> u16 {
        self.settings().max_hr.bpm()
    }

    pub fn editing(&self) -> bool {
        self.editing.load(Ordering::Relaxed)
    }

    pub fn hotkey_failed(&self) {
        self.hotkey_failed.store(true, Ordering::Relaxed);
    }

    pub fn subscribe_server(&self) -> watch::Receiver<ServerStatus> {
        self.server.lock().unwrap().subscribe()
    }

    /// Serves the OBS page on the given port, or on a free one other than `avoid`.
    pub fn start_server(&self, port: Option<u16>, avoid: Option<u16>) {
        let heart = self.engine().subscribe();
        let runtime = tauri::async_runtime::handle();
        self.server.lock().unwrap().start(
            runtime.inner(),
            port,
            avoid,
            heart,
            self.obs_view.subscribe(),
        );
    }

    pub fn subscribe_views(&self) -> watch::Receiver<Views> {
        self.views.subscribe()
    }

    /// Reads the chosen themes again and shows them everywhere.
    fn refresh_views(&self) {
        let views = self.themes.views(&self.settings().looks);
        self.obs_view.send_if_modified(|v| replace(v, &views.obs));
        self.views.send_if_modified(|v| replace(v, &views));
    }

    /// The link is saved in OBS, so the port must stay the same from now on.
    pub fn keep_port(&self, handle: &AppHandle, status: &ServerStatus) {
        if !status.busy && status.port.is_some() && status.port != self.settings().port {
            self.update(handle, |s| s.port = status.port);
        }
    }

    fn update(&self, handle: &AppHandle, change: impl FnOnce(&mut Settings)) {
        let saved = self.store.lock().unwrap().update(change);
        if let Err(error) = saved {
            eprintln!("settings were not saved: {error}");
        }
        self.announce(handle);
    }

    fn announce(&self, handle: &AppHandle) {
        let _ = handle.emit("app", self.snapshot());
    }

    fn snapshot(&self) -> Snapshot {
        let settings = self.settings();
        let engine = self.engine();
        Snapshot {
            version: env!("CARGO_PKG_VERSION"),
            source: settings.source,
            overlay_visible: settings.overlay.visible,
            overlay_editing: self.editing(),
            hotkey_failed: self.hotkey_failed.load(Ordering::Relaxed),
            heart: engine.subscribe().borrow().clone(),
            search: engine.subscribe_search().borrow().clone(),
            server: self.subscribe_server().borrow().clone(),
            views: self.views.borrow().clone(),
            max_hr: settings.max_hr,
            max_bpm: settings.max_hr.bpm(),
            record: settings.record,
        }
    }

    pub fn set_editing(&self, handle: &AppHandle, editing: bool) {
        if !editing {
            self.save_geometry(handle);
        }
        self.editing.store(editing, Ordering::Relaxed);
        // A hidden window cannot be arranged.
        if editing {
            overlay::set_visible(handle, true);
        }
        overlay::set_editing(handle, editing);
        self.update(handle, |s| s.overlay.visible |= editing);
    }

    /// Remembers where the user left the overlay. Outside the edit mode it cannot have moved.
    pub fn save_geometry(&self, handle: &AppHandle) {
        if !self.editing() {
            return;
        }
        if let Some((position, size)) = overlay::geometry(handle) {
            self.update(handle, |s| {
                s.overlay.position = Some(position);
                s.overlay.size = size;
            });
        }
    }
}

/// Changes the value and tells whether it was different.
fn replace<T: PartialEq + Clone>(old: &mut T, new: &T) -> bool {
    let changed = old != new;
    if changed {
        old.clone_from(new);
    }
    changed
}

/// Shows a file, folder or system page with the program the system has for it.
fn open_with_system(target: impl AsRef<OsStr>) {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    if let Err(error) = Command::new(program).arg(target).spawn() {
        eprintln!("the system did not open it: {error}");
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Overlay,
    Obs,
}

#[tauri::command]
pub fn snapshot(app: State<'_, App>) -> Snapshot {
    app.snapshot()
}

#[tauri::command]
pub fn set_source(handle: AppHandle, app: State<'_, App>, source: Option<Source>) {
    app.engine().set_source(source.clone());
    app.update(&handle, |s| s.source = source);
}

#[tauri::command]
pub fn search_sensors(app: State<'_, App>, on: bool) {
    app.engine().set_searching(on);
}

/// Opens the system page where Bluetooth is switched on or allowed.
#[tauri::command]
pub fn open_bluetooth_settings(permission: bool) {
    open_with_system(match (cfg!(target_os = "macos"), permission) {
        (true, true) => "x-apple.systempreferences:com.apple.preference.security?Privacy_Bluetooth",
        (true, false) => "x-apple.systempreferences:com.apple.BluetoothSettings",
        _ => "ms-settings:bluetooth",
    });
}

#[tauri::command]
pub fn set_look(handle: AppHandle, app: State<'_, App>, place: Place, look: Look) {
    let look = look.checked();
    app.update(&handle, |s| match place {
        Place::Overlay => s.looks.overlay = look,
        Place::Obs => s.looks.obs = look,
    });
    app.refresh_views();
}

/// Also picks up changes in the files of a theme that is being edited.
#[tauri::command]
pub fn list_themes(app: State<'_, App>) -> Vec<ThemeInfo> {
    app.refresh_views();
    app.themes.list()
}

#[tauri::command]
pub fn create_theme(app: State<'_, App>) -> Result<String, String> {
    let id = app.themes.create().map_err(|e| e.to_string())?;
    open_with_system(app.themes.dir().join(&id));
    Ok(id)
}

#[tauri::command]
pub fn open_themes(app: State<'_, App>) -> Result<(), String> {
    std::fs::create_dir_all(app.themes.dir()).map_err(|e| e.to_string())?;
    open_with_system(app.themes.dir());
    Ok(())
}

#[tauri::command]
pub fn copy_obs_link(handle: AppHandle, app: State<'_, App>) -> Result<(), String> {
    let port = app.subscribe_server().borrow().port;
    let port = port.ok_or("the page is not running")?;
    handle
        .clipboard()
        .write_text(format!("http://127.0.0.1:{port}/"))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn change_port(app: State<'_, App>) {
    let current = app.subscribe_server().borrow().port;
    app.start_server(None, current);
}

#[tauri::command]
pub fn show_overlay(handle: AppHandle, app: State<'_, App>, visible: bool) {
    if !visible && app.editing() {
        app.set_editing(&handle, false);
    }
    overlay::set_visible(&handle, visible);
    app.update(&handle, |s| s.overlay.visible = visible);
}

#[tauri::command]
pub fn edit_overlay(handle: AppHandle, app: State<'_, App>, editing: bool) {
    app.set_editing(&handle, editing);
}

/// Follows the pointer until the button is released: moves the overlay or pulls its corner.
#[cfg(target_os = "macos")]
#[tauri::command]
pub fn grab_overlay(handle: AppHandle, app: State<'_, App>, corner: bool) {
    if app.editing() {
        overlay::follow_pointer(handle, corner);
    }
}

#[tauri::command]
pub fn resize_overlay(handle: AppHandle, app: State<'_, App>, width: f64, height: f64) {
    if app.editing() {
        overlay::resize(&handle, (width, height));
    }
}

#[tauri::command]
pub fn reset_overlay(handle: AppHandle, app: State<'_, App>) {
    overlay::place(
        &handle,
        &Overlay {
            position: None,
            size: DEFAULT_SIZE,
            visible: true,
        },
    );
    overlay::set_visible(&handle, true);
    app.update(&handle, |s| s.overlay = Overlay::default());
}

#[tauri::command]
pub fn set_max_hr(handle: AppHandle, app: State<'_, App>, max_hr: MaxHr) {
    app.engine().set_max_hr(max_hr.bpm());
    app.update(&handle, |s| s.max_hr = max_hr);
}

#[tauri::command]
pub fn set_recording(handle: AppHandle, app: State<'_, App>, on: bool) {
    app.recorder().set_enabled(on);
    app.update(&handle, |s| s.record = on);
}

// The commands below read or write files, so they run outside the window thread.

#[tauri::command(async)]
pub fn list_sessions(app: State<'_, App>) -> Vec<SessionInfo> {
    let history = app.recorder().history();
    history.list(app.max_bpm())
}

#[tauri::command(async)]
pub fn get_session(app: State<'_, App>, id: u64) -> Result<SessionDetails, String> {
    let history = app.recorder().history();
    history
        .details(id, app.max_bpm(), 600)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn delete_session(app: State<'_, App>, id: u64) -> Result<(), String> {
    app.recorder().delete(id).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn delete_sessions(app: State<'_, App>) -> Result<(), String> {
    app.recorder().delete_all().map_err(|e| e.to_string())
}

/// Asks where to save the table. Gives `false` if the user changed their mind.
#[tauri::command(async)]
pub fn export_session(
    handle: AppHandle,
    app: State<'_, App>,
    id: u64,
    russian: bool,
) -> Result<bool, String> {
    let history = app.recorder().history();
    let csv = history
        .csv(id, app.max_bpm(), russian)
        .map_err(|e| e.to_string())?;
    save_as(
        &handle,
        &format!("HeartDeck {}.csv", session::file_time(id)),
        "csv",
        &csv,
    )
}

fn save_as(handle: &AppHandle, name: &str, extension: &str, text: &str) -> Result<bool, String> {
    let dialog = handle.dialog().file().set_file_name(name);
    let Some(path) = dialog
        .add_filter(extension.to_uppercase(), &[extension])
        .blocking_save_file()
    else {
        return Ok(false);
    };
    let path = path.into_path().map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())?;
    Ok(true)
}
