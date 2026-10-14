mod plugins;
mod toast;
mod tray;

use plugins::{Registry, SearchHit, Status};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, State, WebviewWindow, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use toast::{Kind, Toast, ToastState};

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

/// Show the launcher (from the tray or a second launch of the app).
pub(crate) fn open_launcher(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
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
    app: AppHandle,
    window: WebviewWindow,
    registry: State<'_, Registry>,
    trigger: String,
    query: String,
) {
    hide_launcher(&window);
    match registry.resolve(&trigger, &query) {
        Some((plugin, args)) => {
            registry.run(plugin, args, move |report| {
                let toast = match (report.success, report.message) {
                    (true, Some(body)) => Toast { kind: Kind::Success, title: report.title, body },
                    (false, body) => Toast {
                        kind: Kind::Error,
                        title: format!("{} failed", report.title),
                        body: body.unwrap_or_default(),
                    },
                    // Nothing to say: the plugin did its job quietly.
                    (true, None) => return,
                };
                toast::show(&app, toast);
            });
        }
        None => log::warn!("unknown command: {trigger}"),
    }
}

#[tauri::command]
fn hide(window: WebviewWindow) {
    hide_launcher(&window);
}

/// Register the global hotkey and tell the user (tray, toast, log) if that is not possible,
/// usually because another program already owns it.
fn register_hotkey(app: &AppHandle, shortcut: Shortcut, label: &str) {
    match app.global_shortcut().register(shortcut) {
        Ok(()) => {
            log::info!("registered global hotkey {label}");
            tray::set_hotkey_text(app, &format!("Hotkey: {label}"));
        }
        Err(err) => {
            log::error!("could not register global hotkey {label}: {err}");
            tray::set_hotkey_text(app, &format!("Hotkey {label} unavailable (in use by another app)"));
            toast::show(
                app,
                Toast {
                    kind: Kind::Warning,
                    title: format!("{label} hotkey unavailable"),
                    body: format!(
                        "Another program is using {label}, so KeyDeck cannot open with it.                          Use the tray icon to open KeyDeck, or close the other program and restart KeyDeck. ({err})"
                    ),
                },
            );
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let toggle_shortcut = Shortcut::new(Some(Modifiers::ALT), Code::Space);

    tauri::Builder::default()
        // Must be the first plugin: a second launch focuses the running instance and exits.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| open_launcher(app)))
        .plugin(tauri_plugin_log::Builder::new().level(log::LevelFilter::Info).build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    // The handler fires on both press and release; only act on press.
                    if shortcut == &toggle_shortcut && event.state() == ShortcutState::Pressed {
                        toggle_launcher(app);
                    }
                })
                .build(),
        )
        .setup(move |app| {
            let registry = Registry::new(plugins::default_plugins_dir());
            registry.init();
            app.manage(registry);
            app.manage(ToastState::new());

            let handle = app.handle();
            toast::create_window(handle)?;
            tray::build(handle, "Alt+Space")?;
            register_hotkey(handle, toggle_shortcut, "Alt+Space");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            search,
            get_status,
            run_command,
            hide,
            toast::get_toast,
            toast::dismiss_toast,
            toast::resize_toast,
            toast::copy_text
        ])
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
