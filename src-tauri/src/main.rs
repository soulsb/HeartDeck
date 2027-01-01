#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod big;
mod hotkeys;
mod overlay;
mod tray;

use std::{path::PathBuf, sync::Mutex, time::Duration};

use app::App;
use heartdeck_core::{games, gsi, logfile::LogFile, lol, state::Status};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tokio::sync::{mpsc, watch};

/// Argument of the start together with the system.
const HIDDEN: &str = "--hidden";
/// Opens the big screen, also when HeartDeck is already running. For shortcuts and for the tests.
const BIG: &str = "--big";

/// Games in exclusive full screen own the whole picture, so nothing can be drawn above them.
/// Windows tells when there is one, and the interface can then say what to do.
#[cfg(windows)]
fn watch_for_exclusive_games(handle: &AppHandle) {
    use windows_sys::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN,
    };

    let handle = handle.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(5));
        let mut state = 0;
        // SAFETY: the function only writes to the given variable.
        let result = unsafe { SHQueryUserNotificationState(&mut state) };
        let app = handle.state::<App>();
        if result == 0 && state == QUNS_RUNNING_D3D_FULL_SCREEN && app.settings().overlay.visible {
            app.saw_exclusive_game(&handle);
            return;
        }
    });
}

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
            handle.state::<App>().send(&handle, event, value);
        }
    });
}

