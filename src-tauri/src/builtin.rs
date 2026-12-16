//! Commands that are part of KeyDeck itself (the same ones as in the tray menu). They are
//! matched by whole words (`conf` finds "config", `chrome` does not) and always rank above
//! plugins and apps, so they never get lost between unrelated results.

use std::collections::HashMap;

use tauri::{AppHandle, Manager};

use crate::catalog::{Candidate, Kind, SearchHit};
use crate::apps::AppIndex;
use crate::config;
use crate::plugins::Registry;
use crate::state::Store;
use crate::query::{strip_command_prefix, text_after_words, tokenize};
use crate::toast::{self, Kind as ToastKind, Toast};
use crate::tray;

pub const ID_PREFIX: &str = "builtin:";
const ALIAS_USAGE: &str = "alias <name> <command>, e.g. alias dr docker restart";
const UNALIAS_USAGE: &str = "unalias <name>, e.g. unalias dr";
/// Far above any match score or frecency boost, so these always come first.
const BIAS: i32 = 10_000;

/// (name, title, description, words the command is found by)
const COMMANDS: &[(&str, &str, &str, &str)] = &[
    ("alias", "KeyDeck: Add alias", ALIAS_USAGE, "alias aliases shortcut shortcuts create add new"),
    ("unalias", "KeyDeck: Remove alias", UNALIAS_USAGE, "unalias remove delete rm shortcut shortcuts"),
    ("config", "KeyDeck: Open config file", "Hotkey and aliases, in Notepad", "config configuration hotkey open file json"),
    ("reload", "KeyDeck: Reload config", "Apply changes made to config.json", "reload apply config configuration"),
    ("refresh", "KeyDeck: Refresh apps", "Look for newly installed apps and programs now", "refresh rescan reindex update apps applications programs index"),
    ("clear", "KeyDeck: Clear history", "Forget command history and your frequently used list", "clear history reset forget erase usage frequent recent"),
    ("plugins", "KeyDeck: Open plugins folder", "Where your plugins live", "plugins plugin folder directory open scripts"),
    ("logs", "KeyDeck: View logs", "Open the log folder", "logs log view open debug folder"),
    ("settings", "KeyDeck: Settings", "Change the hotkey, plugins, aliases and more", "settings preferences options"),
    ("welcome", "KeyDeck: Welcome tour", "How KeyDeck works, and change the hotkey", "welcome tour intro introduction help guide"),
    ("update", "KeyDeck: Check for updates", "Download and install a newer version", "update updates upgrade version check"),
    ("autostart", "KeyDeck: Toggle launch at login", "Start KeyDeck when Windows starts", "autostart startup login launch boot toggle"),
    ("quit", "KeyDeck: Quit", "Exit KeyDeck completely", "quit exit close stop shutdown"),
];

/// The commands, for the query being typed: the alias commands preview what they would do.
pub fn candidates(query: &str, aliases: &HashMap<String, String>) -> Vec<Candidate> {
    COMMANDS
        .iter()
        .map(|(name, title, description, words)| {
            let description = match *name {
                "alias" => match parse_alias(query) {
                    Some((alias, command)) => format!("Add alias {alias} \u{2192} {command}"),
                    None => description.to_string(),
                },
                "unalias" => match parse_unalias(query) {
                    Some(alias) => match aliases.get(&alias) {
                        Some(command) => format!("Remove alias {alias} \u{2192} {command}"),
                        None => format!("There is no alias called {alias}"),
                    },
                    None => description.to_string(),
                },
                _ => description.to_string(),
            };
            Candidate {
                id: format!("{ID_PREFIX}{name}"),
                kind: Kind::Builtin,
                title: title.to_string(),
                description,
                label: "keydeck".to_string(),
                // Every command also answers to "keydeck".
                haystack: format!("keydeck {words}"),
                // The alias commands take the rest of the line; the others take nothing.
                command_words: usize::from(matches!(*name, "alias" | "unalias")),
                bias: BIAS,
                strict: true,
                params: Vec::new(),
            }
        })
        .collect()
}

/// The name and command from `alias <name> <command...>`, if the query has both.
fn parse_alias(query: &str) -> Option<(String, String)> {
    let name = tokenize(strip_command_prefix(query)).into_iter().nth(1)?;
    let command = text_after_words(query, 2);
    (!command.is_empty()).then(|| (name.to_lowercase(), command.to_string()))
}

/// Prefix of the ids of the rows listed by `aliases`.
pub const ALIAS_ROW_PREFIX: &str = "alias:";
/// The row shown by `aliases` when there are none. Choosing it does nothing.
pub const NO_ALIASES_ID: &str = "alias-none";

