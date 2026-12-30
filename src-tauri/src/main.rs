#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod overlay;

use std::path::PathBuf;

use app::App;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tokio::sync::watch;

/// Sends every new value to the windows. Values that come faster than they are sent are skipped.
fn forward<T>(
    handle: &AppHandle,
    event: &'static str,
    mut values: watch::Receiver<T>,
    also: impl Fn(&AppHandle, &T) + Send + 'static,
) where
    T: Clone + Serialize + Send + Sync + 'static,
{
    let handle = handle.clone();
    tauri::async_runtime::spawn(async move {
        while values.changed().await.is_ok() {
            let value = values.borrow_and_update().clone();
            also(&handle, &value);
            let _ = handle.emit(event, value);
        }
    });
}

fn main() {
    let builder = tauri::Builder::default()
        // Must be the first plugin: a second launch only brings the running window forward.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build());
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(tauri_nspanel::init());

    builder
        .invoke_handler(tauri::generate_handler![
            app::snapshot,
            app::set_source,
            app::search_sensors,
            app::open_bluetooth_settings,
            app::set_look,
            app::list_themes,
            app::create_theme,
            app::open_themes,
            app::copy_obs_link,
            app::change_port,
            app::show_overlay,
            app::edit_overlay,
            #[cfg(target_os = "macos")]
            app::grab_overlay,
            app::resize_overlay,
            app::reset_overlay,
            app::set_max_hr,
            app::set_recording,
            app::list_sessions,
            app::get_session,
            app::delete_session,
            app::delete_sessions,
            app::export_session,
        ])
        .setup(|tauri_app| {
            let handle = tauri_app.handle();
            // The override keeps automated runs away from the user's real settings.
            let dir = match std::env::var_os("HEARTDECK_CONFIG_DIR") {
                Some(dir) => PathBuf::from(dir),
                None => handle.path().app_config_dir()?,
            };
            let state = App::new(&dir);
            let settings = state.settings();
            let heart = state.engine().subscribe();
            let search = state.engine().subscribe_search();
            let server = state.subscribe_server();
            let views = state.subscribe_views();
            tauri_app.manage(state);

            overlay::create(handle, &settings.overlay)?;

            let edit = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyH);
            let registered = handle
                .global_shortcut()
                .on_shortcut(edit, |handle, _, event| {
                    if event.state == ShortcutState::Pressed {
                        let app = handle.state::<App>();
                        app.set_editing(handle, !app.editing());
                    }
                });
            if let Err(error) = registered {
                eprintln!("the overlay hotkey is taken: {error}");
                handle.state::<App>().hotkey_failed();
            }

            handle.state::<App>().engine().set_source(settings.source);
            handle.state::<App>().start_server(settings.port, None);
            forward(handle, "heart", heart, |handle, state| {
                handle.state::<App>().record(state)
            });
            forward(handle, "search", search, |_, _| {});
            forward(handle, "views", views, |_, _| {});
            forward(handle, "server", server, |handle, status| {
                handle.state::<App>().keep_port(handle, status)
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            // The overlay has no close button of its own, so it must not outlive the main window.
            if window.label() == "main" && matches!(event, WindowEvent::Destroyed) {
                window.app_handle().exit(0);
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to start HeartDeck")
        .run(|handle, event| {
            if let RunEvent::ExitRequested { .. } = event {
                handle.state::<App>().save_geometry(handle);
                handle.state::<App>().recorder().finish();
            }
        });
}
