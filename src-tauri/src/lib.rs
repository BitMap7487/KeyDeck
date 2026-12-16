mod answers;
mod apps;
mod builtin;
mod catalog;
mod config;
mod files;
mod filter;
mod links;
mod panel;
mod permissions;
mod plugins;
mod query;
mod settings;
mod state;
mod toast;
mod tray;
mod updates;
mod welcome;

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Mutex, RwLock};

use apps::AppIndex;
use catalog::SearchHit;
use files::FileSearch;
use plugins::{PLUGIN_ID_PREFIX, Registry, Status};
use state::Store;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewWindow, WindowEvent,
};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use toast::{Kind, Toast, ToastState};

/// Emitted after the window is shown, so the frontend can focus its input.
const SHOWN_EVENT: &str = "keydeck://shown";
/// Emitted after the window is hidden, so the frontend can clear its state.
const HIDDEN_EVENT: &str = "keydeck://hidden";
/// Emitted when the plugins folder changed and the registry was reloaded.
pub(crate) const PLUGINS_CHANGED_EVENT: &str = "keydeck://plugins-changed";

/// How long the list of apps is reused before it is rebuilt in the background.
const APPS_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(10 * 60);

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

/// Index of the rectangle (x, y, width, height) that contains the point, if any.
fn rect_containing(rects: &[(i32, i32, u32, u32)], x: f64, y: f64) -> Option<usize> {
    rects.iter().position(|&(rx, ry, w, h)| {
        x >= f64::from(rx) && x < f64::from(rx) + f64::from(w) && y >= f64::from(ry) && y < f64::from(ry) + f64::from(h)
    })
}

/// Center the launcher on the monitor that has the mouse cursor (the primary one if that cannot
/// be told), using that monitor's own scale factor so it is the same size on every screen.
fn place_launcher(window: &WebviewWindow) {
    let monitors = window.available_monitors().unwrap_or_default();
    let rects: Vec<_> = monitors
        .iter()
        .map(|m| (m.position().x, m.position().y, m.size().width, m.size().height))
        .collect();
    let under_cursor = window
        .cursor_position()
        .ok()
        .and_then(|c| rect_containing(&rects, c.x, c.y))
        .map(|i| monitors[i].clone());
    let Some(monitor) = under_cursor.or_else(|| window.primary_monitor().ok().flatten()) else {
        let _ = window.center();
        return;
    };

    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let width = (WIDTH * scale).round() as i32;
    let height = (COMPACT_HEIGHT * scale).round() as i32;
    let x = area.position.x + (area.size.width as i32 - width) / 2;
    let y = area.position.y + (area.size.height as i32 - height) / 2;
    let _ = window.set_position(PhysicalPosition::new(x, y));
    // Size after moving, so the scale factor of the new monitor applies.
    let _ = window.set_size(LogicalSize::new(WIDTH, COMPACT_HEIGHT));
}

fn show_launcher(window: &WebviewWindow) {
    place_launcher(window);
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

/// Pick up new or edited plugins and newly installed apps every time the launcher opens. Runs on
/// a worker thread, so showing the window is never delayed; the frontend re-searches when the
/// change event arrives.
fn refresh_plugins(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let plugins_changed =
            app.try_state::<Registry>().is_some_and(|registry| registry.reload_if_changed());
        let apps_changed =
            app.try_state::<AppIndex>().is_some_and(|apps| apps.refresh_if_stale(APPS_MAX_AGE));
        if plugins_changed || apps_changed {
            let _ = app.emit(PLUGINS_CHANGED_EVENT, ());
        }
    });
}