/// The rows for the `aliases` command: one per alias, which runs what the alias stands for. Any
/// words after `aliases` narrow the list. `None` if the query is not the `aliases` command.
pub fn alias_hits(query: &str, aliases: &HashMap<String, String>) -> Option<Vec<SearchHit>> {
    let words: Vec<String> = tokenize(strip_command_prefix(query)).iter().map(|w| w.to_lowercase()).collect();
    let (first, filter) = words.split_first()?;
    if first != "aliases" {
        return None;
    }

    let mut rows: Vec<(&String, &String)> = aliases
        .iter()
        .filter(|(name, command)| {
            filter.iter().all(|f| name.contains(f.as_str()) || command.to_lowercase().contains(f.as_str()))
        })
        .collect();
    rows.sort();

    if rows.is_empty() {
        let (title, description) = if aliases.is_empty() {
            ("No aliases yet", "Add one with: alias dr docker restart")
        } else {
            ("No alias matches", "Type aliases alone to see all of them")
        };
        return Some(vec![SearchHit {
            id: NO_ALIASES_ID.to_string(),
            kind: Kind::Alias,
            title: title.to_string(),
            description: description.to_string(),
            label: "alias".to_string(),
            params: Vec::new(),
            given: 0,
        }]);
    }
    Some(
        rows.into_iter()
            .map(|(name, command)| SearchHit {
                id: format!("{ALIAS_ROW_PREFIX}{name}"),
                kind: Kind::Alias,
                title: format!("{name} \u{2192} {command}"),
                description: "Alias. Press Enter to run it".to_string(),
                label: "alias".to_string(),
                params: Vec::new(),
                given: 0,
            })
            .collect(),
    )
}

/// The alias name from `unalias <name>` (also `remove alias <name>`, `delete <name>`).
fn parse_unalias(query: &str) -> Option<String> {
    let mut words = tokenize(strip_command_prefix(query)).into_iter().skip(1);
    let first = words.next()?;
    let name = if first.eq_ignore_ascii_case("alias") { words.next()? } else { first };
    Some(name.to_lowercase())
}

fn remove_alias(app: &AppHandle, query: &str) {
    let Some(name) = parse_unalias(query) else {
        toast::show(
            app,
            Toast { kind: ToastKind::Warning, title: "Remove an alias".into(), body: UNALIAS_USAGE.into() },
        );
        return;
    };

    match config::remove_alias(&config::config_path(), &name) {
        Ok(Some(old)) => {
            crate::reload_config(app, false);
            toast::show(
                app,
                Toast {
                    kind: ToastKind::Success,
                    title: "Alias removed".into(),
                    body: format!("{name} \u{2192} {old}"),
                },
            );
        }
        Ok(None) => toast::show(
            app,
            Toast {
                kind: ToastKind::Warning,
                title: "No such alias".into(),
                body: format!("There is no alias called {name}."),
            },
        ),
        Err(message) => {
            log::warn!("{message}");
            toast::show(
                app,
                Toast { kind: ToastKind::Error, title: "Could not remove alias".into(), body: message },
            );
        }
    }
}

/// The title of a plugin, app or program that is called `name`, which an alias with that name
/// would hide.
fn shadowed_by(app: &AppHandle, name: &str) -> Option<String> {
    let plugins = app.try_state::<Registry>().map(|r| r.candidates()).unwrap_or_default();
    let apps = app.try_state::<AppIndex>();
    let apps = apps.as_ref().map(|a| a.entries());
    let all = plugins.iter().chain(apps.iter().flat_map(|entries| entries.iter().map(|e| &e.candidate)));
    find_named(all, name)
}

fn find_named<'a>(candidates: impl Iterator<Item = &'a Candidate>, name: &str) -> Option<String> {
    candidates
        .filter(|c| matches!(c.kind, Kind::Plugin | Kind::App | Kind::Exe))
        .find(|c| c.label.eq_ignore_ascii_case(name) || c.title.eq_ignore_ascii_case(name))
        .map(|c| c.title.clone())
}

