//! Everything the launcher can run (plugins, apps, command-line programs) as one list of
//! candidates, and the fuzzy ranking over it.

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use serde::Serialize;

use crate::query::{split_query, strip_command_prefix};
use crate::state::State;

/// Added when the query starts with a plugin's trigger exactly. Fuzzy scores grow with the length
/// of the query, so without it an app whose long name happens to hold the letters of the whole
/// query (`echo hi there` in "Technische ondersteuning") beats the plugin named `echo`. Stays
/// below KeyDeck's own commands.
const EXACT_TRIGGER_BONUS: i64 = 5_000;

pub const MAX_RESULTS: usize = 50;
/// The most programs from `PATH` shown in one result list. There are hundreds of them, and the
/// fourth `git-something` is almost never what you wanted.
pub const MAX_PROGRAM_RESULTS: usize = 3;
/// How many top picks are shown when the input is empty.
pub const TOP_PICKS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Plugin,
    /// A Start Menu shortcut or Store app.
    App,
    /// A program found on `PATH`.
    Exe,
    /// A command that is part of KeyDeck itself.
    Builtin,
    /// "Run the last command" (`!!`).
    History,
    /// One of your aliases, listed by the `aliases` command.
    Alias,
    /// A quick answer: a sum or a unit conversion.
    Answer,
    /// A quicklink: a web search or a bookmarked URL.
    Link,
    /// A file or folder found by file search, or the row that starts one.
    File,
}

/// One thing that can be run.
#[derive(Debug, Clone)]
pub struct Candidate {
    /// Stable identity, e.g. `plugin:echo` or `app:visual studio code`.
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub description: String,
    /// Small label shown at the right of the row (a plugin's trigger).
    pub label: String,
    /// The text the query is matched against.
    pub haystack: String,
    /// How many leading words of the query name this candidate; the rest are its arguments.
    /// `0` means it takes no arguments.
    pub command_words: usize,
    /// Added to the match score, so your own commands win ties and loose `PATH` programs lose.
    pub bias: i32,
    /// Match whole-word starts instead of scattered letters: every word of the query must be the
    /// start of a word in `haystack`. Used for KeyDeck's own commands, which sit above everything
    /// else and so must only match on purpose.
    pub strict: bool,
    /// The arguments it declares, as shown to the user: `<text>`, `[count]`, `<words...>`.
    pub params: Vec<String>,
}

/// What the frontend sees for each search result.
#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub description: String,
    pub label: String,
    /// The declared arguments, for a hint like `base64 <text>`.
    pub params: Vec<String>,
    /// How many arguments the query already has, so the hint shows only the ones still to type.
    pub given: usize,
}

impl Candidate {
    pub fn hit(&self, query: &str) -> SearchHit {
        let given = if self.params.is_empty() { 0 } else { split_query(self.command_words, query).1.len() };
        SearchHit {
            id: self.id.clone(),
            kind: self.kind,
            title: self.title.clone(),
            description: self.description.clone(),
            label: self.label.clone(),
            params: self.params.clone(),
            given,
        }
    }
}

/// Fuzzy-match the query against every candidate, best first. Results you pick often and
/// recently get a boost (see `State::boost`). An empty query gives your top picks instead.
pub fn rank<'a>(
    candidates: impl Iterator<Item = &'a Candidate>,
    query: &str,
    usage: &State,
    now: u64,
) -> Vec<SearchHit> {
    if strip_command_prefix(query).is_empty() {
        return top_picks(candidates, usage, now);
    }

    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut buf = Vec::new();

    let mut scored: Vec<(i64, &Candidate)> = candidates
        .filter_map(|c| {
            let (command, _) = split_query(c.command_words, query);
            if command.is_empty() {
                return None;
            }
            let score = if c.strict {
                strict_score(&command, &c.haystack)?
            } else {
                // Each word of the command is matched independently, so `dckr rstrt` finds
                // `docker restart`.
                let pattern = Pattern::parse(&command, CaseMatching::Ignore, Normalization::Smart);
                pattern.score(Utf32Str::new(&c.haystack, &mut buf), &mut matcher)?
            };
            let exact = c.kind == Kind::Plugin && command.eq_ignore_ascii_case(&c.label);
            let bonus = if exact { EXACT_TRIGGER_BONUS } else { 0 };
            Some((i64::from(score) + i64::from(c.bias) + bonus + usage.boost(&c.id, now), c))
        })
        .collect();

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));

    let mut programs = 0;
    scored
        .into_iter()
        .filter(|(_, c)| {
            if c.kind != Kind::Exe {
                return true;
            }
            programs += 1;
            programs <= MAX_PROGRAM_RESULTS
        })
        .take(MAX_RESULTS)
        .map(|(_, c)| c.hit(query))
        .collect()
}

