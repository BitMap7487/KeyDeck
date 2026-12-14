//! The small panel that opens above the tray icon on a left click: the quick switches, and links
//! into the settings window. It hides when you click elsewhere, like the launcher.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

pub const LABEL: &str = "panel";
const WIDTH: f64 = 380.0;
const DEFAULT_HEIGHT: f64 = 480.0;
/// Gap to the taskbar and the screen edge, in logical pixels.
const MARGIN: f64 = 12.0;

/// When the panel last hid because you clicked away. Clicking the tray icon to close it does
/// that first, so a click right after must not open it again.
static HIDDEN_AT: Mutex<Option<Instant>> = Mutex::new(None);

/// Hide the panel because it lost focus.
pub fn hide_on_blur(window: &WebviewWindow) {
    if window.is_visible().unwrap_or(false) {
        *HIDDEN_AT.lock().unwrap() = Some(Instant::now());
        let _ = window.hide();
    }
}

/// Create the (hidden) panel up front, so it opens instantly.
pub fn create_window(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("KeyDeck")
        .inner_size(WIDTH, DEFAULT_HEIGHT)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .resizable(false)
        .skip_taskbar(true)
        .shadow(false)
        .visible(false)
        .build()?;
    Ok(())
}

/// Show the panel in the corner of the screen the tray icon is on, or hide it if it is open.
pub fn toggle(app: &AppHandle, x: f64, y: f64) {
    let Some(window) = app.get_webview_window(LABEL) else { return };
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        return;
    }
    if HIDDEN_AT.lock().unwrap().is_some_and(|at| at.elapsed() < Duration::from_millis(400)) {
        return;
    }
    place(&window, Some((x, y)));
    let _ = window.show();
    let _ = window.set_focus();
    // Tell the page to read the settings again; config.json may have changed meanwhile.
    let _ = app.emit_to(LABEL, crate::settings::CHANGED_EVENT, "tray");
}

/// Put the panel in the bottom-right corner of the work area (above the taskbar) of the monitor
/// that has the given point, or of the monitor it is on now.
fn place(window: &WebviewWindow, point: Option<(f64, f64)>) {
    let monitor = match point {
        Some((x, y)) => window.monitor_from_point(x, y).ok().flatten(),
        None => window.current_monitor().ok().flatten(),
    };
    let Some(monitor) = monitor.or_else(|| window.primary_monitor().ok().flatten()) else { return };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let size = window.inner_size().map(|s| (s.width as i32, s.height as i32)).unwrap_or_default();
    let margin = (MARGIN * scale).round() as i32;
    let x = area.position.x + area.size.width as i32 - size.0 - margin;
    let y = area.position.y + area.size.height as i32 - size.1 - margin;
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

/// The page measured itself: fit the window to it and keep it in the corner.
#[tauri::command]
pub fn resize_panel(window: WebviewWindow, height: f64) {
    let _ = window.set_size(LogicalSize::new(WIDTH, height.clamp(120.0, 900.0)));
    place(&window, None);
}

#[tauri::command]
pub fn hide_panel(window: WebviewWindow) {
    let _ = window.hide();
}

/// What the panel's buttons do. The panel closes first.
#[tauri::command]
pub fn panel_action(app: AppHandle, window: WebviewWindow, action: String) {
    let _ = window.hide();
    match action.as_str() {
        "launcher" => crate::open_launcher(&app),
        "update" => crate::updates::check(&app, true),
        "plugins-folder" => crate::tray::open_plugins_folder(&app),
        "logs" => crate::tray::open_logs(&app),
        "quit" => crate::tray::quit_app(&app),
        other => crate::settings::open(&app, other),
    }
}
