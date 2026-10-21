//! Commands that are part of KeyDeck itself (the same ones as in the tray menu). They are
//! matched by whole words (`conf` finds "config", `chrome` does not) and always rank above
//! plugins and apps, so they never get lost between unrelated results.

use tauri::AppHandle;

use crate::catalog::{Candidate, Kind};
use crate::tray;

pub const ID_PREFIX: &str = "builtin:";
/// Far above any match score or frecency boost, so these always come first.
const BIAS: i32 = 10_000;

/// (name, title, description, words the command is found by)
const COMMANDS: &[(&str, &str, &str, &str)] = &[
    ("config", "KeyDeck: Open config file", "Hotkey and aliases, in Notepad", "config configuration settings preferences options hotkey aliases open file"),
    ("reload", "KeyDeck: Reload config", "Apply changes made to config.json", "reload refresh apply config configuration settings"),
    ("plugins", "KeyDeck: Open plugins folder", "Where your plugins live", "plugins plugin folder directory open scripts"),
    ("logs", "KeyDeck: View logs", "Open the log folder", "logs log view open debug folder"),
    ("autostart", "KeyDeck: Toggle launch at login", "Start KeyDeck when Windows starts", "autostart startup login launch boot toggle"),
    ("quit", "KeyDeck: Quit", "Exit KeyDeck completely", "quit exit close stop shutdown"),
];

pub fn candidates() -> Vec<Candidate> {
    COMMANDS
        .iter()
        .map(|(name, title, description, words)| Candidate {
            id: format!("{ID_PREFIX}{name}"),
            kind: Kind::Builtin,
            title: title.to_string(),
            description: description.to_string(),
            label: "keydeck".to_string(),
            // Every command also answers to "keydeck".
            haystack: format!("keydeck {words}"),
            command_words: 0,
            bias: BIAS,
            strict: true,
        })
        .collect()
}

/// Run the built-in command called `name` (the part of its id after `builtin:`).
pub fn run(app: &AppHandle, name: &str) {
    match name {
        "config" => tray::open_config(),
        "reload" => crate::reload_config(app, true),
        "plugins" => tray::open_plugins_folder(app),
        "logs" => tray::open_logs(app),
        "autostart" => tray::toggle_autostart(app),
        "quit" => tray::quit_app(app),
        other => log::warn!("unknown built-in command: {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::rank;
    use crate::state::State;

    fn ids(query: &str) -> Vec<String> {
        let all = candidates();
        rank(all.iter(), query, &State::default(), 0).into_iter().map(|h| h.id).collect()
    }

    #[test]
    fn every_command_has_a_handler_name_and_a_unique_id() {
        let all = candidates();
        let mut seen = std::collections::HashSet::new();
        for c in &all {
            assert!(seen.insert(c.id.clone()), "duplicate {}", c.id);
            assert!(c.id.starts_with(ID_PREFIX));
        }
        assert_eq!(all.len(), COMMANDS.len());
    }

    #[test]
    fn commands_are_found_by_the_start_of_their_words() {
        assert_eq!(ids("config"), ["builtin:config", "builtin:reload"]);
        assert_eq!(ids("conf"), ["builtin:config", "builtin:reload"]);
        assert_eq!(ids("settings"), ["builtin:config", "builtin:reload"]);
        assert_eq!(ids("quit"), ["builtin:quit"]);
        assert_eq!(ids("open plugins"), ["builtin:plugins"]);
        // A whole-word match beats a word start: "log" is "logs" before it is "login".
        assert_eq!(ids("log"), ["builtin:logs", "builtin:autostart"]);
    }

    #[test]
    fn unrelated_queries_do_not_match_by_scattered_letters() {
        // A fuzzy match would find "chrome" inside "keydeck reload config ..."; these must not.
        for query in ["chrome", "calc", "dckr rstrt", "vs code", "git status"] {
            assert!(ids(query).is_empty(), "{query}: {:?}", ids(query));
        }
    }
}
