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
}

impl Default for Config {
    fn default() -> Self {
        Config { hotkey: DEFAULT_HOTKEY.to_string(), aliases: BTreeMap::new() }
    }
}

/// The usable aliases (names lowercased, so they match however you type them) and a message for
/// each one that was left out.
pub fn alias_map(config: &Config) -> (HashMap<String, String>, Vec<String>) {
    let mut map = HashMap::new();
    let mut problems = Vec::new();
    for (name, command) in &config.aliases {
        let (key, command) = (name.trim().to_lowercase(), command.trim());
        if key.is_empty() || key.contains(char::is_whitespace) || key.starts_with('>') {
            problems.push(format!("Alias \"{name}\" is ignored: a name must be a single word."));
        } else if command.is_empty() {
            problems.push(format!("Alias \"{name}\" is ignored: it has no command."));
        } else {
            map.insert(key, command.to_string());
        }
    }
    (map, problems)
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
    fn hotkeys_are_validated() {
        assert!(parse_hotkey("Alt+Space").is_ok());
        assert!(parse_hotkey(" ctrl+shift+k ").is_ok());
        assert!(parse_hotkey("Space").is_err(), "no modifier");
        assert!(parse_hotkey("Alt+Banana").is_err());
        assert!(parse_hotkey("").is_err());
    }
}