/// Watch the plugins folder and reload when something in it changes, so a plugin you are
/// writing shows up in the open launcher without closing it. Bursts of events (an editor saving
/// a file) are merged into one reload. If watching is not possible, the reload on every open
/// above still keeps things current.
fn watch_plugins(app: &AppHandle) {
    use notify::{RecursiveMode, Watcher};
    use std::sync::mpsc::{channel, RecvTimeoutError};
    use std::time::Duration;

    let Some(dir) = app.try_state::<Registry>().map(|r| r.dir().to_path_buf()) else { return };
    let app = app.clone();
    std::thread::spawn(move || {
        let (tx, rx) = channel();
        let mut watcher = match notify::recommended_watcher(tx) {
            Ok(watcher) => watcher,
            Err(err) => return log::warn!("plugin hot reload is off: {err}"),
        };
        if let Err(err) = watcher.watch(&dir, RecursiveMode::Recursive) {
            return log::warn!("plugin hot reload is off: could not watch {}: {err}", dir.display());
        }
        log::info!("watching {} for plugin changes", dir.display());

        while rx.recv().is_ok() {
            // Wait for the burst to settle.
            loop {
                match rx.recv_timeout(Duration::from_millis(300)) {
                    Ok(_) => continue,
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            let changed =
                app.try_state::<Registry>().is_some_and(|registry| registry.reload_if_changed());
            if changed {
                let _ = app.emit(PLUGINS_CHANGED_EVENT, ());
            }
        }
    });
}

/// Everything that matches what was typed, best first. A sum or a conversion is answered on top.
fn search_all(
    registry: &Registry,
    apps: &AppIndex,
    store: &Store,
    aliases: &Aliases,
    filters: &Filters,
    quicklinks: &Quicklinks,
    files: &FileSearch,
    query: &str,
) -> Vec<SearchHit> {
    // `!!` offers to repeat the last command.
    if query::strip_command_prefix(query) == "!!" {
        return store.lock().last_command().map(rerun_hit).into_iter().collect();
    }
    // `aliases` lists your aliases.
    if let Some(rows) = builtin::alias_hits(query, &aliases.0.read().unwrap()) {
        return rows;
    }

    let query = aliases.expand(query);
    // `f <name>` lists files and nothing else.
    if let Some(text) = files::file_query(&query).filter(|_| files.enabled()) {
        return match files.find(text) {
            Ok(found) => files::hits(&found, text, &store.lock(), state::unix_now()),
            Err(reason) => vec![files::unavailable_hit(&reason)],
        };
    }
    let plugins = registry.candidates();
    let builtins = builtin::candidates(&query, &aliases.0.read().unwrap());
    let links = links::candidates(&query, &quicklinks.0.read().unwrap());
    let apps = apps.entries();
    let filters = filters.0.read().unwrap();
    let usage = store.lock();
    let candidates = plugins
        .iter()
        .chain(builtins.iter())
        .chain(links.iter())
        .chain(apps.iter().map(|entry| &entry.candidate).filter(|c| filters.allows(c)));
    let mut hits = catalog::rank(candidates, &query, &usage, state::unix_now());
    if let Some(answer) = answers::answer(&query) {
        hits.insert(0, answer);
    }
    if files.enabled() && !query::strip_command_prefix(&query).is_empty() {
        hits.push(files::search_hit(&query));
    }
    hits
}

/// Async, so a file search (tens of milliseconds, about a second when Windows Search has to
/// start) never holds up the window.
#[tauri::command]
async fn search(app: AppHandle, query: String) -> Vec<SearchHit> {
    let (Some(registry), Some(apps), Some(store), Some(aliases), Some(filters), Some(quicklinks), Some(files)) = (
        app.try_state::<Registry>(),
        app.try_state::<AppIndex>(),
        app.try_state::<Store>(),
        app.try_state::<Aliases>(),
        app.try_state::<Filters>(),
        app.try_state::<Quicklinks>(),
        app.try_state::<FileSearch>(),
    ) else {
        return Vec::new();
    };
    search_all(&registry, &apps, &store, &aliases, &filters, &quicklinks, &files, &query)
}

/// Id of the "run the last command" result.
const RERUN_ID: &str = "history:last";

fn rerun_hit(last: &state::HistoryEntry) -> SearchHit {
    SearchHit {
        id: RERUN_ID.to_string(),
        kind: catalog::Kind::History,
        title: "Run the last command".to_string(),
        description: last.query.clone(),
        label: "!!".to_string(),
        params: Vec::new(),
        given: 0,
    }
}

/// What was typed for past commands, newest first, for `Up` in the empty input.
#[tauri::command]
fn get_history(store: State<'_, Store>) -> Vec<String> {
    store.lock().recent_queries(50)
}

#[tauri::command]
fn get_status(registry: State<'_, Registry>) -> Status {
    registry.status()
}

/// A plugin that wants permissions you have not approved yet. The launcher shows this instead of
/// running it, and runs it again after `approve_plugin`.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ApprovalRequest {
    /// The plugin's result id, to pass to `approve_plugin`. Not always what was run: `!!` and
    /// alias rows resolve to a plugin.
    id: String,
    title: String,
    file: String,
    permissions: Vec<permissions::Line>,
}

/// Whether the plugin with this result id must be approved before it runs, and what to ask.
fn approval_needed(registry: &Registry, store: &Store, id: &str) -> Option<ApprovalRequest> {
    let trigger = id.strip_prefix(PLUGIN_ID_PREFIX)?;
    let (plugin, _) = registry.resolve(trigger, "")?;
    let approved = store.approval(&permissions::approval_key(&plugin.file)).unwrap_or_default();
    if plugin.starter || plugin.declared.approved_by(&approved) {
        return None;
    }
    Some(ApprovalRequest {
        id: id.to_string(),
        title: plugin.title.clone(),
        file: plugin.file.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
        permissions: plugin.declared.lines(),
    })
}

/// Approve what a plugin asks for, so it runs from now on. The launcher then runs it again.
#[tauri::command]
fn approve_plugin(app: AppHandle, registry: State<'_, Registry>, store: State<'_, Store>, id: String) {
    let Some((plugin, _)) = id.strip_prefix(PLUGIN_ID_PREFIX).and_then(|t| registry.resolve(t, "")) else {
        return log::warn!("cannot approve unknown command: {id}");
    };
    let names = plugin.declared.names();
    log::info!("[{}] approved permissions: {}", plugin.trigger, names.join(", "));
    store.approve(&permissions::approval_key(&plugin.file), names);
    let _ = app.emit(settings::APPROVALS_EVENT, ());
}

/// Close the launcher immediately, then run the command in the background. `id` is the id of the
/// search result; `query` is the full text from the input, so the command receives the arguments
/// typed after its name. A plugin whose permissions are not approved yet does not run: the
/// launcher stays open and gets what to ask instead.
#[tauri::command]
fn run_command(
    app: AppHandle,
    window: WebviewWindow,
    registry: State<'_, Registry>,
    apps: State<'_, AppIndex>,
    store: State<'_, Store>,
    aliases: State<'_, Aliases>,
    filters: State<'_, Filters>,
    quicklinks: State<'_, Quicklinks>,
    files: State<'_, FileSearch>,
    id: String,
    query: String,
) -> Option<ApprovalRequest> {
    if let Some(value) = id.strip_prefix(answers::ID_PREFIX) {
        hide_launcher(&window);
        copy_to_clipboard(&app, value, "Answer copied");
        return None;
    }

    // A row of the `aliases` list runs what the alias stands for, as if its name had been typed.
    if id == builtin::NO_ALIASES_ID {
        hide_launcher(&window);
        return None;
    }
    let (id, query) = if let Some(name) = id.strip_prefix(builtin::ALIAS_ROW_PREFIX) {
        match search_all(&registry, &apps, &store, &aliases, &filters, &quicklinks, &files, name).into_iter().next() {
            Some(hit) => (hit.id, name.to_string()),
            None => {
                hide_launcher(&window);
                let body = format!("The alias {name} does not match anything you can run.");
                toast::show(&app, Toast { kind: Kind::Warning, title: "Alias does nothing".into(), body });
                return None;
            }
        }
    } else {
        (id, query)
    };

    // KeyDeck's own commands are not remembered, so `!!` can never repeat "quit".
    if let Some(name) = id.strip_prefix(builtin::ID_PREFIX) {
        hide_launcher(&window);
        builtin::run(&app, name, &query);
        return None;
    }

    // `!!` repeats the last command exactly as it was typed.
    let (id, query) = if id == RERUN_ID {
        let Some(last) = store.lock().last_command().cloned() else {
            hide_launcher(&window);
            return None;
        };
        (last.id, last.query)
    } else {
        (id, query)
    };

    if let Some(request) = approval_needed(&registry, &store, &id) {
        return Some(request);
    }
    hide_launcher(&window);
    // History keeps what was typed; the command itself runs with the alias expanded.
    let expanded = aliases.expand(&query);

    if id.starts_with(PLUGIN_ID_PREFIX) {
        run_plugin(&app, &registry, &store, &id, &query, &expanded, false);
        return None;
    }

    if let Some(path) = id.strip_prefix(files::ID_PREFIX) {
        match files::open(Path::new(path)) {
            Ok(()) => store.record(&id, &query),
            Err(message) => toast::show(&app, Toast { kind: Kind::Error, title: "Could not open".into(), body: message }),
        }
        return None;
    }
    // The file search rows that are not a file: the launcher handles "Search files for".
    if id.starts_with("files:") {
        return None;
    }

    if let Some(keyword) = id.strip_prefix(links::ID_PREFIX) {
        let Some(template) = quicklinks.0.read().unwrap().get(keyword).cloned() else {
            log::warn!("unknown quicklink: {keyword}");
            return None;
        };
        match open_url(&links::url(&template, &expanded)) {
            Ok(()) => store.record(&id, &query),
            Err(message) => toast::show(&app, Toast { kind: Kind::Error, title: "Could not open the link".into(), body: message }),
        }
        return None;
    }

    // An app or program. Programs on PATH take the words after their name as arguments.
    let (_, args) = query::split_query(1, &expanded);
    match apps.launch(&id, &args) {
        Ok(()) => store.record(&id, &query),
        Err(message) => {
            log::error!("{message}");
            toast::show(&app, Toast { kind: Kind::Error, title: "Could not start".into(), body: message });
        }
    }
    None
}

/// Run a plugin in the background and report what it did in a notification. Text the plugin
/// asked to copy goes on the clipboard; with `copy_output`, so does its output.
fn run_plugin(app: &AppHandle, registry: &Registry, store: &Store, id: &str, query: &str, expanded: &str, copy_output: bool) {
    let Some(trigger) = id.strip_prefix(PLUGIN_ID_PREFIX) else { return };
    let Some((plugin, args)) = registry.resolve(trigger, expanded) else {
        return log::warn!("unknown command: {trigger}");
    };
    store.record(id, query);
    // Read only for a plugin that listed it; it is handed over when it starts. An empty clipboard,
    // or one holding no text (an image), is handed over as empty text. A plugin with full access
    // reads the clipboard itself.
    let listed = matches!(&plugin.declared, permissions::Declared::Only(list) if list.contains(&permissions::Permission::Clipboard));
    let clipboard = listed.then(|| {
        app.clipboard().read_text().unwrap_or_else(|err| {
            log::info!("[{}] the clipboard holds no text: {err}", plugin.trigger);
            String::new()
        })
    });
    let app = app.clone();
    registry.run(plugin, args, clipboard, move |report| {
        let copy = report.copy.clone().or_else(|| report.message.clone().filter(|_| copy_output && report.success));
        let copied = copy.is_some_and(|text| match app.clipboard().write_text(text) {
            Ok(()) => true,
            Err(err) => {
                log::warn!("could not copy to the clipboard: {err}");
                false
            }
        });
        let title = if copied { format!("{} (copied)", report.title) } else { report.title.clone() };
        let toast = match (report.success, report.message) {
            (true, Some(body)) => Toast { kind: Kind::Success, title, body },
            (true, None) if copied => Toast { kind: Kind::Success, title, body: "Copied to the clipboard".into() },
            // Nothing to say: the plugin did its job quietly.
            (true, None) => return,
            (false, body) => Toast {
                kind: Kind::Error,
                title: format!("{} failed", report.title),
                body: body.unwrap_or_default(),
            },
        };
        toast::show(&app, toast);
    });
}

fn copy_to_clipboard(app: &AppHandle, text: &str, title: &str) {
    let toast = match app.clipboard().write_text(text.to_string()) {
        Ok(()) => Toast { kind: Kind::Success, title: title.into(), body: text.to_string() },
        Err(err) => Toast { kind: Kind::Error, title: "Could not copy".into(), body: err.to_string() },
    };
    toast::show(app, toast);
}

fn open_url(url: &str) -> Result<(), String> {
    std::process::Command::new("explorer").arg(url).spawn().map(|_| ()).map_err(|err| format!("Could not open {url}: {err}"))
}

/// What else can be done with a result, for the menu that `Tab` opens. The first one is what
/// `Enter` does.
#[derive(serde::Serialize)]
struct Action {
    id: &'static str,
    title: &'static str,
}

const fn action(id: &'static str, title: &'static str) -> Action {
    Action { id, title }
}

#[tauri::command]
fn get_actions(apps: State<'_, AppIndex>, id: String) -> Vec<Action> {
    if id.starts_with(PLUGIN_ID_PREFIX) {
        vec![action("run", "Run"), action("copy", "Run and copy the output"), action("reveal", "Show plugin file in Explorer")]
    } else if id.starts_with("app:") || id.starts_with("exe:") {
        let mut list = vec![action("run", "Open")];
        if apps.file(&id).is_some() {
            list.push(action("admin", "Run as administrator"));
            list.push(action("reveal", "Show in Explorer"));
        }
        list
    } else if id.starts_with(links::ID_PREFIX) {
        vec![action("run", "Open in browser"), action("copy", "Copy link")]
    } else if id.starts_with(answers::ID_PREFIX) {
        vec![action("run", "Copy answer")]
    } else if id.starts_with(files::ID_PREFIX) {
        vec![action("run", "Open"), action("reveal", "Show in Explorer"), action("copy", "Copy path")]
    } else {
        vec![action("run", "Run")]
    }
}

/// Do one of the actions from `get_actions` other than `run` (that is `run_command`).
#[tauri::command]
fn run_action(
    app: AppHandle,
    window: WebviewWindow,
    registry: State<'_, Registry>,
    apps: State<'_, AppIndex>,
    store: State<'_, Store>,
    aliases: State<'_, Aliases>,
    quicklinks: State<'_, Quicklinks>,
    id: String,
    action: String,
    query: String,
) -> Option<ApprovalRequest> {
    if action == "copy" {
        if let Some(request) = approval_needed(&registry, &store, &id) {
            return Some(request);
        }
    }
    hide_launcher(&window);
    let expanded = aliases.expand(&query);
    let result = match (action.as_str(), id.split_once(':').map_or("", |(kind, _)| kind)) {
        ("copy", "plugin") => {
            run_plugin(&app, &registry, &store, &id, &query, &expanded, true);
            Ok(())
        }
        ("copy", "link") => {
            let keyword = id.strip_prefix(links::ID_PREFIX).unwrap_or_default();
            match quicklinks.0.read().unwrap().get(keyword) {
                Some(template) => {
                    copy_to_clipboard(&app, &links::url(template, &expanded), "Link copied");
                    Ok(())
                }
                None => Err(format!("There is no quicklink called {keyword}")),
            }
        }
        ("reveal", "plugin") => {
            let trigger = id.strip_prefix(PLUGIN_ID_PREFIX).unwrap_or_default();
            match registry.resolve(trigger, "") {
                Some((plugin, _)) => apps::reveal(&plugin.file),
                None => Err(format!("There is no plugin called {trigger}")),
            }
        }
        ("copy", "file") => {
            copy_to_clipboard(&app, id.strip_prefix(files::ID_PREFIX).unwrap_or_default(), "Path copied");
            Ok(())
        }
        ("reveal", "file") => apps::reveal(Path::new(id.strip_prefix(files::ID_PREFIX).unwrap_or_default())),
        ("reveal", "app" | "exe") => match apps.file(&id) {
            Some(file) => apps::reveal(&file),
            None => Err("This app has no file to show".to_string()),
        },
        ("admin", "app" | "exe") => {
            let (_, args) = query::split_query(1, &expanded);
            let args = if id.starts_with("exe:") { args } else { Vec::new() };
            apps.launch_as_admin(&id, &args).map(|()| store.record(&id, &query))
        }
        (other, _) => Err(format!("Unknown action {other} for {id}")),
    };
    if let Err(message) = result {
        log::warn!("{message}");
        toast::show(&app, Toast { kind: Kind::Error, title: "Could not do that".into(), body: message });
    }
    None
}

/// Rebuild the list of apps and programs now, instead of waiting for it to age out. Takes a
/// second or two, so it runs on a worker thread and reports when it is done.
pub(crate) fn refresh_apps_now(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let Some(apps) = app.try_state::<AppIndex>() else { return };
        apps.refresh_if_stale(std::time::Duration::ZERO);
        let count = apps.entries().len();
        let _ = app.emit(PLUGINS_CHANGED_EVENT, ());
        toast::show(
            &app,
            Toast {
                kind: Kind::Success,
                title: "Apps refreshed".into(),
                body: format!("{count} apps and programs found"),
            },
        );
    });
}

