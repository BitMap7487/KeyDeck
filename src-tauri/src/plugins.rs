//! Plugin discovery, fuzzy search and background execution.
//!
//! A plugin is a Node.js module in the plugins folder that exports `trigger`, `title`,
//! `description`, optionally `args`, and an async `execute(args, input)`. Nothing is registered
//! by hand: a bundled runner script (`runner.js`) loads every module once to read its metadata,
//! and once per run to execute it. Plugins can `require('keydeck')`, a small SDK (`keydeck.js`)
//! that is written next to the runner.

use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::SystemTime;

use log::{error, info, warn};
use serde::{Deserialize, Serialize};

use crate::catalog::{Candidate, Kind};
use crate::query::split_query;

const RUNNER_JS: &str = include_str!("../runtime/runner.js");
const SDK_JS: &str = include_str!("../runtime/keydeck.js");

/// Plugins written to the plugins folder the first time it is created.
const DEFAULT_PLUGINS: &[(&str, &str)] = &[
    ("echo.js", include_str!("../default-plugins/echo.js")),
    ("notepad.js", include_str!("../default-plugins/notepad.js")),
    ("calc.js", include_str!("../default-plugins/calc.js")),
    ("task-manager.js", include_str!("../default-plugins/task-manager.js")),
    ("flush-dns.js", include_str!("../default-plugins/flush-dns.js")),
    ("docker-restart.js", include_str!("../default-plugins/docker-restart.js")),
    ("open-plugins-folder.js", include_str!("../default-plugins/open-plugins-folder.js")),
];

/// Prefix of the result line printed by runner.js.
const SENTINEL: &str = "@@KEYDECK@@";
const MAX_PROBLEMS_SHOWN: usize = 3;
const NODE_MISSING: &str =
    "Node.js was not found. Install it from nodejs.org, then open the launcher and choose Check again.";

#[derive(Debug, Clone)]
pub struct Plugin {
    /// Keyword that identifies the command, e.g. `docker restart`.
    pub trigger: String,
    pub title: String,
    pub description: String,
    /// The declared arguments as shown to the user, e.g. `["<text>", "[count]"]`.
    pub usage: Vec<String>,
    pub file: PathBuf,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub plugin_count: usize,
    pub problems: Vec<String>,
    /// Node.js could not be started, so no plugin can load or run. Shown as its own help panel.
    pub node_missing: bool,
    /// The plugins folder was created in this session and nothing has been run yet.
    pub first_run: bool,
}

// ---------------------------------------------------------------------------------------------
// As search candidates
// ---------------------------------------------------------------------------------------------

/// Your own plugins win ties against apps and programs.
const PLUGIN_BIAS: i32 = 30;

pub const PLUGIN_ID_PREFIX: &str = "plugin:";

impl Plugin {
    /// A trigger of N words takes the first N words of the query; the rest are arguments.
    fn command_words(&self) -> usize {
        self.trigger.split_whitespace().count().max(1)
    }

