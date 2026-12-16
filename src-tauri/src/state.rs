//! What KeyDeck remembers between runs, in `%APPDATA%\KeyDeck\state.json`: how often and how
//! recently you picked each result (frecency), used to rank results and to show your top picks,
//! and the commands you ran (history), for recalling and repeating them. It also holds the
//! permissions you approved for each plugin.
//!
//! Kept apart from `config.json` because this file is written by KeyDeck, not by you.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use log::warn;
use serde::{Deserialize, Serialize};

/// A pick counts half as much after this many days.
const HALF_LIFE_DAYS: f64 = 14.0;
/// Entries below this are forgotten when the file is saved.
const FORGET_BELOW: f64 = 0.05;
/// Entries below this are not worth showing as top picks.
const TOP_PICK_MIN: f64 = 0.3;
/// The most a frecency boost can add to a fuzzy match score.
const MAX_BOOST: f64 = 120.0;
/// Commands remembered for history.
const MAX_HISTORY: usize = 100;

pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// `%APPDATA%\KeyDeck\state.json`, or `KEYDECK_STATE` if set.
pub fn state_path() -> PathBuf {
    if let Some(path) = std::env::var_os("KEYDECK_STATE") {
        return PathBuf::from(path);
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_default();
    base.join("KeyDeck").join("state.json")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Usage {
    /// Number of picks, each one fading with a half-life of `HALF_LIFE_DAYS` (as of `last`).
    score: f64,
    /// Unix time of the last pick.
    last: u64,
}

/// A command that was run: which result, and what was typed to get it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: String,
    pub query: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    usage: HashMap<String, Usage>,
    /// Oldest first.
    history: Vec<HistoryEntry>,
    /// The permissions approved per plugin file (see `permissions::approval_key`), or `["full"]`.
    approvals: BTreeMap<String, Vec<String>>,
    /// The welcome window was closed once. A file from before it existed counts as seen, so it
    /// only shows on a fresh install.
    #[serde(default = "seen_before")]
    welcomed: bool,
}

fn seen_before() -> bool {
    true
}

impl State {
    /// How much a result is used, counting recent picks more. 0 for results never picked.
    pub fn frecency(&self, id: &str, now: u64) -> f64 {
        self.usage.get(id).map_or(0.0, |u| u.score * decay(now.saturating_sub(u.last)))
    }

    /// Extra points added to a fuzzy match score. Grows slowly, so a result you use all the time
    /// beats a slightly better match you never use, but not a much better one.
    pub fn boost(&self, id: &str, now: u64) -> i64 {
        let frecency = self.frecency(id, now);
        if frecency <= 0.0 {
            return 0;
        }
        (35.0 * (1.0 + frecency).ln()).min(MAX_BOOST) as i64
    }

    pub fn record(&mut self, id: &str, now: u64) {
        let score = self.frecency(id, now) + 1.0;
        self.usage.insert(id.to_string(), Usage { score, last: now });
    }

    /// Remember a command that was run. Running the same thing twice in a row is kept once.
    pub fn push_history(&mut self, id: &str, query: &str) {
        let entry = HistoryEntry { id: id.to_string(), query: crate::query::strip_command_prefix(query).to_string() };
        if entry.query.is_empty() || self.history.last() == Some(&entry) {
            return;
        }
        self.history.push(entry);
        if self.history.len() > MAX_HISTORY {
            self.history.remove(0);
        }
    }

    /// The command that was run last.
    pub fn last_command(&self) -> Option<&HistoryEntry> {
        self.history.last()
    }

    /// What was typed for past commands, newest first, each only once.
    pub fn recent_queries(&self, limit: usize) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        self.history
            .iter()
            .rev()
            .filter(|e| seen.insert(e.query.clone()))
            .take(limit)
            .map(|e| e.query.clone())
            .collect()
    }

    /// Ids of the most used results, best first.
    pub fn top(&self, now: u64, limit: usize) -> Vec<String> {
        let mut ranked: Vec<(&String, f64)> = self
            .usage
            .keys()
            .map(|id| (id, self.frecency(id, now)))
            .filter(|(_, f)| *f >= TOP_PICK_MIN)
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        ranked.into_iter().take(limit).map(|(id, _)| id.clone()).collect()
    }

    fn forget_stale(&mut self, now: u64) {
        let stale: Vec<String> =
            self.usage.keys().filter(|id| self.frecency(id, now) < FORGET_BELOW).cloned().collect();
        for id in stale {
            self.usage.remove(&id);
        }
    }
}

