//! Quicklinks: a keyword that opens a URL, such as `g cats` for a Google search. They live in
//! `quicklinks` in config.json; `{query}` in the URL is replaced by the text after the keyword.

use std::collections::BTreeMap;

use crate::catalog::{Candidate, Kind};
use crate::query::{strip_command_prefix, text_after_words};

pub const ID_PREFIX: &str = "link:";
const QUERY: &str = "{query}";
/// A quicklink only shows up when its keyword is typed exactly, so it may always come first.
const BIAS: i32 = 1_000;

/// The quicklinks a new config.json starts with.
pub fn defaults() -> BTreeMap<String, String> {
    [
        ("g", "https://www.google.com/search?q={query}"),
        ("ddg", "https://duckduckgo.com/?q={query}"),
        ("yt", "https://www.youtube.com/results?search_query={query}"),
        ("wiki", "https://en.wikipedia.org/w/index.php?search={query}"),
        ("gh", "https://github.com/search?q={query}"),
    ]
    .into_iter()
    .map(|(keyword, url)| (keyword.to_string(), url.to_string()))
    .collect()
}

/// The usable quicklinks, keywords lowercased, and a message for each one that was left out.
pub fn check(links: &BTreeMap<String, String>) -> (BTreeMap<String, String>, Vec<String>) {
    let mut usable = BTreeMap::new();
    let mut problems = Vec::new();
    for (keyword, url) in links {
        let (key, url) = (keyword.trim().to_lowercase(), url.trim());
        if key.is_empty() || key.contains(char::is_whitespace) || key.starts_with('>') {
            problems.push(format!("Quicklink \"{keyword}\" is ignored: a keyword must be a single word."));
        } else if !(url.starts_with("https://") || url.starts_with("http://")) {
            problems.push(format!("Quicklink \"{keyword}\" is ignored: the URL must start with https:// or http://."));
        } else {
            usable.insert(key, url.to_string());
        }
    }
    (usable, problems)
}

/// `www.google.com/search?q=...` becomes `google.com`.
fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.strip_prefix("www.").unwrap_or(host)
}

/// Percent-encode everything but letters, digits and `-_.~`.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The URL to open for what was typed. A search with nothing to search for opens the site itself.
pub fn url(template: &str, query: &str) -> String {
    let text = text_after_words(query, 1);
    if !template.contains(QUERY) {
        return template.to_string();
    }
    if text.is_empty() {
        let scheme = template.split_once("://").map_or("https", |(scheme, _)| scheme);
        let full_host = template.split_once("://").map_or(template, |(_, rest)| rest).split(['/', '?', '#']).next().unwrap_or("");
        return format!("{scheme}://{full_host}");
    }
    template.replace(QUERY, &encode(text))
}

/// The quicklink whose keyword is the first word typed (all of them for an empty query, so the
/// ones you use often can be top picks).
pub fn candidates(query: &str, links: &BTreeMap<String, String>) -> Vec<Candidate> {
    let body = strip_command_prefix(query);
    let first = body.split_whitespace().next().unwrap_or("").to_lowercase();
    let text = text_after_words(query, 1);
    links
        .iter()
        .filter(|(keyword, _)| body.is_empty() || **keyword == first)
        .map(|(keyword, template)| {
            let searches = template.contains(QUERY);
            let site = host(template);
            let title = match (searches, text.is_empty()) {
                (true, false) => format!("Search {site} for \u{201c}{text}\u{201d}"),
                (true, true) => format!("Search {site}"),
                (false, _) => format!("Open {site}"),
            };
            Candidate {
                id: format!("{ID_PREFIX}{keyword}"),
                kind: Kind::Link,
                title,
                description: url(template, query),
                label: keyword.clone(),
                haystack: keyword.clone(),
                command_words: usize::from(searches),
                bias: BIAS,
                strict: true,
                params: if searches { vec!["<query...>".to_string()] } else { Vec::new() },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::rank;
    use crate::state::State;

    fn links() -> BTreeMap<String, String> {
        let mut links = defaults();
        links.insert("mail".into(), "https://mail.example.com/inbox".into());
        links
    }

    #[test]
    fn the_keyword_and_the_text_after_it_make_the_url() {
        let all = links();
        assert_eq!(url(&all["g"], "g cats & dogs"), "https://www.google.com/search?q=cats%20%26%20dogs");
        assert_eq!(url(&all["yt"], "> yt \"lofi beats\""), "https://www.youtube.com/results?search_query=%22lofi%20beats%22");
        assert_eq!(url(&all["wiki"], "wiki caf\u{e9}"), "https://en.wikipedia.org/w/index.php?search=caf%C3%A9");
        // Nothing to search for: the site itself.
        assert_eq!(url(&all["g"], "g"), "https://www.google.com");
        assert_eq!(url(&all["mail"], "mail anything"), "https://mail.example.com/inbox");
    }

    #[test]
    fn a_quicklink_shows_up_only_for_its_exact_keyword_and_comes_first() {
        let all = links();
        let hits = |query: &str| -> Vec<String> {
            let found = candidates(query, &all);
            rank(found.iter(), query, &State::default(), 0).into_iter().map(|h| h.id).collect()
        };
        assert_eq!(hits("g cats"), ["link:g"]);
        assert_eq!(hits("G"), ["link:g"]);
        assert!(hits("go cats").is_empty());
        assert!(hits("gi").is_empty());
        assert_eq!(hits("mail"), ["link:mail"]);
        assert_eq!(candidates("", &all).len(), all.len());

        let found = candidates("g cats", &all);
        assert_eq!(found[0].title, "Search google.com for \u{201c}cats\u{201d}");
        assert_eq!(candidates("g", &all)[0].title, "Search google.com");
        assert_eq!(candidates("mail", &all)[0].title, "Open mail.example.com");
        assert_eq!(found[0].params, ["<query...>"]);
        assert!(found[0].bias > 100);
    }

    #[test]
    fn bad_quicklinks_are_reported_and_left_out() {
        let config = BTreeMap::from([
            ("G".to_string(), " https://www.google.com/search?q={query} ".to_string()),
            ("two words".to_string(), "https://x.com".to_string()),
            ("ftp".to_string(), "ftp://files.example.com".to_string()),
        ]);
        let (usable, problems) = check(&config);
        assert_eq!(usable.keys().collect::<Vec<_>>(), ["g"]);
        assert_eq!(usable["g"], "https://www.google.com/search?q={query}");
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(check(&defaults()).1.is_empty());
    }
}