    pub fn candidate(&self) -> Candidate {
        Candidate {
            id: format!("{PLUGIN_ID_PREFIX}{}", self.trigger),
            kind: Kind::Plugin,
            title: self.title.clone(),
            description: self.description.clone(),
            label: self.trigger.clone(),
            haystack: format!("{} {}", self.trigger, self.title),
            command_words: self.command_words(),
            bias: PLUGIN_BIAS,
            strict: false,
            params: self.usage.clone(),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Plugins folder
// ---------------------------------------------------------------------------------------------

/// `%APPDATA%\KeyDeck\plugins`, or `KEYDECK_PLUGINS_DIR` if set.
pub fn default_plugins_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("KEYDECK_PLUGINS_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("KeyDeck").join("plugins");
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join(".config").join("keydeck").join("plugins")
}

fn runner_path(plugins_dir: &Path) -> PathBuf {
    plugins_dir.parent().unwrap_or(plugins_dir).join("runner.js")
}

/// `node_modules\keydeck` next to the runner, so `require('keydeck')` in a plugin finds it.
fn sdk_path(plugins_dir: &Path) -> PathBuf {
    plugins_dir.parent().unwrap_or(plugins_dir).join("node_modules").join("keydeck").join("index.js")
}

fn write_if_changed(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::read_to_string(path).ok().as_deref() != Some(content) {
        if let Err(err) = std::fs::write(path, content) {
            error!("could not write {}: {err}", path.display());
        }
    }
}

/// Write the runner and the SDK next to the plugins folder, and seed the folder with the starter
/// plugins the first time it is created. An existing folder is never touched. Returns whether the
/// folder was created now.
fn ensure_runtime(plugins_dir: &Path) -> bool {
    write_if_changed(&runner_path(plugins_dir), RUNNER_JS);
    write_if_changed(&sdk_path(plugins_dir), SDK_JS);

    if !plugins_dir.exists() {
        if let Err(err) = std::fs::create_dir_all(plugins_dir) {
            error!("could not create {}: {err}", plugins_dir.display());
            return false;
        }
        for (name, source) in DEFAULT_PLUGINS {
            if let Err(err) = std::fs::write(plugins_dir.join(name), source) {
                error!("could not write default plugin {name}: {err}");
            }
        }
        info!("created plugins folder at {}", plugins_dir.display());
        return true;
    }
    false
}

/// Cheap change detector: names, sizes and modification times of everything in the folder
/// (two levels deep, skipping node_modules). Used to reload only when something changed.
fn fingerprint(dir: &Path) -> u64 {
    fn walk(dir: &Path, depth: usize, hasher: &mut DefaultHasher) {
        let Ok(read) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = read.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name();
            if name == "node_modules" {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            name.hash(hasher);
            if meta.is_dir() {
                if depth < 2 {
                    walk(&entry.path(), depth + 1, hasher);
                }
            } else {
                meta.len().hash(hasher);
                if let Ok(since_epoch) = meta.modified().map(|m| {
                    m.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos()
                }) {
                    since_epoch.hash(hasher);
                }
            }
        }
    }

    let mut hasher = DefaultHasher::new();
    walk(dir, 0, &mut hasher);
    hasher.finish()
}

// ---------------------------------------------------------------------------------------------
// Talking to the Node runner
// ---------------------------------------------------------------------------------------------

const NODE_EXE: &str = if cfg!(windows) { "node.exe" } else { "node" };

/// The Node.js that runs plugins: the one installed on this PC if it is on `PATH`, otherwise the
/// one the installer puts next to KeyDeck.exe (`node\node.exe`).
fn node_program() -> PathBuf {
    let path_dirs: Vec<PathBuf> =
        std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let bundled = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join("node").join(NODE_EXE)));
    pick_node(&path_dirs, bundled)
}

/// Plain `node` when it is on `PATH` or when there is nothing else, so a missing Node.js still
/// fails to start and the launcher explains how to get it.
fn pick_node(path_dirs: &[PathBuf], bundled: Option<PathBuf>) -> PathBuf {
    if path_dirs.iter().any(|dir| dir.join(NODE_EXE).is_file()) {
        return PathBuf::from("node");
    }
    bundled.filter(|path| path.is_file()).unwrap_or_else(|| PathBuf::from("node"))
}

fn node_command(plugins_dir: &Path) -> Command {
    let mut cmd = Command::new(node_program());
    cmd.arg(runner_path(plugins_dir))
        .env("KEYDECK_PLUGINS_DIR", plugins_dir)
        .stdin(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    cmd
}

fn extract_payload(stdout: &str) -> Option<&str> {
    stdout.lines().rev().find_map(|line| line.strip_prefix(SENTINEL))
}

fn first_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    line.chars().take(160).collect()
}

fn file_label(file: &str) -> String {
    Path::new(file)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| file.to_string())
}

#[derive(Deserialize)]
struct ListOutput {
    plugins: Vec<ListedPlugin>,
    errors: Vec<ListError>,
}

#[derive(Deserialize)]
struct ListedPlugin {
    file: String,
    trigger: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    usage: Vec<String>,
}

#[derive(Deserialize)]
struct ListError {
    file: String,
    error: String,
}