/// Reload the plugins right now, e.g. after the user installed Node.js. Async, so the Node
/// process it starts never blocks the main thread.
#[tauri::command]
async fn recheck_plugins(app: AppHandle) -> Status {
    let Some(registry) = app.try_state::<Registry>() else {
        return Status::default();
    };
    registry.reload();
    let _ = app.emit(PLUGINS_CHANGED_EVENT, ());
    registry.status()
}

#[tauri::command]
fn open_node_download() {
    let _ = std::process::Command::new("explorer").arg("https://nodejs.org/en/download").spawn();
}

#[tauri::command]
fn hide(window: WebviewWindow) {
    hide_launcher(&window);
}

/// Aliases from config.json, names lowercased.
struct Aliases(RwLock<HashMap<String, String>>);

impl Aliases {
    fn expand(&self, query: &str) -> String {
        query::expand_alias(&self.0.read().unwrap(), query)
    }
}

/// Which apps and programs from config.json are left out of the results.
struct Filters(RwLock<filter::FilterSet>);

/// Quicklinks from config.json, keywords lowercased.
struct Quicklinks(RwLock<BTreeMap<String, String>>);

/// The shortcut that is currently registered, so it can be swapped when the config changes.
struct ActiveHotkey(Mutex<Option<Shortcut>>);

