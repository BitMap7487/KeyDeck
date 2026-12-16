//! User settings, read from `%APPDATA%\KeyDeck\config.json`. The file is created with the
//! defaults the first time KeyDeck starts, and every key is optional.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri_plugin_global_shortcut::Shortcut;

pub const DEFAULT_HOTKEY: &str = "Alt+Space";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    /// Global shortcut that toggles the launcher, e.g. `Alt+Space` or `Ctrl+Shift+K`.
    pub hotkey: String,
    /// Short names for longer commands, e.g. `"dr": "docker restart"`. Typing `dr web` then runs
    /// `docker restart web`.
    pub aliases: BTreeMap<String, String>,
    /// Offer programs found on `PATH` (like `git` or `ping`) next to your apps. Turn off if they
    /// get in the way.
    pub path_programs: bool,
    /// Names of apps and programs to leave out of the results. `*` matches any run of
    /// characters, e.g. `"git-*"`. Not case-sensitive.
    pub hide: Vec<String>,
    /// Keywords that open a URL, e.g. `"g": "https://www.google.com/search?q={query}"`.
    pub quicklinks: BTreeMap<String, String>,
    /// Triggers of plugins that are switched off: they stay in the folder but never show up.
    pub disabled_plugins: Vec<String>,
    /// Look for a newer KeyDeck when it starts.
    pub check_updates: bool,
    /// Find files and folders with `f <name>`, and offer that under every search.
    pub file_search: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            hotkey: DEFAULT_HOTKEY.to_string(),
            aliases: BTreeMap::new(),
            path_programs: true,
            hide: Vec::new(),
            quicklinks: crate::links::defaults(),
            disabled_plugins: Vec::new(),
            check_updates: true,
            file_search: true,
        }
    }
}

/// A usable alias: the name lowercased (so it matches however you type it) and the trimmed
/// command, or why it cannot be used.
fn check_alias(name: &str, command: &str) -> Result<(String, String), String> {
    let (key, command) = (name.trim().to_lowercase(), command.trim());
    if key.is_empty() || key.contains(char::is_whitespace) || key.starts_with('>') {
        Err(format!("Alias \"{name}\" is ignored: a name must be a single word."))
    } else if command.is_empty() {
        Err(format!("Alias \"{name}\" is ignored: it has no command."))
    } else {
        Ok((key, command.to_string()))
    }
}

/// The usable aliases and a message for each one that was left out.
pub fn alias_map(config: &Config) -> (HashMap<String, String>, Vec<String>) {
    let mut map = HashMap::new();
    let mut problems = Vec::new();
    for (name, command) in &config.aliases {
        match check_alias(name, command) {
            Ok((key, command)) => {
                map.insert(key, command);
            }
            Err(problem) => problems.push(problem),
        }
    }
    (map, problems)
}

/// Read config.json as JSON, let `change` edit its `aliases` object, and save it again if
/// `change` says it changed something. Everything else in the file is kept. The file is only
/// touched if it is valid JSON, so a typo you are in the middle of fixing is never overwritten.
/// Returns `None` when there is no file and `create` is false.
fn edit_aliases<T>(
    path: &Path,
    create: bool,
    change: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>) -> (T, bool),
) -> Result<Option<T>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound && create => "{}".to_string(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("Could not read {}: {err}", path.display())),
    };
    let mut root: serde_json::Value = serde_json::from_str(&text)
        .map_err(|err| format!("{} is not valid JSON ({err}). Fix it first.", path.display()))?;
    let aliases = root
        .as_object_mut()
        .ok_or_else(|| format!("{} must contain a JSON object.", path.display()))?
        .entry("aliases")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| "\"aliases\" in config.json must be an object.".to_string())?;

    let (result, changed) = change(aliases);
    if changed {
        let mut out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
        out.push('\n');
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, out)
            .and_then(|()| std::fs::rename(&tmp, path))
            .map_err(|err| format!("Could not save {}: {err}", path.display()))?;
    }
    Ok(Some(result))
}

/// Keys of `aliases` that are the same name as `key` (ignoring case and spaces around it).
fn matching_keys(aliases: &serde_json::Map<String, serde_json::Value>, key: &str) -> Vec<String> {
    aliases.keys().filter(|k| k.trim().to_lowercase() == key).cloned().collect()
}

/// Add or change one alias in the config file. Returns the command the alias had before, if it
/// existed.
pub fn set_alias(path: &Path, name: &str, command: &str) -> Result<Option<String>, String> {
    let (key, command) = check_alias(name, command).map_err(|e| e.replace(" is ignored", " cannot be added"))?;
    let previous = edit_aliases(path, true, |aliases| {
        // An existing alias may be spelled with other capitals; replace it rather than add a twin.
        let mut previous = None;
        for old in matching_keys(aliases, &key) {
            previous = aliases.remove(&old).and_then(|v| v.as_str().map(str::to_string));
        }
        aliases.insert(key, serde_json::Value::String(command));
        (previous, true)
    })?;
    Ok(previous.flatten())
}

