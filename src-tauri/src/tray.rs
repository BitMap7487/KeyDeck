//! System tray icon and menu. This is how you quit KeyDeck, open its folders, and see whether the
//! global hotkey is working.

use std::path::Path;
use std::process::Command;

use log::warn;
use tauri::menu::{CheckMenuItem, CheckMenuItemBuilder, MenuBuilder, MenuItem, MenuItemBuilder, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use tauri_plugin_autostart::ManagerExt;

use crate::plugins::Registry;
use crate::toast::{self, Kind, Toast};

const ID_OPEN: &str = "open";
const ID_PLUGINS: &str = "plugins";
const ID_CONFIG: &str = "config";
const ID_RELOAD: &str = "reload";
const ID_LOGS: &str = "logs";
const ID_AUTOSTART: &str = "autostart";
const ID_UPDATE: &str = "update";
const ID_SETTINGS: &str = "settings";
const ID_WELCOME: &str = "welcome";
const ID_QUIT: &str = "quit";

/// The disabled menu line that says whether the hotkey is registered.
pub struct HotkeyItem(MenuItem<Wry>);

/// The "Launch at login" check mark.
struct AutostartItem(CheckMenuItem<Wry>);

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItemBuilder::with_id(ID_OPEN, "Open KeyDeck").build(app)?;
    let hotkey = MenuItemBuilder::new("Hotkey: …").enabled(false).build(app)?;
    let plugins = MenuItemBuilder::with_id(ID_PLUGINS, "Open plugins folder").build(app)?;
    let settings = MenuItemBuilder::with_id(ID_SETTINGS, "Settings").build(app)?;
    let welcome = MenuItemBuilder::with_id(ID_WELCOME, "Welcome tour").build(app)?;
    let config = MenuItemBuilder::with_id(ID_CONFIG, "Open config file").build(app)?;
    let reload = MenuItemBuilder::with_id(ID_RELOAD, "Reload config").build(app)?;
    let logs = MenuItemBuilder::with_id(ID_LOGS, "View logs").build(app)?;
    let autostart = CheckMenuItemBuilder::with_id(ID_AUTOSTART, "Launch at login")
        .checked(app.autolaunch().is_enabled().unwrap_or(false))
        .build(app)?;
    let update = MenuItemBuilder::with_id(ID_UPDATE, "Check for updates").build(app)?;
    let quit = MenuItemBuilder::with_id(ID_QUIT, "Quit KeyDeck").build(app)?;

    let menu = MenuBuilder::new(app)
        .item(&open)
        .item(&hotkey)
        .item(&settings)
        .item(&welcome)
        .item(&PredefinedMenuItem::separator(app)?)
        .item(&plugins)
        .item(&logs)
        .item(&config)
        .item(&reload)
        .item(&PredefinedMenuItem::separator(app)?)
        .item(&autostart)
        .item(&update)
        .item(&quit)
        .build()?;

    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("KeyDeck")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            ID_OPEN => crate::open_launcher(app),
            ID_SETTINGS => crate::settings::open(app, "general"),
            ID_WELCOME => crate::welcome::open(app),
            ID_PLUGINS => open_plugins_folder(app),
            ID_LOGS => open_logs(app),
            ID_CONFIG => open_config(),
            ID_RELOAD => crate::reload_config(app, true),
            ID_AUTOSTART => toggle_autostart(app),
            ID_UPDATE => crate::updates::check(app, true),
            ID_QUIT => quit_app(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            // Left click opens the quick settings panel; right click shows the menu.
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                position,
                ..
            } = event
            {
                crate::panel::toggle(tray.app_handle(), position.x, position.y);
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;

    app.manage(HotkeyItem(hotkey));
    app.manage(AutostartItem(autostart));
    Ok(())
}

/// Update the hotkey line of the menu, e.g. `Alt+Space` or `Alt+Space is in use by another app`.
pub fn set_hotkey_text(app: &AppHandle, text: &str) {
    if let Some(item) = app.try_state::<HotkeyItem>() {
        let _ = item.0.set_text(text);
    }
}

pub fn open_plugins_folder(app: &AppHandle) {
    if let Some(registry) = app.try_state::<Registry>() {
        let dir = registry.dir();
        let _ = std::fs::create_dir_all(dir);
        open_folder(dir);
    }
}

pub fn open_logs(app: &AppHandle) {
    match app.path().app_log_dir() {
        Ok(dir) => {
            let _ = std::fs::create_dir_all(&dir);
            open_folder(&dir);
        }
        Err(err) => warn!("could not find the log folder: {err}"),
    }
}

/// Quit by destroying the windows first. Exiting while the webviews are still alive makes
/// WebView2 print "Failed to unregister class Chrome_WidgetWin_0" on the way out; once the last
/// window is gone the app exits by itself. The timer is only a safety net.
pub(crate) fn quit_app(app: &AppHandle) {
    for (_, window) in app.webview_windows() {
        let _ = window.destroy();
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        app.exit(0);
    });
}

/// Flip "Launch at login" in the Windows startup registry.
pub(crate) fn toggle_autostart(app: &AppHandle) {
    let enable = !app.autolaunch().is_enabled().unwrap_or(false);
    set_autostart(app, enable);
}

/// Switch "Launch at login" on or off, and make the check mark show what actually happened (the
/// menu flips it on click, even when the change fails). Returns whether it is on now.
pub(crate) fn set_autostart(app: &AppHandle, enable: bool) -> bool {
    let autolaunch = app.autolaunch();
    let result = if enable { autolaunch.enable() } else { autolaunch.disable() };
    if let Err(err) = &result {
        warn!("could not change launch at login: {err}");
        toast::show(
            app,
            Toast {
                kind: Kind::Error,
                title: "Could not change launch at login".into(),
                body: err.to_string(),
            },
        );
    }
    let enabled = autolaunch.is_enabled().unwrap_or(false);
    if let Some(item) = app.try_state::<AutostartItem>() {
        let _ = item.0.set_checked(enabled);
    }
    enabled
}

/// Open config.json in Notepad (it is created at startup, so it always exists).
pub(crate) fn open_config() {
    let path = crate::config::config_path();
    if let Err(err) = Command::new("notepad").arg(&path).spawn() {
        warn!("could not open {}: {err}", path.display());
    }
}

fn open_folder(path: &Path) {
    if let Err(err) = Command::new("explorer").arg(path).spawn() {
        warn!("could not open {}: {err}", path.display());
    }
}
