//! The welcome window: a short tour shown on the very first start, and again from the tray menu
//! or the `welcome` command. Closing it, in any way, marks the tour as seen.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::state::Store;

pub const LABEL: &str = "welcome";

/// Open the welcome window, or bring it to the front if it is open.
pub fn open(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    // Built on its own thread, like the settings window: from a synchronous command WebView2 on
    // Windows creates the window but never loads the page.
    let app = app.clone();
    std::thread::spawn(move || {
        let built = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("index.html".into()))
            .title("Welcome to KeyDeck")
            .inner_size(560.0, 560.0)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .theme(Some(tauri::Theme::Dark))
            .center()
            .build();
        if let Err(err) = built {
            log::warn!("could not open the welcome window: {err}");
        }
    });
}

/// Show the welcome window if it was never closed before.
pub fn open_on_first_start(app: &AppHandle) {
    if app.try_state::<Store>().is_some_and(|store| !store.welcomed()) {
        open(app);
    }
}

/// The window is gone: do not show it at startup again.
pub fn closed(app: &AppHandle) {
    if let Some(store) = app.try_state::<Store>() {
        store.set_welcomed();
    }
}

#[tauri::command]
pub fn close_welcome(window: WebviewWindow) {
    let _ = window.close();
}
