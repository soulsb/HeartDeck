//! System-wide key combinations.

use heartdeck_core::session::Mark;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::app::{App, NO_HOTKEYS};

/// Puts the combinations from the settings into effect and reports those that are not available.
pub fn apply(handle: &AppHandle) {
    pause(handle);
    let app = handle.state::<App>();
    let keys = app.settings().hotkeys;
    let mut errors = NO_HOTKEYS;
    errors.edit = register(handle, &keys.edit, |handle, app| {
        app.set_editing(handle, !app.editing());
    });
    errors.toggle = register(handle, &keys.toggle, |handle, app| {
        app.show_overlay(handle, !app.settings().overlay.visible);
    });
    errors.challenge = register(handle, &keys.challenge, |_, app| app.toggle_challenge());
    errors.tilt = register(handle, &keys.tilt, |_, app| app.mark(&[Mark::Tilt]));
    app.set_hotkey_errors(handle, errors);
}

pub fn pause(handle: &AppHandle) {
    if let Err(error) = handle.global_shortcut().unregister_all() {
        log::warn!("the hotkeys are still on: {error}");
    }
}

fn register(handle: &AppHandle, keys: &str, action: fn(&AppHandle, &App)) -> String {
    if keys.is_empty() {
        return String::new();
    }
    let result = handle
        .global_shortcut()
        .on_shortcut(keys, move |handle, _, event| {
            if event.state == ShortcutState::Pressed {
                action(handle, &handle.state::<App>());
            }
        });
    match result {
        Ok(()) => String::new(),
        Err(error) => {
            log::warn!("the hotkey {keys} is not available: {error}");
            error.to_string()
        }
    }
}
