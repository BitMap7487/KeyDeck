//! Small notification window in the bottom-right corner (near the tray). It shows what a plugin
//! returned or why it failed, and can copy the text. Up to three notifications are stacked, the
//! newest at the bottom; a fourth pushes the oldest one out. The window never takes focus, so it
//! does not interrupt whatever you were typing.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use tauri_plugin_clipboard_manager::ClipboardExt;

pub const LABEL: &str = "toast";
/// Emitted to the toast window with the whole stack (`Vec<Entry>`) whenever it changes.
const TOASTS_EVENT: &str = "keydeck://toasts";

/// Width of the notification window.
const WIDTH: f64 = 380.0;
const DEFAULT_HEIGHT: f64 = 96.0;
/// Gap to the screen edges, in logical pixels.
const MARGIN: f64 = 12.0;
/// The most notifications shown at once.
pub const MAX_VISIBLE: usize = 3;
/// Tallest the window can get: three cards with long text.
const MAX_HEIGHT: f64 = 800.0;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Success,
    Error,
    Warning,
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub kind: Kind,
    pub title: String,
    pub body: String,
}

/// A notification on screen. The id lets the page time and dismiss each one on its own.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Entry {
    pub id: u64,
    pub kind: Kind,
    pub title: String,
    pub body: String,
}

/// The notifications currently shown, oldest first.
#[derive(Default)]
struct Stack {
    next_id: u64,
    items: Vec<Entry>,
}

impl Stack {
    /// Add a notification at the bottom. Beyond `MAX_VISIBLE`, the oldest ones are dropped.
    fn push(&mut self, toast: Toast) {
        self.next_id += 1;
        self.items.push(Entry {
            id: self.next_id,
            kind: toast.kind,
            title: toast.title,
            body: toast.body,
        });
        if self.items.len() > MAX_VISIBLE {
            let excess = self.items.len() - MAX_VISIBLE;
            self.items.drain(..excess);
        }
    }

    fn remove(&mut self, id: u64) {
        self.items.retain(|e| e.id != id);
    }
}

/// The stack plus the window height the page last asked for. The page asks for the stack on
/// startup, so a notification sent before it finished loading is not lost.
pub struct ToastState {
    stack: Mutex<Stack>,
    height: Mutex<f64>,
}

impl ToastState {
    pub fn new() -> Self {
        ToastState { stack: Mutex::new(Stack::default()), height: Mutex::new(DEFAULT_HEIGHT) }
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

/// Show a notification below the ones already on screen. Safe to call from any thread.
pub fn show(app: &AppHandle, toast: Toast) {
    let Some(state) = app.try_state::<ToastState>() else { return };
    let items = {
        let mut stack = state.stack.lock().unwrap();
        stack.push(toast);
        stack.items.clone()
    };

    let Some(window) = app.get_webview_window(LABEL) else { return };
    let _ = window.emit(TOASTS_EVENT, items);
    place(&window, *state.height.lock().unwrap());
    let _ = window.show();
}

/// Size the window to `height` and anchor it to the bottom-right of the primary work area
/// (the part of the screen not covered by the taskbar), so the stack grows upward.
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
pub fn get_toasts(state: tauri::State<'_, ToastState>) -> Vec<Entry> {
    state.stack.lock().unwrap().items.clone()
}

/// Remove one notification (it timed out or was closed). The window hides when none are left.
#[tauri::command]
pub fn dismiss_toast(app: AppHandle, state: tauri::State<'_, ToastState>, id: u64) {
    let items = {
        let mut stack = state.stack.lock().unwrap();
        stack.remove(id);
        stack.items.clone()
    };
    let Some(window) = app.get_webview_window(LABEL) else { return };
    if items.is_empty() {
        let _ = window.hide();
    } else {
        let _ = window.emit(TOASTS_EVENT, items);
    }
}

/// Called by the page whenever the stack changes height, so the window hugs the content.
#[tauri::command]
pub fn resize_toast(app: AppHandle, state: tauri::State<'_, ToastState>, height: f64) {
    let height = height.clamp(40.0, MAX_HEIGHT);
    *state.height.lock().unwrap() = height;
    if let Some(window) = app.get_webview_window(LABEL) {
        place(&window, height);
    }
}

#[tauri::command]
pub fn copy_text(app: AppHandle, text: String) -> Result<(), String> {
    app.clipboard().write_text(text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toast(title: &str) -> Toast {
        Toast { kind: Kind::Success, title: title.into(), body: String::new() }
    }

    fn titles(stack: &Stack) -> Vec<&str> {
        stack.items.iter().map(|e| e.title.as_str()).collect()
    }

    #[test]
    fn new_notifications_stack_below_the_old_ones() {
        let mut stack = Stack::default();
        stack.push(toast("message1"));
        stack.push(toast("message2"));
        stack.push(toast("message3"));
        assert_eq!(titles(&stack), ["message1", "message2", "message3"]);
    }

    #[test]
    fn a_fourth_notification_pushes_the_oldest_out() {
        let mut stack = Stack::default();
        for n in 1..=4 {
            stack.push(toast(&format!("message{n}")));
        }
        assert_eq!(titles(&stack), ["message2", "message3", "message4"]);
        stack.push(toast("message5"));
        assert_eq!(titles(&stack), ["message3", "message4", "message5"]);
    }

    #[test]
    fn dismissing_removes_only_that_one_and_ids_are_never_reused() {
        let mut stack = Stack::default();
        stack.push(toast("a"));
        stack.push(toast("b"));
        let first = stack.items[0].id;
        stack.remove(first);
        assert_eq!(titles(&stack), ["b"]);
        stack.remove(first);
        assert_eq!(titles(&stack), ["b"], "removing twice is harmless");
        stack.push(toast("c"));
        assert_ne!(stack.items[1].id, first);
    }
}