/// Every word of `command` must be the start of some word of `haystack`, ignoring case. A word
/// that matches a whole word scores higher than one that only matches its start, so `log` finds
/// "logs" before "login".
fn strict_score(command: &str, haystack: &str) -> Option<u32> {
    let words: Vec<String> = haystack.split_whitespace().map(str::to_lowercase).collect();
    let mut score = 0;
    for part in command.split_whitespace() {
        let part = part.to_lowercase();
        if words.iter().any(|word| *word == part) {
            score += 10;
        } else if !words.iter().any(|word| word.starts_with(&part)) {
            return None;
        }
    }
    Some(score)
}

/// The results you use most, for an empty input.
fn top_picks<'a>(candidates: impl Iterator<Item = &'a Candidate>, usage: &State, now: u64) -> Vec<SearchHit> {
    let by_id: std::collections::HashMap<&str, &Candidate> =
        candidates.map(|c| (c.id.as_str(), c)).collect();
    // Ids of things that were uninstalled or removed are simply not found.
    usage.top(now, TOP_PICKS * 2).iter().filter_map(|id| by_id.get(id.as_str())).take(TOP_PICKS).map(|c| c.hit("")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn candidate(id: &str, kind: Kind, title: &str, haystack: &str, words: usize, bias: i32) -> Candidate {
        Candidate {
            id: id.into(),
            kind,
            title: title.into(),
            description: String::new(),
            label: String::new(),
            haystack: haystack.into(),
            command_words: words,
            bias,
            strict: false,
            params: Vec::new(),
        }
    }

    fn ids(hits: &[SearchHit]) -> Vec<&str> {
        hits.iter().map(|h| h.id.as_str()).collect()
    }

    fn search<'a>(all: impl Iterator<Item = &'a Candidate>, query: &str) -> Vec<SearchHit> {
        rank(all, query, &State::default(), 0)
    }

    #[test]
    fn plugins_win_ties_and_path_programs_lose_them() {
        let all = [
            candidate("exe:code", Kind::Exe, "code", "code", 1, -40),
            candidate("app:code", Kind::App, "Code", "Code", 0, 0),
            candidate("plugin:code", Kind::Plugin, "Code", "code Code", 1, 30),
        ];
        assert_eq!(ids(&search(all.iter(), "code")), ["plugin:code", "app:code", "exe:code"]);
    }

    #[test]
    fn strict_candidates_match_word_starts_only_and_always_rank_first() {
        let mut builtin = candidate("builtin:config", Kind::Builtin, "KeyDeck: Open config file", "keydeck config open file", 0, 10_000);
        builtin.strict = true;
        let all = [
            candidate("app:config tool", Kind::App, "Config Tool", "Config Tool", 0, 0),
            candidate("plugin:config", Kind::Plugin, "Config", "config Config", 1, 30),
            builtin,
        ];
        let mut usage = State::default();
        for _ in 0..100 {
            usage.record("app:config tool", 0);
        }
        let hits = rank(all.iter(), "config", &usage, 0);
        assert_eq!(ids(&hits)[0], "builtin:config");
        assert_eq!(ids(&hits).len(), 3);
        // Scattered letters are not enough for a strict candidate.
        assert_eq!(ids(&rank(all.iter(), "cfg", &usage, 0)), ["app:config tool", "plugin:config"]);
    }

    #[test]
    fn only_a_few_programs_from_path_are_listed_but_apps_are_not_capped() {
        let mut all: Vec<Candidate> = ["git", "git-gui", "git-lfs", "git-shell", "git-bash", "git-cmd"]
            .iter()
            .map(|n| candidate(&format!("exe:{n}"), Kind::Exe, n, n, 1, -40))
            .collect();
        for n in ["Gitter", "GitHub Desktop", "Git Extensions", "GitKraken", "Gitea"] {
            all.push(candidate(&format!("app:{n}"), Kind::App, n, n, 0, 0));
        }
        let hits = search(all.iter(), "git");
        let programs = hits.iter().filter(|h| h.kind == Kind::Exe).count();
        let apps = hits.iter().filter(|h| h.kind == Kind::App).count();
        assert_eq!(programs, MAX_PROGRAM_RESULTS);
        assert_eq!(apps, 5);
        // The best-matching programs are the ones kept.
        assert!(ids(&hits).contains(&"exe:git"));
    }

    #[test]
    fn apps_match_the_whole_query_and_take_no_arguments() {
        let all = [
            candidate("app:visual studio code", Kind::App, "Visual Studio Code", "Visual Studio Code", 0, 0),
            candidate("exe:git", Kind::Exe, "git", "git", 1, -40),
        ];
        assert_eq!(ids(&search(all.iter(), "vs code")), ["app:visual studio code"]);
        // The word after a one-word command is an argument, so `git status` still finds git.
        assert_eq!(ids(&search(all.iter(), "git status")), ["exe:git"]);
    }

    #[test]
    fn a_plugin_whose_trigger_matches_exactly_beats_apps_that_fuzzy_match_the_whole_query() {
        let mut echo = candidate("plugin:echo", Kind::Plugin, "Echo Command", "echo Echo Command", 1, 30);
        echo.label = "echo".to_string();
        let all = [
            candidate("app:technische ondersteuning", Kind::App, "Technische ondersteuning", "Technische ondersteuning", 0, 0),
            echo,
        ];
        let mut usage = State::default();
        for _ in 0..100 {
            usage.record("app:technische ondersteuning", 0);
        }
        for query in ["echo hi there", "ECHO hi there", "echo"] {
            assert_eq!(ids(&rank(all.iter(), query, &usage, 0))[0], "plugin:echo", "query {query:?}");
        }
    }

    #[test]
    fn empty_and_unmatched_queries_return_nothing() {
        let all = [candidate("app:a", Kind::App, "Alpha", "Alpha", 0, 0)];
        for query in ["", "   ", ">", "zzzqqq"] {
            assert!(search(all.iter(), query).is_empty(), "query {query:?}");
        }
    }

    #[test]
    fn frequently_used_results_rise_but_cannot_beat_a_much_better_match() {
        let all = [
            candidate("app:notepad", Kind::App, "Notepad", "Notepad", 0, 0),
            candidate("app:annotator", Kind::App, "Annotate Studio", "Annotate Studio", 0, 0),
            candidate("app:calendar", Kind::App, "Calendar", "Calendar", 0, 0),
        ];
        let now = 1_000_000;
        // Nothing used yet: the tighter match comes first.
        assert_eq!(ids(&rank(all.iter(), "note", &State::default(), now))[0], "app:notepad");

        let mut usage = State::default();
        for _ in 0..8 {
            usage.record("app:annotator", now);
        }
        assert_eq!(ids(&rank(all.iter(), "note", &usage, now))[0], "app:annotator");

        // Heavy use of something that does not match at all changes nothing.
        for _ in 0..50 {
            usage.record("app:calendar", now);
        }
        assert!(!ids(&rank(all.iter(), "note", &usage, now)).contains(&"app:calendar"));
    }

    #[test]
    fn empty_query_shows_top_picks_that_still_exist() {
        let all = [
            candidate("app:a", Kind::App, "Alpha", "Alpha", 0, 0),
            candidate("app:b", Kind::App, "Beta", "Beta", 0, 0),
        ];
        let now = 1_000_000;
        let mut usage = State::default();
        usage.record("app:a", now);
        usage.record("app:b", now);
        usage.record("app:b", now);
        usage.record("app:uninstalled", now);
        usage.record("app:uninstalled", now);
        usage.record("app:uninstalled", now);

        let hits = rank(all.iter(), "", &usage, now);
        assert_eq!(ids(&hits), ["app:b", "app:a"]);
        assert_eq!(ids(&rank(all.iter(), " > ", &usage, now)), ["app:b", "app:a"]);
        assert!(rank(all.iter(), "", &State::default(), now).is_empty());
    }
}