fn load_plugins(plugins_dir: &Path) -> (Vec<Plugin>, Vec<String>) {
    let output = match node_command(plugins_dir).arg("list").arg(plugins_dir).output() {
        Ok(output) => output,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return (Vec::new(), vec![NODE_MISSING.to_string()]);
        }
        Err(err) => return (Vec::new(), vec![format!("Could not start Node.js: {err}")]),
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed = extract_payload(&stdout).and_then(|p| serde_json::from_str::<ListOutput>(p).ok());
    let Some(parsed) = parsed else {
        let detail = first_line(&String::from_utf8_lossy(&output.stderr));
        return (Vec::new(), vec![format!("The plugin loader failed. {detail}")]);
    };

    let mut plugins: Vec<Plugin> = Vec::new();
    let mut problems = Vec::new();
    for listed in parsed.plugins {
        if plugins.iter().any(|p| p.trigger.eq_ignore_ascii_case(&listed.trigger)) {
            problems.push(format!(
                "{}: duplicate trigger \"{}\" (ignored)",
                file_label(&listed.file),
                listed.trigger
            ));
            continue;
        }
        plugins.push(Plugin {
            trigger: listed.trigger,
            title: listed.title,
            description: listed.description,
            usage: listed.usage,
            file: PathBuf::from(listed.file),
        });
    }
    for err in parsed.errors {
        problems.push(format!("{}: {}", file_label(&err.file), first_line(&err.error)));
    }
    (plugins, problems)
}

#[derive(Deserialize)]
struct RunResult {
    success: bool,
    #[serde(default)]
    output: Option<serde_json::Value>,
    #[serde(default)]
    error: Option<String>,
    /// Text the plugin asked to put on the clipboard (`keydeck.clipboard.write`).
    #[serde(default)]
    copy: Option<String>,
}

