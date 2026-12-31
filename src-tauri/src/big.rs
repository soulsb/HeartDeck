//! The window with the big screen for a workout: the pulse and the color of its zone, seen from
//! across the room. Phones show the same page, see `heartdeck_core::phone`.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{
    utils::config::BackgroundThrottlingPolicy, AppHandle, Manager, Webview, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder,
};

use crate::app::App;

pub const LABEL: &str = "big";

static FULL: AtomicBool = AtomicBool::new(false);

/// Keeps the screen of the Mac on. On Windows the page can do that itself.
#[cfg(target_os = "macos")]
struct Awake(std::process::Child);

#[cfg(target_os = "macos")]
impl Drop for Awake {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(target_os = "macos")]
static AWAKE: std::sync::Mutex<Option<Awake>> = std::sync::Mutex::new(None);

#[cfg(target_os = "macos")]
fn keep_awake() {
    // Ends together with HeartDeck even if that crashes.
    let child = std::process::Command::new("/usr/bin/caffeinate")
        .args(["-d", "-w", &std::process::id().to_string()])
        .spawn();
    match child {
        Ok(child) => *AWAKE.lock().unwrap() = Some(Awake(child)),
        Err(error) => log::warn!("the screen may go dark: {error}"),
    }
}

/// Not to be called on the window thread: on Windows a new web view waits for it.
fn open(handle: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = handle.get_webview_window(LABEL) {
        window.unminimize()?;
        return window.set_focus();
    }
    // Before the page asks for the state, so that no change after that is missed.
    handle.state::<App>().set_big_open(true);
    let window = WebviewWindowBuilder::new(handle, LABEL, WebviewUrl::App("big.html".into()))
        .title("HeartDeck")
        .inner_size(960.0, 600.0)
        .min_inner_size(240.0, 180.0)
        .background_color(tauri::window::Color(16, 19, 26, 255))
        .background_throttling(BackgroundThrottlingPolicy::Disabled)
        .build();
    match window {
        Ok(window) => {
            #[cfg(target_os = "macos")]
            keep_awake();
            fill(&window, true)?;
            window.set_focus()
        }
        Err(error) => {
            handle.state::<App>().set_big_open(false);
            Err(error)
        }
    }
}

/// Covers the screen the window is on, or gives it back.
///
/// Not the full screen of macOS with a space of its own: opened that way at the start of the
/// program, the page had the menu bar and the Dock above it.
fn fill(window: &WebviewWindow, full: bool) -> tauri::Result<()> {
    window.set_simple_fullscreen(full)?;
    FULL.store(full, Ordering::Relaxed);
    // The change takes the keyboard away from the page, and Esc would do nothing.
    AsRef::<Webview>::as_ref(window).set_focus()
}

/// For callers on the window thread.
pub fn open_soon(handle: &AppHandle) {
    let handle = handle.clone();
    std::thread::spawn(move || {
        if let Err(error) = open(&handle) {
            log::error!("the big screen did not open: {error}");
        }
    });
}

/// Before the window goes. Otherwise the menu bar and the Dock of the Mac would stay hidden.
pub fn closing(handle: &AppHandle) {
    if let Some(window) = handle.get_webview_window(LABEL) {
        if cfg!(target_os = "macos") && FULL.load(Ordering::Relaxed) {
            let _ = fill(&window, false);
        }
    }
}

pub fn closed(handle: &AppHandle) {
    handle.state::<App>().set_big_open(false);
    #[cfg(target_os = "macos")]
    drop(AWAKE.lock().unwrap().take());
}

#[tauri::command(async)]
pub fn open_big(handle: AppHandle) -> Result<(), String> {
    open(&handle).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn close_big(handle: AppHandle) {
    if let Some(window) = handle.get_webview_window(LABEL) {
        let _ = window.close();
    }
}

/// Fills the screen or becomes an ordinary window that can be moved to another screen.
#[tauri::command]
pub fn resize_big(window: WebviewWindow) {
    if window.label() == LABEL {
        let _ = fill(&window, !FULL.load(Ordering::Relaxed));
    }
}