fn add_alias(app: &AppHandle, query: &str) {
    // `alias remove dr` means "remove", not "make remove an alias for dr".
    let first = tokenize(strip_command_prefix(query)).into_iter().nth(1).unwrap_or_default();
    if ["remove", "delete", "rm"].iter().any(|word| first.eq_ignore_ascii_case(word)) {
        let rest = text_after_words(query, 2);
        return remove_alias(app, &format!("unalias {rest}"));
    }

    let Some((name, command)) = parse_alias(query) else {
        toast::show(
            app,
            Toast { kind: ToastKind::Warning, title: "Add an alias".into(), body: ALIAS_USAGE.into() },
        );
        return;
    };

    match config::set_alias(&config::config_path(), &name, &command) {
        Ok(previous) => {
            // Apply it right away; this also reports anything else wrong in the file.
            crate::reload_config(app, false);
            let (title, mut body) = match previous {
                Some(old) => ("Alias updated", format!("{name} \u{2192} {command}\nwas: {old}")),
                None => ("Alias added", format!("{name} \u{2192} {command}")),
            };
            if let Some(hidden) = shadowed_by(app, &name) {
                body.push_str(&format!(
                    "\nHeads up: \"{name}\" is also the name of {hidden}. Typing exactly that now runs the alias instead."
                ));
            }
            toast::show(app, Toast { kind: ToastKind::Success, title: title.into(), body });
        }
        Err(message) => {
            log::warn!("{message}");
            toast::show(
                app,
                Toast { kind: ToastKind::Error, title: "Could not add alias".into(), body: message },
            );
        }
    }
}