/// Register the global hotkey and tell the user (tray, toast, log) if that is not possible,
/// usually because another program already owns it. Returns whether it is registered.
fn register_hotkey(app: &AppHandle, shortcut: Shortcut, label: &str) -> bool {
    match app.global_shortcut().register(shortcut) {
        Ok(()) => {
            log::info!("registered global hotkey {label}");
            tray::set_hotkey_text(app, &format!("Hotkey: {label}"));
            if let Some(active) = app.try_state::<ActiveHotkey>() {
                *active.0.lock().unwrap() = Some(shortcut);
            }
            true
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
                        "Another program is using {label}, so KeyDeck cannot open with it. Use the tray icon to open KeyDeck, choose another hotkey in config.json, or close the other program and reload the config."
                    ),
                },
            );
            false
        }
    }
}

/// Swap the registered hotkey for the configured one. An invalid hotkey falls back to the default.
fn apply_hotkey(app: &AppHandle, text: &str) -> bool {
    if let Some(active) = app.try_state::<ActiveHotkey>() {
        if let Some(old) = active.0.lock().unwrap().take() {
            let _ = app.global_shortcut().unregister(old);
        }
    }

    match config::parse_hotkey(text) {
        Ok(shortcut) => register_hotkey(app, shortcut, text.trim()),
        Err(reason) => {
            log::error!("invalid hotkey {text:?} in config: {reason}");
            toast::show(
                app,
                Toast {
                    kind: Kind::Warning,
                    title: "Invalid hotkey in config.json".into(),
                    body: format!(
                        "\"{text}\": {reason}. Using {} instead. Examples: Alt+Space, Ctrl+Shift+K.",
                        config::DEFAULT_HOTKEY
                    ),
                },
            );
            let fallback = config::parse_hotkey(config::DEFAULT_HOTKEY).expect("default hotkey is valid");
            register_hotkey(app, fallback, config::DEFAULT_HOTKEY);
            false
        }
    }
}

