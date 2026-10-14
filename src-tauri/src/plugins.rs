//! Plugin discovery, fuzzy search and background execution.
//!
//! A plugin is a Node.js module in the plugins folder that exports `trigger`, `title`,
//! `description` and an async `execute(args)`. Nothing is registered by hand: a bundled runner
//! script (`runner.js`) loads every module once to read its metadata, and once per run to
//! execute it.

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
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use serde::{Deserialize, Serialize};

const RUNNER_JS: &str = include_str!("../runtime/runner.js");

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
const MAX_RESULTS: usize = 50;
const MAX_PROBLEMS_SHOWN: usize = 3;
const NODE_MISSING: &str =
    "Node.js was not found. Install it from nodejs.org, then open the launcher and choose Check again.";

#[derive(Debug, Clone)]
pub struct Plugin {
    /// Keyword that identifies the command, e.g. `docker restart`.
    pub trigger: String,
    pub title: String,
    pub description: String,
    pub file: PathBuf,
}

/// What the frontend sees for each search result.
#[derive(Debug, Serialize)]
pub struct SearchHit {
    pub trigger: String,
    pub title: String,
    pub description: String,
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
// Query parsing and search
// ---------------------------------------------------------------------------------------------

/// A leading `>` marks command mode (`> docker restart`); it is not part of the query.
fn strip_command_prefix(query: &str) -> &str {
    query.trim_start().trim_start_matches('>').trim()
}

/// Split into words, keeping quoted text together: `base64 "hello world"` gives
/// `["base64", "hello world"]`. Quotes only open at the start of a word, so `it's` is literal,
/// and backslashes are never special (Windows paths).
pub fn tokenize(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;

    for c in input.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => current.push(c),
            None if (c == '"' || c == '\'') && !in_token => {
                quote = Some(c);
                in_token = true;
            }
            None if c.is_whitespace() => {
                if in_token {
                    tokens.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            None => {
                current.push(c);
                in_token = true;
            }
        }
    }
    if in_token {
        tokens.push(current);
    }
    tokens
}

/// Split a query into the part that names the command and the arguments after it. A trigger of
/// N words takes the first N words of the query, so `echo hello world` runs `echo` with
/// `["hello", "world"]` while `dckr rstrt` is still matched as a whole against `docker restart`.
fn split_query(trigger: &str, query: &str) -> (String, Vec<String>) {
    let words = trigger.split_whitespace().count().max(1);
    let mut tokens = tokenize(strip_command_prefix(query));
    let args = if tokens.len() > words { tokens.split_off(words) } else { Vec::new() };
    (tokens.join(" "), args)
}

fn search_plugins(plugins: &[Plugin], query: &str) -> Vec<SearchHit> {
    if strip_command_prefix(query).is_empty() {
        return Vec::new();
    }

    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut buf = Vec::new();

    let mut scored: Vec<(u32, &Plugin)> = plugins
        .iter()
        .filter_map(|p| {
            let (command, _) = split_query(&p.trigger, query);
            if command.is_empty() {
                return None;
            }
            // Each word of the command is matched independently, so `dckr rstrt` finds
            // `docker restart`.
            let pattern = Pattern::parse(&command, CaseMatching::Ignore, Normalization::Smart);
            let haystack = format!("{} {}", p.trigger, p.title);
            let score = pattern.score(Utf32Str::new(&haystack, &mut buf), &mut matcher)?;
            Some((score, p))
        })
        .collect();

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));

    scored
        .into_iter()
        .take(MAX_RESULTS)
        .map(|(_, p)| SearchHit {
            trigger: p.trigger.clone(),
            title: p.title.clone(),
            description: p.description.clone(),
        })
        .collect()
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

/// Write the runner next to the plugins folder, and seed the folder with the starter plugins
/// the first time it is created. An existing folder is never touched. Returns whether the folder
/// was created now.
fn ensure_runtime(plugins_dir: &Path) -> bool {
    let runner = runner_path(plugins_dir);
    if let Some(parent) = runner.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::read_to_string(&runner).ok().as_deref() != Some(RUNNER_JS) {
        if let Err(err) = std::fs::write(&runner, RUNNER_JS) {
            error!("could not write {}: {err}", runner.display());
        }
    }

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

fn node_command(plugins_dir: &Path) -> Command {
    let mut cmd = Command::new("node");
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
}

/// Log everything a run produced and boil it down to a `RunReport`.
fn finish_run(plugin: &Plugin, result: io::Result<Output>) -> RunReport {
    let trigger = plugin.trigger.as_str();
    let report = |success: bool, message: Option<String>| RunReport {
        title: plugin.title.clone(),
        success,
        message,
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
            report(true, message)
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
}

impl Registry {
    pub fn new(dir: PathBuf) -> Self {
        Registry { dir, inner: RwLock::new(Inner::default()), first_run: AtomicBool::new(false) }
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
        info!("loaded {} plugin(s) from {}", plugins.len(), self.dir.display());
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

    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        search_plugins(&self.inner.read().unwrap().plugins, query)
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
        let (_, args) = split_query(&plugin.trigger, query);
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
            file: PathBuf::from("x.js"),
        }
    }

    fn triggers(hits: &[SearchHit]) -> Vec<&str> {
        hits.iter().map(|h| h.trigger.as_str()).collect()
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
    fn tokenize_keeps_quoted_text_together() {
        assert_eq!(tokenize(r#"base64 "hello world""#), ["base64", "hello world"]);
        assert_eq!(tokenize("a   b\tc"), ["a", "b", "c"]);
        assert_eq!(tokenize("say 'hi there' now"), ["say", "hi there", "now"]);
        assert_eq!(tokenize(r#"empty "" arg"#), ["empty", "", "arg"]);
    }

    #[test]
    fn tokenize_treats_mid_word_quotes_and_backslashes_literally() {
        assert_eq!(tokenize("it's fine"), ["it's", "fine"]);
        assert_eq!(tokenize(r"open C:\Users\me"), ["open", r"C:\Users\me"]);
        assert_eq!(tokenize(r#"say "unclosed quote"#), ["say", "unclosed quote"]);
    }

    #[test]
    fn split_query_takes_one_word_per_trigger_word() {
        let (command, args) = split_query("echo", "echo hello world");
        assert_eq!(command, "echo");
        assert_eq!(args, ["hello", "world"]);

        let (command, args) = split_query("docker restart", "> docker restart web");
        assert_eq!(command, "docker restart");
        assert_eq!(args, ["web"]);

        let (command, args) = split_query("docker restart", "dckr");
        assert_eq!(command, "dckr");
        assert!(args.is_empty());
    }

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

        let hits = registry.search("dckr rstrt");
        assert_eq!(triggers(&hits).first(), Some(&"docker restart"));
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
}