/// Remove an alias from the config file. Returns the command it had, or `None` if there was no
/// such alias (the file is left alone then).
pub fn remove_alias(path: &Path, name: &str) -> Result<Option<String>, String> {
    let key = name.trim().to_lowercase();
    let removed = edit_aliases(path, false, |aliases| {
        let found = matching_keys(aliases, &key);
        let mut previous = None;
        for old in &found {
            previous = aliases.remove(old).map(|v| v.as_str().unwrap_or_default().to_string());
        }
        (previous, !found.is_empty())
    })?;
    Ok(removed.flatten())
}

/// A config plus anything the user should be told about it.
#[derive(Debug)]
pub struct Loaded {
    pub config: Config,
    pub warning: Option<String>,
}

/// `%APPDATA%\KeyDeck\config.json`, or `KEYDECK_CONFIG` if set.
pub fn config_path() -> PathBuf {
    if let Some(path) = std::env::var_os("KEYDECK_CONFIG") {
        return PathBuf::from(path);
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_default();
    base.join("KeyDeck").join("config.json")
}

/// Read the config. A missing file is created with the defaults; a broken one falls back to the
/// defaults and says why, so a typo never stops KeyDeck from starting.
pub fn load(path: &Path) -> Loaded {
    match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<Config>(&text) {
            Ok(config) => Loaded { config, warning: None },
            Err(err) => Loaded {
                config: Config::default(),
                warning: Some(format!(
                    "Could not read {}: {err}. Using the default settings.",
                    path.display()
                )),
            },
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let config = Config::default();
            let warning = write_default(path, &config).err().map(|e| {
                format!("Could not create {}: {e}", path.display())
            });
            Loaded { config, warning }
        }
        Err(err) => Loaded {
            config: Config::default(),
            warning: Some(format!("Could not read {}: {err}. Using the default settings.", path.display())),
        },
    }
}

/// Save the settings screen's config. Keys KeyDeck does not know are kept, and a file that is not
/// valid JSON is left alone, so a typo you are fixing by hand is never overwritten.
pub fn save(path: &Path, config: &Config) -> Result<(), String> {
    parse_hotkey(&config.hotkey).map_err(|reason| format!("\"{}\" cannot be the hotkey: {reason}.", config.hotkey))?;
    let mut root = match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<serde_json::Value>(&text)
            .map_err(|err| format!("{} is not valid JSON ({err}). Fix it first.", path.display()))?,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(err) => return Err(format!("Could not read {}: {err}", path.display())),
    };
    let object = root.as_object_mut().ok_or_else(|| format!("{} must contain a JSON object.", path.display()))?;
    if let serde_json::Value::Object(fields) = serde_json::to_value(config).map_err(|e| e.to_string())? {
        object.extend(fields);
    }
    let mut out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    out.push('\n');
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, out)
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|err| format!("Could not save {}: {err}", path.display()))
}

fn write_default(path: &Path, config: &Config) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut text = serde_json::to_string_pretty(config).map_err(std::io::Error::other)?;
    text.push('\n');
    std::fs::write(path, text)
}

