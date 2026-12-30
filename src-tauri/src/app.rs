//! Shared application state and the commands the interface can call.

use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
};

use heartdeck_core::{
    ble::{radio::SystemRadio, Search},
    engine::Engine,
    settings::{Overlay, Settings, Source, Store, DEFAULT_SIZE, MIN_SIZE},
    state::HrState,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::overlay;

pub struct App {
    store: Mutex<Store>,
    engine: Mutex<Engine>,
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
}

impl App {
    pub fn new(config_dir: &Path) -> Self {
        Self {
            store: Mutex::new(Store::open(config_dir)),
            engine: Mutex::new(Engine::new(
                tauri::async_runtime::handle().inner().clone(),
                Arc::new(SystemRadio::default()),
            )),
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

    pub fn editing(&self) -> bool {
        self.editing.load(Ordering::Relaxed)
    }

    pub fn hotkey_failed(&self) {
        self.hotkey_failed.store(true, Ordering::Relaxed);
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
    let (program, page) = if cfg!(target_os = "macos") {
        let page = if permission {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Bluetooth"
        } else {
            "x-apple.systempreferences:com.apple.BluetoothSettings"
        };
        ("open", page)
    } else {
        ("explorer.exe", "ms-settings:bluetooth")
    };
    if let Err(error) = std::process::Command::new(program).arg(page).spawn() {
        eprintln!("system settings did not open: {error}");
    }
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

#[tauri::command]
pub fn resize_overlay(handle: AppHandle, app: State<'_, App>, width: f64, height: f64) {
    if app.editing() {
        overlay::resize(&handle, (width.max(MIN_SIZE.0), height.max(MIN_SIZE.1)));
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