/// Everything that happens without a message from the sensor: the clock of the challenge, the
/// game that is running and what happens in it.
fn follow_games(handle: &AppHandle, mut messages: mpsc::Receiver<Value>) {
    let clock = handle.clone();
    tauri::async_runtime::spawn(async move {
        let mut second = tokio::time::interval(Duration::from_secs(1));
        loop {
            second.tick().await;
            clock.state::<App>().step();
        }
    });

    // Going through all programs takes a few milliseconds and may wait for the system.
    let watcher = handle.clone();
    std::thread::spawn(move || {
        let mut programs = games::Watcher::default();
        loop {
            let app = watcher.state::<App>();
            let settings = app.settings();
            if settings.record {
                app.set_game(&watcher, programs.current(&settings.games));
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });

    let valve = handle.clone();
    tauri::async_runtime::spawn(async move {
        let mut events = gsi::Events::default();
        while let Some(message) = messages.recv().await {
            let app = valve.state::<App>();
            if let Some(marks) = events.feed(&message, &app.settings().events.key) {
                app.mark(&marks);
            }
        }
    });

    let riot = handle.clone();
    tauri::async_runtime::spawn(async move {
        let mut events = lol::Events::default();
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let app = riot.state::<App>();
            if app.settings().events.lol && app.game().as_deref() == Some(games::LOL) {
                let marks = events.poll().await;
                app.mark(&marks);
            }
        }
    });
}

fn main() {
    let builder = tauri::Builder::default()
        // Must be the first plugin: a second launch only brings the running window forward.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if args.iter().any(|arg| arg == BIG) {
                big::open_soon(app);
            } else {
                tray::show_main(app);
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![HIDDEN]),
        ))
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
            app::describe_device,
            app::forget_device,
            app::open_bluetooth_settings,
            app::set_look,
            app::list_themes,
            app::create_theme,
            app::open_themes,
            app::copy_obs_link,
            app::change_port,
            app::set_phone,
            app::renew_phone_link,
            app::copy_phone_link,
            big::open_big,
            big::close_big,
            big::resize_big,
            app::show_overlay,
            app::edit_overlay,
            #[cfg(target_os = "macos")]
            app::grab_overlay,
            app::resize_overlay,
            app::send_overlay,
            app::scale_overlay,
            app::share_look,
            app::set_max_hr,
            app::set_recording,
            app::set_effects,
            app::start_challenge,
            app::stop_challenge,
            app::forget_score,
            app::set_vrchat,
            app::set_discord,
            app::set_twitch,
            app::open_twitch,
            app::add_game,
            app::remove_game,
            app::list_programs,
            app::set_lol_events,
            app::set_game_events,
            app::save_picture,
            app::list_sessions,
            app::get_session,
            app::delete_session,
            app::delete_sessions,
            app::export_session,
            app::pause_hotkeys,
            app::set_hotkeys,
            app::set_language,
            app::set_appearance,
            app::set_accent,
            app::set_close_to_tray,
            app::set_onboarded,
            app::set_autostart,
            app::set_check_updates,
            app::open_link,
            app::log_error,
            app::save_log,
        ])
        .setup(|tauri_app| {
            let handle = tauri_app.handle();
            // The override keeps automated runs away from the user's real settings.
            let dir = match std::env::var_os("HEARTDECK_CONFIG_DIR") {
                Some(dir) => PathBuf::from(dir),
                None => handle.path().app_config_dir()?,
            };
            LogFile::new(&dir).install();
            log::info!(
                "HeartDeck {} on {} {}",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            // Games send several messages a second, and an old one is worth nothing.
            let (messages, incoming) = mpsc::channel(16);
            let state = App::new(&dir, messages);
            let settings = state.settings();
            let heart = state.engine().subscribe();
            let search = state.engine().subscribe_search();
            let server = state.subscribe_server();
            let phone = state.subscribe_phone();
            let views = state.subscribe_views();
            let show = state.director().subscribe();
            let twitch = state.subscribe_twitch();
            tauri_app.manage(state);

            app::apply_appearance(handle, settings.appearance);
            overlay::create(handle, &settings.overlay)?;

            tray::create(handle)?;
            hotkeys::apply(handle);
            let app = handle.state::<App>();
            app.set_autostart(handle.autolaunch().is_enabled().unwrap_or(false));
            #[cfg(windows)]
            watch_for_exclusive_games(handle);
            // Started together with the system, HeartDeck does not get in the way.
            if !(tray::AVAILABLE && std::env::args().any(|arg| arg == HIDDEN)) {
                tray::show_main(handle);
            }

            handle.state::<App>().engine().set_source(settings.source);
            handle.state::<App>().start_server(settings.port, None);
            forward(handle, "heart", heart, {
                let last = Mutex::new(Status::Idle);
                move |handle, state| {
                    let app = handle.state::<App>();
                    app.record(state);
                    app.step();
                    let mut last = last.lock().unwrap();
                    if *last != state.status {
                        log::info!("sensor: {:?}, was {last:?}", state.status);
                        *last = state.status;
                    }
                }
            });
            forward(handle, "search", search, |_, _| {});
            forward(handle, "views", views, |_, _| {});
            forward(handle, "show", show, |_, _| {});
            forward(handle, "twitch", twitch, |handle, status| {
                handle.state::<App>().after_twitch(handle, status)
            });
            handle.state::<App>().apply_links();
            follow_games(handle, incoming);
            forward(handle, "phone", phone, |handle, status| {
                handle.state::<App>().keep_phone_port(handle, status)
            });
            handle.state::<App>().apply_phone();
            if std::env::args().any(|arg| arg == BIG) {
                big::open_soon(handle);
            }
            forward(handle, "server", server, |handle, status| {
                handle.state::<App>().keep_port(handle, status)
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            let handle = window.app_handle();
            if window.label() == big::LABEL {
                match event {
                    WindowEvent::CloseRequested { .. } => big::closing(handle),
                    WindowEvent::Focused(focused) => big::focused(handle, *focused),
                    WindowEvent::Destroyed => big::closed(handle),
                    _ => {}
                }
            }
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. }
                    if tray::AVAILABLE && handle.state::<App>().settings().close_to_tray =>
                {
                    api.prevent_close();
                    let _ = window.hide();
                    handle.state::<App>().set_main_open(handle, false);
                }
                // The overlay has no close button of its own, so it must not outlive the main window.
                WindowEvent::Destroyed => handle.exit(0),
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to start HeartDeck")
        .run(|handle, event| match event {
            RunEvent::ExitRequested { .. } => {
                handle.state::<App>().save_geometry(handle);
                handle.state::<App>().recorder().finish();
            }
            // A click on the icon in the Dock.
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => tray::show_main(handle),
            _ => {}
        });
}