/// Turn the configured text into a shortcut. Needs at least one modifier, so a typo such as
/// `Space` can never grab a plain key from every other program.
pub fn parse_hotkey(text: &str) -> Result<Shortcut, String> {
    let shortcut: Shortcut = text.trim().parse().map_err(|e| format!("{e}"))?;
    if shortcut.mods.is_empty() {
        return Err("it needs a modifier such as Alt, Ctrl or Shift".to_string());
    }
    Ok(shortcut)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("keydeck-config-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("config.json")
    }

    #[test]
    fn missing_file_is_created_with_defaults() {
        let path = temp_file("missing");
        let loaded = load(&path);
        assert_eq!(loaded.config, Config::default());
        assert!(loaded.warning.is_none());
        assert!(path.exists());
        assert_eq!(load(&path).config, Config::default());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn partial_and_unknown_keys_are_fine() {
        let path = temp_file("partial");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{ "hotkey": "Ctrl+Shift+K", "future": 1 }"#).unwrap();
        assert_eq!(load(&path).config.hotkey, "Ctrl+Shift+K");
        std::fs::write(&path, "{}").unwrap();
        assert_eq!(load(&path).config.hotkey, DEFAULT_HOTKEY);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn saving_keeps_unknown_keys_and_refuses_bad_input() {
        let path = temp_file("save");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{ "hotkey": "Alt+Space", "future": 1 }"#).unwrap();
        let mut config = load(&path).config;
        assert!(config.check_updates);
        config.disabled_plugins = vec!["echo".into()];
        config.check_updates = false;
        save(&path, &config).unwrap();
        assert_eq!(load(&path).config, config);
        let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["future"], 1);
        assert_eq!(saved["disabledPlugins"][0], "echo");

        config.hotkey = "Space".into();
        assert!(save(&path, &config).unwrap_err().contains("modifier"));
        std::fs::write(&path, "{ not json").unwrap();
        assert!(save(&path, &Config::default()).unwrap_err().contains("not valid JSON"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn broken_file_falls_back_with_a_warning() {
        let path = temp_file("broken");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ not json").unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.config, Config::default());
        assert!(loaded.warning.unwrap().contains("config.json"));
        // The broken file is left alone for the user to fix.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn aliases_are_read_cleaned_and_validated() {
        let path = temp_file("aliases");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            r#"{ "aliases": { "DR": " docker restart ", "two words": "x", "empty": " ", "g": "g github" } }"#,
        )
        .unwrap();
        let (map, problems) = alias_map(&load(&path).config);
        assert_eq!(map.get("dr").map(String::as_str), Some("docker restart"));
        assert_eq!(map.get("g").map(String::as_str), Some("g github"));
        assert_eq!(map.len(), 2);
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(alias_map(&Config::default()).0.is_empty());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn set_alias_adds_and_updates_and_keeps_the_rest_of_the_file() {
        let path = temp_file("setalias");
        // No file yet: it is created.
        assert_eq!(set_alias(&path, "DR", " docker restart ").unwrap(), None);
        assert_eq!(load(&path).config.aliases.get("dr").map(String::as_str), Some("docker restart"));

        // Other settings and other aliases survive, and unknown keys are not dropped.
        std::fs::write(&path, r#"{ "hotkey": "Ctrl+K", "future": [1, 2], "aliases": { "g": "search github", "Dr": "old" } }"#).unwrap();
        assert_eq!(set_alias(&path, "dr", "docker restart web").unwrap(), Some("old".to_string()));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"future\""), "{text}");
        let config = load(&path).config;
        assert_eq!(config.hotkey, "Ctrl+K");
        assert_eq!(config.aliases.len(), 2, "no twin for Dr/dr: {:?}", config.aliases);
        assert_eq!(config.aliases["dr"], "docker restart web");
        assert_eq!(config.aliases["g"], "search github");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn remove_alias_removes_only_that_alias() {
        let path = temp_file("removealias");
        // No file: nothing to remove, and none is created.
        assert_eq!(remove_alias(&path, "dr").unwrap(), None);
        assert!(!path.exists());

        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{ "hotkey": "Ctrl+K", "aliases": { "dr": "docker restart", "Np": "notepad" } }"#).unwrap();
        assert_eq!(remove_alias(&path, " DR ").unwrap(), Some("docker restart".to_string()));
        assert_eq!(remove_alias(&path, "np").unwrap(), Some("notepad".to_string()));
        assert_eq!(remove_alias(&path, "np").unwrap(), None, "already gone");
        let config = load(&path).config;
        assert!(config.aliases.is_empty());
        assert_eq!(config.hotkey, "Ctrl+K");

        // A broken file is reported and left alone.
        std::fs::write(&path, "{ half typed").unwrap();
        assert!(remove_alias(&path, "dr").unwrap_err().contains("not valid JSON"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ half typed");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn set_alias_refuses_bad_input_and_broken_files_without_touching_them() {
        let path = temp_file("setalias-bad");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ half typed").unwrap();
        assert!(set_alias(&path, "dr", "docker restart").unwrap_err().contains("not valid JSON"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ half typed");

        std::fs::write(&path, "{}").unwrap();
        assert!(set_alias(&path, "two words", "x").is_err());
        assert!(set_alias(&path, "", "x").is_err());
        assert!(set_alias(&path, "dr", "   ").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}");

        std::fs::write(&path, r#"{ "aliases": 5 }"#).unwrap();
        assert!(set_alias(&path, "dr", "x").unwrap_err().contains("must be an object"));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn path_programs_and_hide_default_to_showing_everything() {
        let path = temp_file("filters");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{}").unwrap();
        let config = load(&path).config;
        assert!(config.path_programs);
        assert!(config.hide.is_empty());

        std::fs::write(&path, r#"{ "pathPrograms": false, "hide": ["git-*", "Discord"] }"#).unwrap();
        let config = load(&path).config;
        assert!(!config.path_programs);
        assert_eq!(config.hide, ["git-*", "Discord"]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn file_search_is_on_unless_switched_off() {
        let path = temp_file("files");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{}").unwrap();
        assert!(load(&path).config.file_search);
        std::fs::write(&path, r#"{ "fileSearch": false }"#).unwrap();
        assert!(!load(&path).config.file_search);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn quicklinks_default_to_a_few_searches_and_can_be_replaced() {
        let path = temp_file("quicklinks");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{}").unwrap();
        assert!(load(&path).config.quicklinks.contains_key("g"));

        std::fs::write(&path, r#"{ "quicklinks": { "mdn": "https://developer.mozilla.org/search?q={query}" } }"#).unwrap();
        let links = load(&path).config.quicklinks;
        assert_eq!(links.keys().collect::<Vec<_>>(), ["mdn"]);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn hotkeys_are_validated() {
        assert!(parse_hotkey("Alt+Space").is_ok());
        assert!(parse_hotkey(" ctrl+shift+k ").is_ok());
        assert!(parse_hotkey("Space").is_err(), "no modifier");
        assert!(parse_hotkey("Alt+Banana").is_err());
        assert!(parse_hotkey("").is_err());
    }
}
