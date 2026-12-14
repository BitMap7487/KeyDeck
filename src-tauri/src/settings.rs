//! The settings window. It is a page of the same frontend as the launcher, and reads and saves
//! config.json through the commands below.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::config::{self, Config};
use crate::permissions::{self, Line};
use crate::plugins::Registry;
use crate::state::Store;

pub const LABEL: &str = "settings";
/// Sent to the settings window with the tab to show, when it is opened while already open.
const TAB_EVENT: &str = "keydeck://settings-tab";
/// Sent to every window after the settings were saved, with the label of the window that saved.
pub const CHANGED_EVENT: &str = "keydeck://settings-changed";
/// Sent after a plugin's permissions were approved or revoked, so the plugin list is read again.
pub const APPROVALS_EVENT: &str = "keydeck://approvals-changed";

/// The tab the settings window opens on.
pub struct OpenTab(pub Mutex<String>);

/// Open the settings window on a tab (`general`, `plugins`, `aliases`, `quicklinks`, `apps`), or
/// bring it to the front if it is open.
pub fn open(app: &AppHandle, tab: &str) {
    if let Some(state) = app.try_state::<OpenTab>() {
        *state.0.lock().unwrap() = tab.to_string();
    }
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.emit(TAB_EVENT, tab);
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    // Built on its own thread: from a synchronous command (typing `settings` in the launcher)
    // WebView2 on Windows creates the window but never loads the page.
    let app = app.clone();
    std::thread::spawn(move || {
        let built = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("index.html".into()))
            .title("KeyDeck settings")
            .inner_size(820.0, 600.0)
            .min_inner_size(640.0, 460.0)
            .theme(Some(tauri::Theme::Dark))
            .center()
            .build();
        if let Err(err) = built {
            log::warn!("could not open the settings: {err}");
        }
    });
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginRow {
    trigger: String,
    title: String,
    file: String,
    /// What it asked for. Empty when it needs nothing beyond its own folder.
    permissions: Vec<Line>,
    /// `approved` when you allowed it, `starter` for KeyDeck's own unchanged starter plugins,
    /// `none` when it needs nothing, `ask` when it will ask before its next run.
    access: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    config: Config,
    plugins: Vec<PluginRow>,
    launch_at_login: bool,
    version: String,
    tab: String,
    /// Set when config.json cannot be read, so saving would be refused.
    problem: Option<String>,
}

#[tauri::command]
pub fn get_settings(app: AppHandle, registry: State<'_, Registry>, store: State<'_, Store>, tab: State<'_, OpenTab>) -> Settings {
    use tauri_plugin_autostart::ManagerExt;
    let loaded = config::load(&config::config_path());
    let plugins = registry
        .plugins()
        .into_iter()
        .map(|p| {
            let approved = store.approval(&permissions::approval_key(&p.file));
            let access = if p.declared.is_empty() {
                "none"
            } else if p.starter {
                "starter"
            } else if approved.is_some_and(|names| p.declared.approved_by(&names)) {
                "approved"
            } else {
                "ask"
            };
            PluginRow {
                file: p.file.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
                permissions: if p.declared.is_empty() { Vec::new() } else { p.declared.lines() },
                access,
                trigger: p.trigger,
                title: p.title,
            }
        })
        .collect();
    Settings {
        config: loaded.config,
        plugins,
        launch_at_login: app.autolaunch().is_enabled().unwrap_or(false),
        version: app.package_info().version.to_string(),
        tab: tab.0.lock().unwrap().clone(),
        problem: loaded.warning,
    }
}

/// Save the settings and apply them right away.
#[tauri::command]
pub fn save_settings(app: AppHandle, window: WebviewWindow, config: Config) -> Result<(), String> {
    config::save(&config::config_path(), &config)?;
    crate::reload_config(&app, false);
    let _ = app.emit(crate::PLUGINS_CHANGED_EVENT, ());
    let _ = app.emit(CHANGED_EVENT, window.label());
    Ok(())
}

/// Switch launch at login on or off. Returns whether it is on afterwards.
#[tauri::command]
pub fn set_launch_at_login(app: AppHandle, enabled: bool) -> bool {
    crate::tray::set_autostart(&app, enabled)
}

#[tauri::command]
pub fn check_for_updates(app: AppHandle) {
    crate::updates::check(&app, true);
}

#[tauri::command]
pub fn open_config_file() {
    crate::tray::open_config();
}

#[tauri::command]
pub fn open_plugins_folder(app: AppHandle) {
    crate::tray::open_plugins_folder(&app);
}

#[tauri::command]
pub fn open_settings(app: AppHandle, tab: String) {
    open(&app, &tab);
}

/// Forget what was approved for a plugin, so it asks again before it next runs.
#[tauri::command]
pub fn revoke_plugin(app: AppHandle, registry: State<'_, Registry>, store: State<'_, Store>, trigger: String) {
    if let Some((plugin, _)) = registry.resolve(&trigger, "") {
        log::info!("[{trigger}] approval revoked");
        store.revoke(&permissions::approval_key(&plugin.file));
        let _ = app.emit(APPROVALS_EVENT, ());
    }
}