fn display_value(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// What happened when a plugin ran, for the notification shown to the user.
#[derive(Debug, Clone)]
pub struct RunReport {
    pub title: String,
    pub success: bool,
    /// The plugin's output on success, or the reason it failed. `None` when there is nothing to say.
    pub message: Option<String>,
    /// Text to put on the clipboard, only ever set on success.
    pub copy: Option<String>,
}

/// Log everything a run produced and boil it down to a `RunReport`.
fn finish_run(plugin: &Plugin, result: io::Result<Output>) -> RunReport {
    let trigger = plugin.trigger.as_str();
    let report = |success: bool, message: Option<String>| RunReport {
        title: plugin.title.clone(),
        success,
        message,
        copy: None,
    };

    let output = match result {
        Ok(output) => output,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            error!("[{trigger}] {NODE_MISSING}");
            return report(false, Some(NODE_MISSING.to_string()));
        }
        Err(err) => {
            error!("[{trigger}] could not run: {err}");
            return report(false, Some(format!("Could not run: {err}")));
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    for line in stdout.lines().filter(|l| !l.trim().is_empty() && !l.starts_with(SENTINEL)) {
        info!("[{trigger}] {line}");
    }
    for line in stderr.lines().filter(|l| !l.trim().is_empty()) {
        warn!("[{trigger}] {line}");
    }

    let result = extract_payload(&stdout).and_then(|p| serde_json::from_str::<RunResult>(p).ok());
    match result {
        Some(r) if r.success => {
            let message = r.output.as_ref().map(display_value).filter(|m| !m.trim().is_empty());
            match &message {
                Some(m) => info!("[{trigger}] succeeded: {m}"),
                None => info!("[{trigger}] succeeded"),
            }
            RunReport { copy: r.copy, ..report(true, message) }
        }
        Some(r) => {
            let reason = r
                .error
                .or_else(|| r.output.as_ref().map(display_value))
                .filter(|m| !m.trim().is_empty())
                .unwrap_or_else(|| "no details".into());
            error!("[{trigger}] failed: {reason}");
            report(false, Some(reason))
        }
        None => {
            warn!("[{trigger}] exited with {} and returned no result", output.status);
            let detail = stderr.trim();
            let message = if detail.is_empty() {
                format!("Exited with {} and returned no result.", output.status)
            } else {
                detail.to_string()
            };
            report(false, Some(message))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct Inner {
    plugins: Vec<Plugin>,
    problems: Vec<String>,
    fingerprint: Option<u64>,
}

pub struct Registry {
    dir: PathBuf,
    inner: RwLock<Inner>,
    first_run: AtomicBool,
    /// Triggers switched off in the settings; they are loaded but never offered.
    disabled: RwLock<HashSet<String>>,
}

impl Registry {
    pub fn new(dir: PathBuf) -> Self {
        Registry {
            dir,
            inner: RwLock::new(Inner::default()),
            first_run: AtomicBool::new(false),
            disabled: RwLock::new(HashSet::new()),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Prepare the plugins folder and load everything in it.
    pub fn init(&self) {
        self.first_run.store(ensure_runtime(&self.dir), Ordering::Relaxed);
        self.reload();
    }

    pub fn reload(&self) {
        // Fingerprint first, so an edit made while loading triggers another reload next time.
        let fingerprint = fingerprint(&self.dir);
        let (plugins, mut problems) = load_plugins(&self.dir);
        if plugins.is_empty() && problems.is_empty() {
            problems.push(format!("No plugins found. Add .js files to {}", self.dir.display()));
        }
        info!("loaded {} plugin(s) from {} with {}", plugins.len(), self.dir.display(), node_program().display());
        for problem in &problems {
            warn!("plugin problem: {problem}");
        }
        *self.inner.write().unwrap() = Inner { plugins, problems, fingerprint: Some(fingerprint) };
    }

    /// Reload if anything in the plugins folder changed. Returns whether it did.
    pub fn reload_if_changed(&self) -> bool {
        let current = fingerprint(&self.dir);
        if self.inner.read().unwrap().fingerprint == Some(current) {
            return false;
        }
        self.reload();
        true
    }

    pub fn candidates(&self) -> Vec<Candidate> {
        let disabled = self.disabled.read().unwrap();
        self.inner.read().unwrap().plugins.iter().filter(|p| !disabled.contains(&p.trigger)).map(Plugin::candidate).collect()
    }

    /// Every loaded plugin, switched off or not, for the settings screen.
    pub fn plugins(&self) -> Vec<Plugin> {
        self.inner.read().unwrap().plugins.clone()
    }

    pub fn set_disabled(&self, triggers: &[String]) {
        *self.disabled.write().unwrap() = triggers.iter().cloned().collect();
    }

    #[cfg(test)]
    fn search(&self, query: &str) -> Vec<crate::catalog::SearchHit> {
        crate::catalog::rank(self.candidates().iter(), query, &crate::state::State::default(), 0)
    }

    pub fn status(&self) -> Status {
        let inner = self.inner.read().unwrap();
        let node_missing = inner.problems.iter().any(|p| p == NODE_MISSING);
        // A missing Node.js has its own panel, so it is not repeated in the list.
        let others: Vec<&String> = inner.problems.iter().filter(|p| *p != NODE_MISSING).collect();
        let mut problems: Vec<String> =
            others.iter().take(MAX_PROBLEMS_SHOWN).map(|p| p.to_string()).collect();
        if others.len() > MAX_PROBLEMS_SHOWN {
            problems.push(format!("…and {} more", others.len() - MAX_PROBLEMS_SHOWN));
        }
        Status {
            plugin_count: inner.plugins.len(),
            problems,
            node_missing,
            first_run: self.first_run.load(Ordering::Relaxed),
        }
    }

    /// Find the plugin for `trigger` and the arguments typed after it in `query`.
    pub fn resolve(&self, trigger: &str, query: &str) -> Option<(Plugin, Vec<String>)> {
        let inner = self.inner.read().unwrap();
        let plugin = inner.plugins.iter().find(|p| p.trigger == trigger)?;
        let (_, args) = split_query(plugin.command_words(), query);
        Some((plugin.clone(), args))
    }

    /// Run a plugin and return immediately. A worker thread waits for it, so the launcher never
    /// blocks on it, logs whatever it prints and returns, and then hands the outcome to `on_done`.
    pub fn run(
        &self,
        plugin: Plugin,
        args: Vec<String>,
        on_done: impl FnOnce(RunReport) + Send + 'static,
    ) -> JoinHandle<()> {
        self.first_run.store(false, Ordering::Relaxed);
        let mut cmd = node_command(&self.dir);
        cmd.arg("run")
            .arg(&plugin.file)
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        std::thread::spawn(move || {
            let result = cmd.spawn().and_then(|child| child.wait_with_output());
            on_done(finish_run(&plugin, result));
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(trigger: &str, title: &str) -> Plugin {
        Plugin {
            trigger: trigger.into(),
            title: title.into(),
            description: String::new(),
            usage: Vec::new(),
            file: PathBuf::from("x.js"),
        }
    }

    fn triggers(hits: &[crate::catalog::SearchHit]) -> Vec<&str> {
        hits.iter().map(|h| h.label.as_str()).collect()
    }

    fn search_plugins(plugins: &[Plugin], query: &str) -> Vec<crate::catalog::SearchHit> {
        let candidates: Vec<_> = plugins.iter().map(Plugin::candidate).collect();
        crate::catalog::rank(candidates.iter(), query, &crate::state::State::default(), 0)
    }

    fn sample() -> Vec<Plugin> {
        vec![
            plugin("docker restart", "Docker: Restart containers"),
            plugin("echo", "Echo Command"),
            plugin("notepad", "Open Notepad"),
        ]
    }

    /// A fresh, empty `<tmp>/keydeck-<name>-<pid>/plugins` path (not created).
    fn temp_plugins_dir(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("keydeck-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        root.join("plugins")
    }

    // --- parsing and search (no Node needed) ---

    #[test]
    fn fuzzy_finds_docker_restart_from_abbreviations() {
        assert_eq!(triggers(&search_plugins(&sample(), "dckr rstrt")).first(), Some(&"docker restart"));
    }

    #[test]
    fn command_prefix_and_case_are_ignored() {
        assert_eq!(triggers(&search_plugins(&sample(), "> DOCKER restart")).first(), Some(&"docker restart"));
    }

    #[test]
    fn arguments_after_the_trigger_do_not_break_matching() {
        let hits = search_plugins(&sample(), r#"echo "hello world" again"#);
        assert_eq!(triggers(&hits), ["echo"]);
    }

    #[test]
    fn empty_and_unmatched_queries_return_nothing() {
        for query in ["", "   ", ">", "zzzqqq"] {
            assert!(search_plugins(&sample(), query).is_empty(), "query {query:?}");
        }
    }

    // --- loading and running real plugins (needs Node) ---

    #[test]
    fn first_start_seeds_the_folder_and_loads_the_starter_plugins() {
        let dir = temp_plugins_dir("seed");
        let registry = Registry::new(dir.clone());
        registry.init();

        let status = registry.status();
        assert!(status.problems.is_empty(), "problems: {:?}", status.problems);
        assert_eq!(status.plugin_count, DEFAULT_PLUGINS.len());
        assert!(runner_path(&dir).exists());
        assert!(sdk_path(&dir).exists());

        let hits = registry.search("dckr rstrt");
        assert_eq!(triggers(&hits).first(), Some(&"docker restart"));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn switched_off_plugins_are_listed_but_not_offered() {
        let dir = temp_plugins_dir("disabled");
        let registry = Registry::new(dir.clone());
        registry.init();
        registry.set_disabled(&["echo".to_string()]);
        assert!(registry.search("echo").iter().all(|hit| hit.id != "plugin:echo"));
        assert!(registry.plugins().iter().any(|p| p.trigger == "echo"));
        registry.set_disabled(&[]);
        assert!(registry.search("echo").iter().any(|hit| hit.id == "plugin:echo"));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn existing_folder_is_not_reseeded() {
        let dir = temp_plugins_dir("noseed");
        std::fs::create_dir_all(&dir).unwrap();
        let registry = Registry::new(dir.clone());
        registry.init();
        assert_eq!(registry.status().plugin_count, 0);
        assert!(!dir.join("echo.js").exists());
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn broken_plugins_are_reported_without_hiding_the_good_ones() {
        let dir = temp_plugins_dir("broken");
        let registry = Registry::new(dir.clone());
        registry.init();
        std::fs::write(dir.join("syntax.js"), "module.exports = {").unwrap();
        std::fs::write(dir.join("noexec.js"), "module.exports = { trigger: 'noexec' }").unwrap();
        registry.reload();

        let status = registry.status();
        assert_eq!(status.plugin_count, DEFAULT_PLUGINS.len());
        let problems = status.problems.join("\n");
        assert!(problems.contains("syntax.js"), "{problems}");
        assert!(problems.contains("noexec.js"), "{problems}");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn new_and_edited_plugins_are_picked_up_without_a_restart() {
        let dir = temp_plugins_dir("reload");
        let registry = Registry::new(dir.clone());
        registry.init();
        assert!(!registry.reload_if_changed(), "nothing changed yet");

        std::fs::write(
            dir.join("hello.js"),
            "module.exports = { trigger: 'hello', title: 'Say hello', execute: async () => ({}) }",
        )
        .unwrap();
        assert!(registry.reload_if_changed());
        assert_eq!(triggers(&registry.search("hello")).first(), Some(&"hello"));

        std::fs::write(
            dir.join("hello.js"),
            "module.exports = { trigger: 'hello', title: 'Say hello again', execute: async () => ({}) }",
        )
        .unwrap();
        assert!(registry.reload_if_changed());
        assert_eq!(registry.search("hello")[0].title, "Say hello again");
        assert!(!registry.reload_if_changed());
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn plugin_runs_in_background_with_parsed_arguments() {
        let dir = temp_plugins_dir("run");
        let registry = Registry::new(dir.clone());
        registry.init();

        let marker = dir.parent().unwrap().join("marker.json");
        let marker_js = serde_json::to_string(&marker.to_string_lossy()).unwrap();
        // Waits before writing, so a run that blocked the caller would be detectable.
        std::fs::write(
            dir.join("slow.js"),
            format!(
                "const fs = require('node:fs');\n\
                 module.exports = {{ trigger: 'slow', title: 'Slow', execute: async (args) => {{\n\
                   await new Promise((r) => setTimeout(r, 1500));\n\
                   fs.writeFileSync({marker_js}, JSON.stringify(args));\n\
                   return {{ success: true, output: 'done' }};\n\
                 }} }};"
            ),
        )
        .unwrap();
        registry.reload();

        let (plugin, args) = registry.resolve("slow", r#"slow hello "big world""#).unwrap();
        assert_eq!(args, ["hello", "big world"]);

        let started = std::time::Instant::now();
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = registry.run(plugin, args, move |report| tx.send(report).unwrap());
        assert!(started.elapsed() < std::time::Duration::from_millis(500), "run() blocked");
        assert!(!marker.exists(), "plugin should still be running");

        handle.join().unwrap();
        let written = std::fs::read_to_string(&marker).expect("plugin never ran");
        assert_eq!(written, r#"["hello","big world"]"#);

        let report = rx.recv().unwrap();
        assert!(report.success);
        assert_eq!(report.message.as_deref(), Some("done"));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn installed_node_comes_first_and_the_bundled_one_is_the_fallback() {
        let root = std::env::temp_dir().join(format!("keydeck-node-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (on_path, install) = (root.join("nodejs"), root.join("KeyDeck").join("node"));
        std::fs::create_dir_all(&on_path).unwrap();
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(on_path.join(NODE_EXE), "").unwrap();
        let bundled = install.join(NODE_EXE);
        std::fs::write(&bundled, "").unwrap();
        let empty = root.join("empty");

        assert_eq!(pick_node(&[empty.clone(), on_path.clone()], Some(bundled.clone())), PathBuf::from("node"));
        assert_eq!(pick_node(&[empty.clone()], Some(bundled.clone())), bundled);
        assert_eq!(pick_node(&[empty.clone()], Some(root.join("missing.exe"))), PathBuf::from("node"));
        assert_eq!(pick_node(&[], None), PathBuf::from("node"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_node_is_a_flag_not_a_problem_line() {
        let registry = Registry::new(PathBuf::from("unused"));
        *registry.inner.write().unwrap() = Inner {
            problems: vec![NODE_MISSING.to_string(), "broken.js: oops".to_string()],
            ..Inner::default()
        };
        let status = registry.status();
        assert!(status.node_missing);
        assert_eq!(status.problems, ["broken.js: oops"]);
    }

    #[test]
    fn first_run_is_flagged_until_something_runs() {
        let dir = temp_plugins_dir("firstrun");
        let registry = Registry::new(dir.clone());
        registry.init();
        assert!(registry.status().first_run);

        let (plugin, args) = registry.resolve("echo", "echo hi").unwrap();
        registry.run(plugin, args, |_| {}).join().unwrap();
        assert!(!registry.status().first_run);

        let again = Registry::new(dir.clone());
        again.init();
        assert!(!again.status().first_run, "folder already existed");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn failures_and_output_are_reported() {
        let dir = temp_plugins_dir("report");
        let registry = Registry::new(dir.clone());
        registry.init();
        std::fs::write(
            dir.join("boom.js"),
            "module.exports = { trigger: 'boom', title: 'Boom', execute: async () => { throw new Error('kaput') } }",
        )
        .unwrap();
        std::fs::write(
            dir.join("quiet.js"),
            "module.exports = { trigger: 'quiet', title: 'Quiet', execute: async () => ({ success: true }) }",
        )
        .unwrap();
        std::fs::write(
            dir.join("nope.js"),
            "module.exports = { trigger: 'nope', title: 'Nope', execute: async () => ({ success: false, error: 'not today' }) }",
        )
        .unwrap();
        registry.reload();

        let run = |trigger: &str| {
            let (plugin, args) = registry.resolve(trigger, trigger).unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            registry.run(plugin, args, move |report| tx.send(report).unwrap()).join().unwrap();
            rx.recv().unwrap()
        };

        let boom = run("boom");
        assert!(!boom.success);
        assert!(boom.message.unwrap().contains("kaput"));

        let quiet = run("quiet");
        assert!(quiet.success);
        assert_eq!(quiet.message, None);

        let nope = run("nope");
        assert!(!nope.success);
        assert_eq!(nope.message.as_deref(), Some("not today"));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn plugins_use_the_sdk_and_declare_their_arguments() {
        let dir = temp_plugins_dir("sdk");
        let registry = Registry::new(dir.clone());
        registry.init();
        std::fs::write(
            dir.join("b64.js"),
            "const keydeck = require('keydeck');\n\
             module.exports = { trigger: 'b64', title: 'Base64', args: ['text', { name: 'times', type: 'number', optional: true }],\n\
               execute: async (args, { text, times }) => {\n\
                 keydeck.clipboard.write(Buffer.from(text.repeat(times || 1)).toString('base64'));\n\
                 return keydeck.ok('copied');\n\
               } };",
        )
        .unwrap();
        std::fs::write(
            dir.join("esm.mjs"),
            "import { ok } from 'keydeck';\nexport const trigger = 'esm';\nexport const execute = async () => ok('fine');",
        )
        .unwrap();
        registry.reload();
        assert!(registry.status().problems.is_empty(), "{:?}", registry.status().problems);

        let (plugin, _) = registry.resolve("b64", "b64").unwrap();
        assert_eq!(plugin.usage, ["<text>", "[times]"]);
        let hit = &registry.search("b64 hi")[0];
        assert_eq!((hit.params.len(), hit.given), (2, 1));

        let run = |query: &str| {
            let trigger = query.split_whitespace().next().unwrap();
            let (plugin, args) = registry.resolve(trigger, query).unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            registry.run(plugin, args, move |report| tx.send(report).unwrap()).join().unwrap();
            rx.recv().unwrap()
        };
        let copied = run("b64 hi 2");
        assert!(copied.success, "{:?}", copied.message);
        assert_eq!(copied.copy.as_deref(), Some("aGloaQ=="));

        let missing = run("b64");
        assert!(!missing.success);
        assert_eq!(missing.copy, None);
        assert!(missing.message.unwrap().contains("Usage: b64 <text> [times]"));

        let not_a_number = run("b64 hi lots");
        assert!(not_a_number.message.unwrap().contains("not a number"));

        assert_eq!(run("esm").message.as_deref(), Some("fine"));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}
