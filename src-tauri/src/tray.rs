//! The icon in the tray (Windows) or in the menu bar (macOS).
//!
//! There is none on Linux: it needs a system library that is often missing, and HeartDeck is
//! only developed there.

use std::sync::Mutex;

use heartdeck_core::settings::Language;
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, Wry,
};

use crate::app::App;

pub const AVAILABLE: bool = cfg!(any(windows, target_os = "macos"));

struct Tray {
    open: MenuItem<Wry>,
    show: CheckMenuItem<Wry>,
    edit: CheckMenuItem<Wry>,
    quit: MenuItem<Wry>,
    /// What the menu says now. The menu is touched only when this changes.
    shown: Mutex<Option<(Language, bool, bool)>>,
}

pub fn create(handle: &AppHandle) -> tauri::Result<()> {
    if !AVAILABLE {
        return Ok(());
    }
    // The real texts come from `refresh`.
    let tray = Tray {
        open: MenuItem::with_id(handle, "open", "", true, None::<&str>)?,
        show: CheckMenuItem::with_id(handle, "show", "", true, true, None::<&str>)?,
        edit: CheckMenuItem::with_id(handle, "edit", "", true, false, None::<&str>)?,
        quit: MenuItem::with_id(handle, "quit", "", true, None::<&str>)?,
        shown: Mutex::new(None),
    };
    let menu = Menu::with_items(
        handle,
        &[
            &tray.open,
            &tray.show,
            &tray.edit,
            &PredefinedMenuItem::separator(handle)?,
            &tray.quit,
        ],
    )?;
    let mut icon = TrayIconBuilder::with_id("main")
        .tooltip("HeartDeck")
        .menu(&menu)
        // Windows: a left click opens the program, a right click the menu. macOS: always the menu.
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|handle, event| {
            let app = handle.state::<App>();
            match event.id().as_ref() {
                "open" => show_main(handle),
                "show" => app.show_overlay(handle, !app.settings().overlay.visible),
                "edit" => app.set_editing(handle, !app.editing()),
                "quit" => handle.exit(0),
                _ => {}
            }
        })
        .on_tray_icon_event(|icon, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                if cfg!(windows) {
                    show_main(icon.app_handle());
                }
            }
        });
    if cfg!(target_os = "macos") {
        // One color, which the system turns white or black to suit the menu bar.
        icon = icon.icon_templated(tauri::include_image!("icons/menubar.png"));
    } else if let Some(image) = handle.default_window_icon() {
        icon = icon.icon(image.clone());
    }
    icon.build(handle)?;
    handle.manage(tray);
    refresh(handle, &handle.state::<App>());
    Ok(())
}

/// Keeps the menu in step with the settings.
pub fn refresh(handle: &AppHandle, app: &App) {
    let Some(tray) = handle.try_state::<Tray>() else {
        return;
    };
    let next = (
        app.language(),
        app.settings().overlay.visible,
        app.editing(),
    );
    let mut shown = tray.shown.lock().unwrap();
    if *shown == Some(next) {
        return;
    }
    *shown = Some(next);
    let (language, visible, editing) = next;
    let [open, show, edit, quit] = match language {
        Language::Ru => [
            "Открыть HeartDeck",
            "Показывать окно с пульсом",
            "Передвинуть окно с пульсом",
            "Выйти",
        ],
        Language::En => [
            "Open HeartDeck",
            "Show the overlay",
            "Move the overlay",
            "Quit",
        ],
    };
    let _ = tray.open.set_text(open);
    let _ = tray.show.set_text(show);
    let _ = tray.show.set_checked(visible);
    let _ = tray.edit.set_text(edit);
    let _ = tray.edit.set_checked(editing);
    let _ = tray.quit.set_text(quit);
}

pub fn show_main(handle: &AppHandle) {
    if let Some(window) = handle.get_webview_window("main") {
        let _ = window.show();
        handle.state::<App>().set_main_open(handle, true);
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