fn decay(elapsed_secs: u64) -> f64 {
    0.5_f64.powf(elapsed_secs as f64 / (HALF_LIFE_DAYS * 86_400.0))
}

/// The state, shared between threads and saved to disk after every change.
pub struct Store {
    path: PathBuf,
    state: Mutex<State>,
}

impl Store {
    /// Load the file. A missing or unreadable file just means starting fresh.
    pub fn load(path: PathBuf) -> Self {
        let state = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|err| {
                warn!("ignoring {}: {err}", path.display());
                State::default()
            }),
            Err(_) => State::default(),
        };
        Store { path, state: Mutex::new(state) }
    }

    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// Forget top picks, ranking boosts and command history. Approved plugin permissions and
    /// whether the welcome was seen are kept. Saved right away.
    pub fn clear(&self) {
        let mut state = self.lock();
        *state = State { approvals: std::mem::take(&mut state.approvals), welcomed: state.welcomed, ..State::default() };
        self.save(&state);
    }

    /// Whether the welcome window was closed before.
    pub fn welcomed(&self) -> bool {
        self.lock().welcomed
    }

    /// Remember that the welcome window was closed, and save.
    pub fn set_welcomed(&self) {
        let mut state = self.lock();
        if !state.welcomed {
            state.welcomed = true;
            self.save(&state);
        }
    }

    fn save(&self, state: &State) {
        if let Err(err) = save(&self.path, state) {
            warn!("could not save {}: {err}", self.path.display());
        }
    }

    /// The permissions approved for a plugin, if any.
    pub fn approval(&self, key: &str) -> Option<Vec<String>> {
        self.lock().approvals.get(key).cloned()
    }

    /// Remember that these permissions were approved for a plugin, and save.
    pub fn approve(&self, key: &str, names: Vec<String>) {
        let mut state = self.lock();
        state.approvals.insert(key.to_string(), names);
        self.save(&state);
    }

    /// Forget the approval of a plugin, so it asks again before its next run.
    pub fn revoke(&self, key: &str) {
        let mut state = self.lock();
        if state.approvals.remove(key).is_some() {
            self.save(&state);
        }
    }

    /// Remember that `id` was run with `query` typed, and save.
    pub fn record(&self, id: &str, query: &str) {
        let now = unix_now();
        let mut state = self.lock();
        state.record(id, now);
        state.push_history(id, query);
        state.forget_stale(now);
        self.save(&state);
    }
}

