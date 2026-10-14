//! Small notification window in the bottom-right corner (near the tray). It shows what a plugin
//! returned or why it failed, and can copy the text. The window never takes focus, so it does not
//! interrupt whatever you were typing.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use tauri_plugin_clipboard_manager::ClipboardExt;

pub const LABEL: &str = "toast";
/// Emitted to the toast window with a `Toast` payload.
const TOAST_EVENT: &str = "keydeck://toast";

/// Keep in sync with TOAST_WIDTH in src/Toast.tsx.
const WIDTH: f64 = 380.0;
const DEFAULT_HEIGHT: f64 = 96.0;
/// Gap to the screen edges, in logical pixels.
const MARGIN: f64 = 12.0;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Success,
    Error,
    Warning,
}

#[derive(Debug, Clone, Serialize)]
pub struct Toast {
    pub kind: Kind,
    pub title: String,
    pub body: String,
}

/// The toast currently on screen (or about to be). The frontend asks for it on startup, so a toast
/// sent before the page finished loading is not lost.
pub struct ToastState {
    current: Mutex<Option<Toast>>,
    height: Mutex<f64>,
}

impl ToastState {
    pub fn new() -> Self {
        ToastState { current: Mutex::new(None), height: Mutex::new(DEFAULT_HEIGHT) }
    }
}

/// Create the (hidden) toast window up front, so showing a toast later is instant.
pub fn create_window(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("KeyDeck notification")
        .inner_size(WIDTH, DEFAULT_HEIGHT)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .resizable(false)
        .skip_taskbar(true)
        .shadow(false)
        .visible(false)
        .focused(false)
        .focusable(false)
        .build()?;
    Ok(())
}

/// Show a notification. Safe to call from any thread.
pub fn show(app: &AppHandle, toast: Toast) {
    let Some(state) = app.try_state::<ToastState>() else { return };
    *state.current.lock().unwrap() = Some(toast.clone());

    let Some(window) = app.get_webview_window(LABEL) else { return };
    let _ = window.emit(TOAST_EVENT, toast);
    place(&window, *state.height.lock().unwrap());
    let _ = window.show();
}

pub fn hide(app: &AppHandle) {
    if let Some(state) = app.try_state::<ToastState>() {
        *state.current.lock().unwrap() = None;
    }
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
}

/// Size the window to `height` and anchor it to the bottom-right of the primary work area
/// (the part of the screen not covered by the taskbar).
fn place(window: &WebviewWindow, height: f64) {
    let _ = window.set_size(LogicalSize::new(WIDTH, height));

    let monitor = window.primary_monitor().ok().flatten().or_else(|| window.current_monitor().ok().flatten());
    let Some(monitor) = monitor else { return };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();

    let width_px = (WIDTH * scale).round() as i32;
    let height_px = (height * scale).round() as i32;
    let margin_px = (MARGIN * scale).round() as i32;
    let x = area.position.x + area.size.width as i32 - width_px - margin_px;
    let y = area.position.y + area.size.height as i32 - height_px - margin_px;
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

#[tauri::command]
pub fn get_toast(state: tauri::State<'_, ToastState>) -> Option<Toast> {
    state.current.lock().unwrap().clone()
}

#[tauri::command]
pub fn dismiss_toast(app: AppHandle) {
    hide(&app);
}

/// Called by the page whenever its card changes height, so the window hugs the content.
#[tauri::command]
pub fn resize_toast(app: AppHandle, state: tauri::State<'_, ToastState>, height: f64) {
    let height = height.clamp(40.0, 400.0);
    *state.height.lock().unwrap() = height;
    if let Some(window) = app.get_webview_window(LABEL) {
        place(&window, height);
    }
}

#[tauri::command]
pub fn copy_text(app: AppHandle, text: String) -> Result<(), String> {
    app.clipboard().write_text(text).map_err(|e| e.to_string())
}