/// Run the built-in command called `name` (the part of its id after `builtin:`). `query` is what
/// was typed, for commands that take text.
pub fn run(app: &AppHandle, name: &str, query: &str) {
    match name {
        "alias" => add_alias(app, query),
        "unalias" => remove_alias(app, query),
        "config" => tray::open_config(),
        "reload" => crate::reload_config(app, true),
        "refresh" => crate::refresh_apps_now(app),
        "clear" => {
            if let Some(store) = app.try_state::<Store>() {
                store.clear();
            }
            toast::show(
                app,
                Toast {
                    kind: ToastKind::Success,
                    title: "History cleared".into(),
                    body: "Command history and the frequently used list were reset.".into(),
                },
            );
        }
        "plugins" => tray::open_plugins_folder(app),
        "logs" => tray::open_logs(app),
        "autostart" => tray::toggle_autostart(app),
        "update" => crate::updates::check(app, true),
        "settings" => crate::settings::open(app, "general"),
        "welcome" => crate::welcome::open(app),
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
        let all = candidates(query, &HashMap::new());
        rank(all.iter(), query, &State::default(), 0).into_iter().map(|h| h.id).collect()
    }

    #[test]
    fn every_command_has_a_handler_name_and_a_unique_id() {
        let all = candidates("", &HashMap::new());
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
        assert_eq!(ids("settings"), ["builtin:settings"]);
        assert_eq!(ids("quit"), ["builtin:quit"]);
        assert_eq!(ids("open plugins"), ["builtin:plugins"]);
        // A whole-word match beats a word start: "log" is "logs" before it is "login".
        assert_eq!(ids("log"), ["builtin:logs", "builtin:autostart"]);
    }

    #[test]
    fn the_alias_command_takes_the_rest_of_the_line_and_previews_it() {
        assert_eq!(ids("alias"), ["builtin:alias"]);
        assert_eq!(ids("alias dr docker restart"), ["builtin:alias"]);
        assert_eq!(ids("> alias g search github"), ["builtin:alias"]);
        // Other commands are not dragged in by the extra words.
        assert!(ids("alias dr config").iter().all(|id| id == "builtin:alias"));

        assert_eq!(parse_alias("alias DR docker restart"), Some(("dr".into(), "docker restart".into())));
        assert_eq!(parse_alias("alias say echo \"hi there\""), Some(("say".into(), "echo \"hi there\"".into())));
        assert_eq!(parse_alias("alias dr"), None);
        assert_eq!(parse_alias("alias"), None);

        let preview = candidates("alias dr docker restart", &HashMap::new());
        let alias = preview.iter().find(|c| c.id == "builtin:alias").unwrap();
        assert!(alias.description.contains("dr") && alias.description.contains("docker restart"));
        let usage = candidates("alias", &HashMap::new());
        assert_eq!(usage.iter().find(|c| c.id == "builtin:alias").unwrap().description, ALIAS_USAGE);
    }

    #[test]
    fn unalias_names_the_alias_however_it_is_asked_for() {
        assert_eq!(parse_unalias("unalias DR"), Some("dr".into()));
        assert_eq!(parse_unalias("remove alias dr"), Some("dr".into()));
        assert_eq!(parse_unalias("delete dr"), Some("dr".into()));
        assert_eq!(parse_unalias("unalias"), None);
        assert_eq!(parse_unalias("remove alias"), None);

        assert_eq!(ids("unalias dr"), ["builtin:unalias"]);
        assert_eq!(ids("remove alias dr"), ["builtin:unalias"]);
        // `alias` alone does not drag in the remove command.
        assert_eq!(ids("alias"), ["builtin:alias"]);

        let aliases = HashMap::from([("dr".to_string(), "docker restart".to_string())]);
        let describe = |query: &str| {
            candidates(query, &aliases).into_iter().find(|c| c.id == "builtin:unalias").unwrap().description
        };
        assert!(describe("unalias dr").contains("docker restart"));
        assert!(describe("unalias nope").contains("no alias called nope"));
        assert_eq!(describe("unalias"), UNALIAS_USAGE);
    }

    #[test]
    fn aliases_lists_them_and_narrows_by_name_or_command() {
        let aliases = HashMap::from([
            ("dr".to_string(), "docker restart".to_string()),
            ("np".to_string(), "notepad".to_string()),
            ("g".to_string(), "search github".to_string()),
        ]);
        let titles = |query: &str| -> Vec<String> {
            alias_hits(query, &aliases).unwrap().into_iter().map(|h| h.title).collect()
        };
        assert_eq!(titles("aliases"), ["dr \u{2192} docker restart", "g \u{2192} search github", "np \u{2192} notepad"]);
        assert_eq!(titles("> ALIASES np"), ["np \u{2192} notepad"]);
        assert_eq!(titles("aliases docker"), ["dr \u{2192} docker restart"]);

        let hits = alias_hits("aliases", &aliases).unwrap();
        assert_eq!(hits[0].id, "alias:dr");
        assert!(hits.iter().all(|h| h.kind == Kind::Alias));

        // Nothing to show: one row that explains, and that does nothing when chosen.
        assert_eq!(alias_hits("aliases zzz", &aliases).unwrap()[0].id, NO_ALIASES_ID);
        let none = alias_hits("aliases", &HashMap::new()).unwrap();
        assert_eq!((none.len(), none[0].id.as_str()), (1, NO_ALIASES_ID));

        // Only the exact word `aliases` is the command; `alias` and others are not.
        assert!(alias_hits("alias dr x", &aliases).is_none());
        assert!(alias_hits("alia", &aliases).is_none());
        assert!(alias_hits("", &aliases).is_none());
    }

    #[test]
    fn find_named_spots_what_an_alias_would_hide() {
        let item = |id: &str, kind, title: &str, label: &str| Candidate {
            id: id.into(),
            kind,
            title: title.into(),
            description: String::new(),
            label: label.into(),
            haystack: String::new(),
            command_words: 0,
            bias: 0,
            strict: false,
            params: Vec::new(),
        };
        let all = [
            item("plugin:echo", Kind::Plugin, "Echo Command", "echo"),
            item("app:code", Kind::App, "Code", ""),
            item("exe:git", Kind::Exe, "git", ""),
            item("builtin:quit", Kind::Builtin, "quit", "keydeck"),
        ];
        assert_eq!(find_named(all.iter(), "ECHO"), Some("Echo Command".into()));
        assert_eq!(find_named(all.iter(), "code"), Some("Code".into()));
        assert_eq!(find_named(all.iter(), "git"), Some("git".into()));
        assert_eq!(find_named(all.iter(), "dr"), None);
        // KeyDeck's own commands are not "hidden" by an alias.
        assert_eq!(find_named(all.iter(), "quit"), None);
    }

    #[test]
    fn refresh_is_found_by_its_own_words_and_not_confused_with_reload() {
        assert_eq!(ids("refresh"), ["builtin:refresh"]);
        assert_eq!(ids("upgrade"), ["builtin:update"]);
        assert_eq!(ids("preferences"), ["builtin:settings"]);
        assert_eq!(ids("rescan apps"), ["builtin:refresh"]);
        assert_eq!(ids("reload"), ["builtin:reload"]);
    }

    #[test]
    fn clear_history_is_found_by_its_words() {
        assert_eq!(ids("clear history"), ["builtin:clear"]);
        assert_eq!(ids("reset"), ["builtin:clear"]);
        assert_eq!(ids("history"), ["builtin:clear"]);
    }

    #[test]
    fn unrelated_queries_do_not_match_by_scattered_letters() {
        // A fuzzy match would find "chrome" inside "keydeck reload config ..."; these must not.
        for query in ["chrome", "calc", "dckr rstrt", "vs code", "git status"] {
            assert!(ids(query).is_empty(), "{query}: {:?}", ids(query));
        }
    }
}
