mod plugins;

use plugins::{Registry, SearchHit, Status};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, State, WebviewWindow, WindowEvent};
use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut, ShortcutState};

/// Emitted after the window is shown, so the frontend can focus its input.
const SHOWN_EVENT: &str = "keydeck://shown";
/// Emitted after the window is hidden, so the frontend can clear its state.
const HIDDEN_EVENT: &str = "keydeck://hidden";
/// Emitted when the plugins folder changed and the registry was reloaded.
const PLUGINS_CHANGED_EVENT: &str = "keydeck://plugins-changed";

/// Compact (search bar only) window size. Keep in sync with tauri.conf.json.
const WIDTH: f64 = 560.0;
const COMPACT_HEIGHT: f64 = 128.0;

fn toggle_launcher(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };

    if window.is_visible().unwrap_or(false) {
        hide_launcher(&window);
    } else {
        show_launcher(&window);
    }
}

fn show_launcher(window: &WebviewWindow) {
    let _ = window.center();
    let _ = window.show();
    let _ = window.set_focus();
    // Webview focus can lag behind native window focus; tell React to focus the <input>.
    let _ = window.emit(SHOWN_EVENT, ());
    refresh_plugins(window.app_handle());
}

/// Hide the window and collapse it back to the compact size, so the next show is centered
/// correctly regardless of how tall the result list was.
fn hide_launcher(window: &WebviewWindow) {
    let _ = window.hide();
    let _ = window.set_size(LogicalSize::new(WIDTH, COMPACT_HEIGHT));
    let _ = window.emit(HIDDEN_EVENT, ());
}

/// Pick up new or edited plugins every time the launcher opens. Runs on a worker thread, so
/// showing the window is never delayed; the frontend re-searches when the change event arrives.
fn refresh_plugins(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let changed = app.try_state::<Registry>().is_some_and(|registry| registry.reload_if_changed());
        if changed {
            let _ = app.emit(PLUGINS_CHANGED_EVENT, ());
        }
    });
}

#[tauri::command]
fn search(registry: State<'_, Registry>, query: String) -> Vec<SearchHit> {
    registry.search(&query)
}

#[tauri::command]
fn get_status(registry: State<'_, Registry>) -> Status {
    registry.status()
}

/// Close the launcher immediately, then run the command in the background. `query` is the full
/// text from the input, so the plugin receives the arguments typed after its trigger.
#[tauri::command]
fn run_command(
    window: WebviewWindow,
    registry: State<'_, Registry>,
    trigger: String,
    query: String,
) {
    hide_launcher(&window);
    match registry.resolve(&trigger, &query) {
        Some((plugin, args)) => {
            registry.run(plugin, args);
        }
        None => log::warn!("unknown command: {trigger}"),
    }
}

#[tauri::command]
fn hide(window: WebviewWindow) {
    hide_launcher(&window);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let toggle_shortcut = Shortcut::new(Some(Modifiers::ALT), Code::Space);

    tauri::Builder::default()
        .plugin(tauri_plugin_log::Builder::new().level(log::LevelFilter::Info).build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_shortcut(toggle_shortcut)
                .expect("failed to register Alt+Space")
                .with_handler(move |app, shortcut, event| {
                    // The handler fires on both press and release; only act on press.
                    if shortcut == &toggle_shortcut && event.state() == ShortcutState::Pressed {
                        toggle_launcher(app);
                    }
                })
                .build(),
        )
        .setup(|app| {
            let registry = Registry::new(plugins::default_plugins_dir());
            registry.init();
            app.manage(registry);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![search, get_status, run_command, hide])
        .on_window_event(|window, event| {
            // Auto-hide when the user clicks away.
            if window.label() == "main" {
                if let WindowEvent::Focused(false) = event {
                    if let Some(main) = window.app_handle().get_webview_window("main") {
                        hide_launcher(&main);
                    }
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running KeyDeck");
}
