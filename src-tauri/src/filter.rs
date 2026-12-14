//! Keeping apps and programs you never want to see out of the results, from `config.json`.

use crate::catalog::{Candidate, Kind};

/// What `config.json` says to leave out. Plugins and KeyDeck's own commands are never filtered.
#[derive(Debug, Clone)]
pub struct FilterSet {
    /// Whether programs found on `PATH` are offered at all.
    path_programs: bool,
    /// Lowercased name patterns; `*` matches any run of characters and `?` any single one.
    hide: Vec<String>,
}

impl Default for FilterSet {
    fn default() -> Self {
        FilterSet { path_programs: true, hide: Vec::new() }
    }
}

impl FilterSet {
    pub fn new(path_programs: bool, hide: &[String]) -> Self {
        let hide = hide
            .iter()
            .map(|pattern| pattern.trim().to_lowercase())
            .filter(|pattern| !pattern.is_empty())
            .collect();
        FilterSet { path_programs, hide }
    }

    /// Whether this result may be shown.
    pub fn allows(&self, candidate: &Candidate) -> bool {
        match candidate.kind {
            Kind::Exe if !self.path_programs => false,
            Kind::App | Kind::Exe => {
                let name = candidate.title.to_lowercase();
                !self.hide.iter().any(|pattern| wildcard_match(pattern, &name))
            }
            _ => true,
        }
    }
}

/// Whether `text` matches `pattern`, where `*` stands for any run of characters (including none)
/// and `?` for exactly one. Both are expected in the same case.
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut p, mut t) = (0, 0);
    // Where the last `*` was, and how much of the text it has swallowed so far.
    let mut star: Option<(usize, usize)> = None;

    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, t));
            p += 1;
        } else if let Some((star_p, star_t)) = star {
            // Let the last `*` take one more character and try again.
            p = star_p + 1;
            t = star_t + 1;
            star = Some((star_p, star_t + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(kind: Kind, title: &str) -> Candidate {
        Candidate {
            id: format!("x:{title}"),
            kind,
            title: title.into(),
            description: String::new(),
            label: String::new(),
            haystack: title.into(),
            command_words: 0,
            bias: 0,
            strict: false,
            params: Vec::new(),
        }
    }

    #[test]
    fn wildcards() {
        assert!(wildcard_match("git-*", "git-gui"));
        assert!(wildcard_match("*uninstall*", "my uninstall tool"));
        assert!(wildcard_match("a?c", "abc"));
        assert!(wildcard_match("*", ""));
        assert!(wildcard_match("exact", "exact"));
        assert!(wildcard_match("*-*-*", "a-b-c"));
        assert!(!wildcard_match("git-*", "git"));
        assert!(!wildcard_match("git-*", "xgit-gui"));
        assert!(!wildcard_match("exact", "exact2"));
        assert!(!wildcard_match("a?c", "ac"));
        assert!(!wildcard_match("", "x"));
    }

    #[test]
    fn hide_patterns_apply_to_apps_and_programs_ignoring_case() {
        let filters = FilterSet::new(true, &["Git-*".to_string(), " ".to_string(), "Discord".to_string()]);
        assert!(!filters.allows(&candidate(Kind::Exe, "git-gui")));
        assert!(filters.allows(&candidate(Kind::Exe, "git")));
        assert!(!filters.allows(&candidate(Kind::App, "DISCORD")));
        assert!(filters.allows(&candidate(Kind::App, "Discord Canary")));
        // The blank pattern did not turn into "hide everything".
        assert!(filters.allows(&candidate(Kind::App, "Chrome")));
    }

    #[test]
    fn path_programs_can_be_switched_off_without_touching_anything_else() {
        let filters = FilterSet::new(false, &[]);
        assert!(!filters.allows(&candidate(Kind::Exe, "git")));
        assert!(filters.allows(&candidate(Kind::App, "Chrome")));
        assert!(filters.allows(&candidate(Kind::Plugin, "echo")));
        assert!(filters.allows(&candidate(Kind::Builtin, "KeyDeck: Quit")));
        assert!(FilterSet::default().allows(&candidate(Kind::Exe, "git")));
    }

    #[test]
    fn plugins_and_builtins_ignore_hide_patterns() {
        let filters = FilterSet::new(true, &["*".to_string()]);
        assert!(!filters.allows(&candidate(Kind::App, "Chrome")));
        assert!(filters.allows(&candidate(Kind::Plugin, "echo")));
        assert!(filters.allows(&candidate(Kind::Builtin, "KeyDeck: Quit")));
    }
}