/// Write to a temporary file and rename it, so a crash never leaves a half-written file.
fn save(path: &Path, state: &State) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(state).map_err(std::io::Error::other)?)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;

    #[test]
    fn picks_fade_with_a_half_life() {
        let mut state = State::default();
        state.record("app:a", 0);
        assert!((state.frecency("app:a", 0) - 1.0).abs() < 1e-9);
        let after = state.frecency("app:a", 14 * DAY);
        assert!((after - 0.5).abs() < 1e-6, "{after}");
        assert_eq!(state.frecency("app:never", 0), 0.0);
    }

    #[test]
    fn repeated_picks_add_up_but_recent_ones_count_more() {
        let mut often = State::default();
        for _ in 0..10 {
            often.record("a", 100 * DAY);
        }
        let mut once = State::default();
        once.record("a", 100 * DAY);
        assert!(often.frecency("a", 100 * DAY) > 9.9);
        assert!(often.boost("a", 100 * DAY) > once.boost("a", 100 * DAY));

        let mut old = State::default();
        for _ in 0..10 {
            old.record("a", 0);
        }
        assert!(old.frecency("a", 100 * DAY) < once.frecency("a", 100 * DAY));
    }

    #[test]
    fn boost_is_capped_and_zero_for_unused() {
        let mut state = State::default();
        assert_eq!(state.boost("a", 0), 0);
        for _ in 0..100_000 {
            state.record("a", 0);
        }
        assert_eq!(state.boost("a", 0), MAX_BOOST as i64);
    }

    #[test]
    fn top_lists_the_most_used_and_skips_faded_ones() {
        let mut state = State::default();
        for _ in 0..3 {
            state.record("b", 60 * DAY);
        }
        state.record("a", 60 * DAY);
        state.record("old", 0);
        assert_eq!(state.top(60 * DAY, 5), ["b", "a"]);
        assert_eq!(state.top(60 * DAY, 1), ["b"]);
    }

    #[test]
    fn state_survives_a_restart_and_forgets_ancient_entries() {
        let dir = std::env::temp_dir().join(format!("keydeck-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("state.json");

        let store = Store::load(path.clone());
        store.record("app:chrome", "chrome");
        store.record("app:chrome", "chr");
        drop(store);

        let again = Store::load(path.clone());
        assert!(again.lock().frecency("app:chrome", unix_now()) > 1.9);
        assert_eq!(again.lock().recent_queries(5), ["chr", "chrome"]);

        // An entry from long ago is dropped on the next save.
        again.lock().usage.insert("ancient".into(), Usage { score: 1.0, last: 1 });
        again.record("app:other", "other");
        assert!(!again.lock().usage.contains_key("ancient"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_forgets_usage_and_history_and_stays_forgotten() {
        let dir = std::env::temp_dir().join(format!("keydeck-state-clear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("state.json");

        let store = Store::load(path.clone());
        store.record("app:chrome", "chrome");
        assert!(!store.lock().top(unix_now(), 5).is_empty());
        store.clear();
        assert!(store.lock().top(unix_now(), 5).is_empty());
        assert!(store.lock().last_command().is_none());

        let again = Store::load(path);
        assert!(again.lock().top(unix_now(), 5).is_empty());
        assert!(again.lock().recent_queries(5).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_keeps_order_skips_repeats_and_is_capped() {
        let mut state = State::default();
        assert!(state.last_command().is_none());
        state.push_history("plugin:echo", "echo one");
        state.push_history("plugin:echo", "echo one");
        state.push_history("app:chrome", " chrome ");
        state.push_history("plugin:echo", "echo one");
        state.push_history("plugin:echo", "   ");

        assert_eq!(state.last_command().unwrap().id, "plugin:echo");
        // Newest first, and "echo one" appears once even though it was run twice.
        assert_eq!(state.recent_queries(10), ["echo one", "chrome"]);
        assert_eq!(state.recent_queries(1), ["echo one"]);

        for i in 0..(MAX_HISTORY + 20) {
            state.push_history("plugin:echo", &format!("echo {i}"));
        }
        assert_eq!(state.history.len(), MAX_HISTORY);
        assert_eq!(state.last_command().unwrap().query, format!("echo {}", MAX_HISTORY + 19));
    }

    #[test]
    fn a_broken_file_means_a_fresh_start() {
        let dir = std::env::temp_dir().join(format!("keydeck-state-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        std::fs::write(&path, "{ nope").unwrap();
        assert_eq!(Store::load(path).lock().top(unix_now(), 5).len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn approvals_are_saved_and_survive_clearing_history() {
        let path = std::env::temp_dir().join(format!("keydeck-approvals-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let store = Store::load(path.clone());
        store.record("plugin:echo", "echo hi");
        store.approve("c:\\plugins\\a.js", vec!["shell".into()]);
        store.clear();
        assert_eq!(store.lock().last_command(), None);

        let again = Store::load(path.clone());
        assert_eq!(again.approval("c:\\plugins\\a.js"), Some(vec!["shell".to_string()]));
        again.revoke("c:\\plugins\\a.js");
        assert_eq!(Store::load(path.clone()).approval("c:\\plugins\\a.js"), None);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn welcome_shows_on_a_fresh_install_until_it_is_closed() {
        let path = std::env::temp_dir().join(format!("keydeck-welcome-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let store = Store::load(path.clone());
        assert!(!store.welcomed());
        store.set_welcomed();
        store.clear();
        assert!(store.welcomed(), "clearing history keeps it");
        assert!(Store::load(path.clone()).welcomed());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn welcome_stays_hidden_after_updating_from_a_version_without_it() {
        let path = std::env::temp_dir().join(format!("keydeck-welcome-old-{}.json", std::process::id()));
        std::fs::write(&path, r#"{"usage":{},"history":[],"approvals":{}}"#).unwrap();
        assert!(Store::load(path.clone()).welcomed());
        let _ = std::fs::remove_file(&path);
    }
}