/// Read config.json and apply it. When announce is set, a toast confirms a clean reload.
pub(crate) fn reload_config(app: &AppHandle, announce: bool) {
    let loaded = config::load(&config::config_path());
    let (aliases, alias_problems) = config::alias_map(&loaded.config);
    let (quicklinks, link_problems) = links::check(&loaded.config.quicklinks);
    if let Some(store) = app.try_state::<Quicklinks>() {
        *store.0.write().unwrap() = quicklinks;
    }
    let alias_count = aliases.len();
    if let Some(registry) = app.try_state::<Registry>() {
        registry.set_disabled(&loaded.config.disabled_plugins);
    }
    if let Some(filters) = app.try_state::<Filters>() {
        *filters.0.write().unwrap() =
            filter::FilterSet::new(loaded.config.path_programs, &loaded.config.hide);
    }
    if let Some(store) = app.try_state::<Aliases>() {
        *store.0.write().unwrap() = aliases;
    }
    if let Some(files) = app.try_state::<FileSearch>() {
        files.set_enabled(loaded.config.file_search);
    }

    let warnings: Vec<String> = loaded.warning.into_iter().chain(alias_problems).chain(link_problems).collect();
    let mut clean = warnings.is_empty();
    if !clean {
        for warning in &warnings {
            log::warn!("{warning}");
        }
        toast::show(
            app,
            Toast { kind: Kind::Warning, title: "Config problem".into(), body: warnings.join("\n") },
        );
    }
    log::info!(
        "config loaded: hotkey {}, {alias_count} {}",
        loaded.config.hotkey.trim(),
        if alias_count == 1 { "alias" } else { "aliases" }
    );
    clean &= apply_hotkey(app, &loaded.config.hotkey);
    if announce && clean {
        toast::show(
            app,
            Toast {
                kind: Kind::Success,
                title: "Config reloaded".into(),
                body: format!(
                    "Hotkey: {}
{alias_count} {}",
                    loaded.config.hotkey.trim(),
                    if alias_count == 1 { "alias" } else { "aliases" }
                ),
            },
        );
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must be the first plugin: a second launch focuses the running instance and exits.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| open_launcher(app)))
        .plugin(tauri_plugin_log::Builder::new().level(log::LevelFilter::Info).build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    // The handler fires on both press and release; only act on press. The
                    // launcher toggle is the only shortcut that is ever registered.
                    if event.state() == ShortcutState::Pressed {
                        toggle_launcher(app);
                    }
                })
                .build(),
        )
        .setup(|app| {
            let registry = Registry::new(plugins::default_plugins_dir());
            registry.init();
            app.manage(registry);
            app.manage(AppIndex::new());
            app.manage(Store::load(state::state_path()));
            app.manage(Aliases(RwLock::new(HashMap::new())));
            app.manage(Filters(RwLock::new(filter::FilterSet::default())));
            app.manage(Quicklinks(RwLock::new(BTreeMap::new())));
            app.manage(FileSearch::new());
            app.manage(ToastState::new());
            app.manage(ActiveHotkey(Mutex::new(None)));
            app.manage(settings::OpenTab(Mutex::new("general".into())));

            let handle = app.handle();
            watch_plugins(handle);
            toast::create_window(handle)?;
            panel::create_window(handle)?;
            tray::build(handle)?;
            reload_config(handle, false);
            welcome::open_on_first_start(handle);
            // Index apps in the background; the launcher re-searches when it is done.
            refresh_plugins(handle);
            // A development build would always find the released version newer.
            if !cfg!(debug_assertions) && config::load(&config::config_path()).config.check_updates {
                updates::check(handle, false);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            search,
            get_status,
            run_command,
            approve_plugin,
            get_actions,
            run_action,
            get_history,
            recheck_plugins,
            open_node_download,
            hide,
            toast::get_toasts,
            toast::dismiss_toast,
            toast::resize_toast,
            toast::copy_text,
            settings::get_settings,
            settings::save_settings,
            settings::set_launch_at_login,
            settings::check_for_updates,
            settings::open_config_file,
            settings::open_plugins_folder,
            settings::open_settings,
            settings::revoke_plugin,
            panel::resize_panel,
            panel::hide_panel,
            panel::panel_action,
            welcome::close_welcome
        ])
        .on_window_event(|window, event| {
            if window.label() == welcome::LABEL {
                if let WindowEvent::Destroyed = event {
                    welcome::closed(window.app_handle());
                }
            }
            // Auto-hide when the user clicks away.
            if window.label() == panel::LABEL {
                if let WindowEvent::Focused(false) = event {
                    if let Some(panel) = window.app_handle().get_webview_window(panel::LABEL) {
                        panel::hide_on_blur(&panel);
                    }
                }
            }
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

#[cfg(test)]
mod tests {
    use super::rect_containing;

    #[test]
    fn cursor_picks_the_monitor_it_is_on() {
        // A 1920x1080 primary with a second monitor to its left, and one above it.
        let rects = [(0, 0, 1920, 1080), (-1280, 0, 1280, 1024), (0, -1080, 1920, 1080)];
        assert_eq!(rect_containing(&rects, 100.0, 100.0), Some(0));
        assert_eq!(rect_containing(&rects, -10.0, 500.0), Some(1));
        assert_eq!(rect_containing(&rects, 500.0, -1.0), Some(2));
        assert_eq!(rect_containing(&rects, 1920.0, 0.0), None, "right edge is outside");
        assert_eq!(rect_containing(&[], 0.0, 0.0), None);
    }
}
