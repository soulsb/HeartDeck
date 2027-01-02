//! The transparent window above the game.

use heartdeck_core::settings::{Corner, Overlay, MIN_SIZE};
use tauri::{
    utils::config::BackgroundThrottlingPolicy, AppHandle, LogicalSize, Manager, Monitor,
    PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

const LABEL: &str = "overlay";
const MARGIN: i32 = 48;

pub fn create(handle: &AppHandle, settings: &Overlay) -> tauri::Result<()> {
    #[cfg_attr(target_os = "linux", allow(unused_variables))]
    let window =
        WebviewWindowBuilder::new(handle, LABEL, WebviewUrl::App("overlay/index.html".into()))
            .title("HeartDeck overlay")
            .inner_size(settings.size.0, settings.size.1)
            .transparent(true)
            .decorations(false)
            .shadow(false)
            // GTK ignores size changes of a fixed-size window; elsewhere the page has its own grip.
            .resizable(cfg!(target_os = "linux"))
            .always_on_top(true)
            .skip_taskbar(true)
            // Clicking the overlay in the edit mode must not take the keyboard from the game.
            .focusable(false)
            .focused(false)
            .accept_first_mouse(true)
            // The page is in the background by definition; it still has to keep up.
            .background_throttling(BackgroundThrottlingPolicy::Disabled)
            .visible(false)
            .build()?;
    #[cfg(target_os = "macos")]
    macos::become_panel(&window)?;
    // On Linux this may only be called for a window that has been shown; `set_visible` repeats it.
    #[cfg(not(target_os = "linux"))]
    window.set_ignore_cursor_events(true)?;
    place(handle, settings);
    if settings.visible {
        set_visible(handle, true);
    }
    Ok(())
}

fn window(handle: &AppHandle) -> Option<WebviewWindow> {
    handle.get_webview_window(LABEL)
}

/// Moves the window to the saved place, or to the corner of the main screen if there is no
/// saved place or its screen is gone.
pub fn place(handle: &AppHandle, settings: &Overlay) {
    let Some(window) = window(handle) else { return };
    let _ = window.set_size(LogicalSize::new(settings.size.0, settings.size.1));
    let position = settings
        .position
        .filter(|p| on_any_screen(*p, &screens(&window)))
        .or_else(|| {
            let primary = Screen::from(&window.primary_monitor().ok().flatten()?);
            let corner = settings.corner.unwrap_or(Corner::TopLeft);
            Some(primary.corner(corner, settings.size))
        })
        .unwrap_or((MARGIN, MARGIN));
    let _ = window.set_position(PhysicalPosition::new(position.0, position.1));
}

/// In physical pixels.
struct Screen {
    origin: (i32, i32),
    size: (i32, i32),
    scale: f64,
}

impl From<&Monitor> for Screen {
    fn from(m: &Monitor) -> Self {
        Self {
            origin: (m.position().x, m.position().y),
            size: (m.size().width as i32, m.size().height as i32),
            scale: m.scale_factor(),
        }
    }
}

impl Screen {
    fn physical(&self, size: (f64, f64)) -> (i32, i32) {
        (
            (size.0 * self.scale).round() as i32,
            (size.1 * self.scale).round() as i32,
        )
    }

    /// Where a window of the given logical size stands in the corner.
    fn corner(&self, corner: Corner, size: (f64, f64)) -> (i32, i32) {
        let size = self.physical(size);
        let right = matches!(corner, Corner::TopRight | Corner::BottomRight);
        let bottom = matches!(corner, Corner::BottomLeft | Corner::BottomRight);
        let along = |far: bool, origin: i32, screen: i32, window: i32| {
            if far {
                origin + screen - window - MARGIN
            } else {
                origin + MARGIN
            }
        };
        (
            along(right, self.origin.0, self.size.0, size.0),
            along(bottom, self.origin.1, self.size.1, size.1),
        )
    }

    /// Where the window moves when its size changes: the edge nearer to the side of the screen stays.
    fn scaled(&self, position: (i32, i32), old: (f64, f64), new: (f64, f64)) -> (i32, i32) {
        let (old, new) = (self.physical(old), self.physical(new));
        let along = |at: i32, origin: i32, screen: i32, old: i32, new: i32| {
            if at + old / 2 > origin + screen / 2 {
                at + old - new
            } else {
                at
            }
        };
        (
            along(position.0, self.origin.0, self.size.0, old.0, new.0),
            along(position.1, self.origin.1, self.size.1, old.1, new.1),
        )
    }
}

fn screens(window: &WebviewWindow) -> Vec<Screen> {
    let monitors = window.available_monitors().unwrap_or_default();
    monitors.iter().map(Screen::from).collect()
}

/// The screen with the overlay on it, or the main one.
fn screen(window: &WebviewWindow) -> Option<Screen> {
    let monitor = window.current_monitor().ok().flatten();
    let monitor = monitor.or_else(|| window.primary_monitor().ok().flatten())?;
    Some(Screen::from(&monitor))
}

pub fn corner_position(handle: &AppHandle, corner: Corner, size: (f64, f64)) -> Option<(i32, i32)> {
    Some(screen(&window(handle)?)?.corner(corner, size))
}

/// `None` leaves the choice to `place`.
pub fn scaled_position(
    handle: &AppHandle,
    settings: &Overlay,
    size: (f64, f64),
) -> Option<(i32, i32)> {
    let screen = screen(&window(handle)?)?;
    Some(screen.scaled(settings.position?, settings.size, size))
}

/// The corner alone is not enough: a window hanging off the edge by a few pixels is
/// fine, one whose grabbable part is off every screen is lost.
fn on_any_screen(position: (i32, i32), screens: &[Screen]) -> bool {
    const GRAB: i32 = 40;
    let point = (position.0 + GRAB, position.1 + GRAB / 2);
    screens.iter().any(|s| {
        (s.origin.0..s.origin.0 + s.size.0).contains(&point.0)
            && (s.origin.1..s.origin.1 + s.size.1).contains(&point.1)
    })
}

pub fn geometry(handle: &AppHandle) -> Option<((i32, i32), (f64, f64))> {
    let window = window(handle)?;
    let position = window.outer_position().ok()?;
    let size = window
        .inner_size()
        .ok()?
        .to_logical::<f64>(window.scale_factor().ok()?);
    Some(((position.x, position.y), (size.width, size.height)))
}

pub fn resize(handle: &AppHandle, size: (f64, f64)) {
    if let Some(window) = window(handle) {
        let _ = window.set_size(LogicalSize::new(
            size.0.max(MIN_SIZE.0),
            size.1.max(MIN_SIZE.1),
        ));
    }
}

#[cfg(target_os = "macos")]
pub use macos::follow_pointer;

/// Outside the edit mode every click goes to whatever is under the overlay.
pub fn set_editing(handle: &AppHandle, editing: bool) {
    if let Some(window) = window(handle) {
        let _ = window.set_ignore_cursor_events(!editing);
    }
}

pub fn set_visible(handle: &AppHandle, visible: bool) {
    #[cfg(target_os = "macos")]
    macos::set_visible(handle, visible);
    #[cfg(not(target_os = "macos"))]
    if let Some(window) = window(handle) {
        if visible {
            let _ = window.show();
            #[cfg(target_os = "linux")]
            let _ = window.set_ignore_cursor_events(
                !handle
                    .try_state::<crate::app::App>()
                    .is_some_and(|a| a.editing()),
            );
        } else {
            let _ = window.hide();
        }
    }
}

/// An ordinary window is never drawn above another program's full screen space.
/// A non-activating panel is.
#[cfg(target_os = "macos")]
mod macos {
    use std::{thread, time::Duration};

    use tauri::{AppHandle, LogicalPosition, WebviewWindow};
    use tauri_nspanel::{
        tauri_panel, CollectionBehavior, ManagerExt, PanelLevel, StyleMask, WebviewWindowExt,
    };

    tauri_panel! {
        panel!(OverlayPanel {
            config: {
                can_become_key_window: false,
                can_become_main_window: false,
                is_floating_panel: true
            }
        })
    }

    pub fn become_panel(window: &WebviewWindow) -> tauri::Result<()> {
        let panel = window.to_panel::<OverlayPanel>()?;
        panel.set_level(PanelLevel::ScreenSaver.value());
        if let Err(error) = panel.add_style_mask(StyleMask::empty().nonactivating_panel().into()) {
            log::warn!("the overlay may take focus: {error:?}");
        }
        panel.set_collection_behavior(
            CollectionBehavior::new()
                .can_join_all_spaces()
                .full_screen_auxiliary()
                .stationary()
                .ignores_cycle()
                .into(),
        );
        panel.set_hides_on_deactivate(false);
        Ok(())
    }

    /// The page of a panel that is not the active window does not get reliable pointer moves,
    /// and a system drag started from it jumps. The pointer itself is always right.
    pub fn follow_pointer(handle: AppHandle, corner: bool) {
        let Some((position, size)) = super::geometry(&handle) else {
            return;
        };
        let Some(window) = super::window(&handle) else {
            return;
        };
        let scale = window.scale_factor().unwrap_or(1.0);
        let origin = (f64::from(position.0) / scale, f64::from(position.1) / scale);
        let start = NSEvent::mouseLocation();
        thread::spawn(move || {
            loop {
                // Asked before the move, or the way since the last one is lost at the release.
                let pressed = NSEvent::pressedMouseButtons() & 1 != 0;
                let now = NSEvent::mouseLocation();
                // The vertical axis of macOS points up.
                let (dx, dy) = (now.x - start.x, start.y - now.y);
                if corner {
                    super::resize(&handle, (size.0 + dx, size.1 + dy));
                } else {
                    let _ = window.set_position(LogicalPosition::new(origin.0 + dx, origin.1 + dy));
                }
                if !pressed {
                    break;
                }
                thread::sleep(Duration::from_millis(8));
            }
        });
    }

    pub fn set_visible(handle: &AppHandle, visible: bool) {
        let main = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            if let Ok(panel) = main.get_webview_panel(super::LABEL) {
                if visible {
                    panel.order_front_regardless();
                } else {
                    panel.hide();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_on_a_missing_screen_is_not_restored() {
        let laptop = Screen {
            origin: (0, 0),
            size: (1920, 1080),
            scale: 1.0,
        };
        let left = Screen {
            origin: (-2560, 0),
            size: (2560, 1440),
            scale: 1.0,
        };
        assert!(on_any_screen((-2000, 100), &[left, laptop]));
        let laptop = [Screen {
            origin: (0, 0),
            size: (1920, 1080),
            scale: 1.0,
        }];
        assert!(!on_any_screen((-2000, 100), &laptop));
        assert!(on_any_screen((-10, -10), &laptop));
        assert!(!on_any_screen((1900, 100), &laptop));
        assert!(!on_any_screen((0, 0), &[]));
    }

    #[test]
    fn corners_keep_the_same_distance_and_survive_another_size() {
        let screen = Screen {
            origin: (100, 0),
            size: (2880, 1800),
            scale: 2.0,
        };
        let (small, large) = ((220.0, 88.0), (440.0, 176.0));
        for corner in [
            Corner::TopLeft,
            Corner::TopRight,
            Corner::BottomLeft,
            Corner::BottomRight,
        ] {
            let at = screen.corner(corner, small);
            assert_eq!(
                screen.scaled(at, small, large),
                screen.corner(corner, large)
            );
        }
        assert_eq!(screen.corner(Corner::TopLeft, small), (148, 48));
        assert_eq!(
            screen.corner(Corner::BottomRight, small),
            (100 + 2880 - 440 - 48, 1800 - 176 - 48)
        );
    }
}
