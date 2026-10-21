//! Parsing of what the user types into the launcher.

use std::collections::HashMap;

/// A leading `>` marks command mode (`> docker restart`); it is not part of the query.
pub fn strip_command_prefix(query: &str) -> &str {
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

/// Replace a leading alias with the command it stands for: with `dr` = `docker restart`, the
/// query `dr web` becomes `docker restart web`. Only the first word counts, ignoring case. A
/// query that does not start with an alias is returned as it is.
pub fn expand_alias(aliases: &HashMap<String, String>, query: &str) -> String {
    let body = strip_command_prefix(query);
    let (first, rest) = match body.split_once(char::is_whitespace) {
        Some((first, rest)) => (first, rest.trim_start()),
        None => (body, ""),
    };
    match aliases.get(&first.to_lowercase()) {
        Some(command) if rest.is_empty() => command.clone(),
        Some(command) => format!("{command} {rest}"),
        None => query.to_string(),
    }
}

/// The text after the first `n` words of the query, exactly as typed (quotes are kept), for
/// commands that take free text such as `alias dr docker restart`.
pub fn text_after_words(query: &str, n: usize) -> &str {
    let mut rest = strip_command_prefix(query);
    for _ in 0..n {
        rest = rest.trim_start().split_once(char::is_whitespace).map_or("", |(_, tail)| tail);
    }
    rest.trim()
}

/// Split a query into the part that names the command and the arguments after it. A command of
/// N words takes the first N words of the query, so `echo hello world` runs `echo` with
/// `["hello", "world"]` while `dckr rstrt` is still matched as a whole against `docker restart`.
/// With `words == 0` nothing is an argument: the whole query is the command (used for apps).
pub fn split_query(words: usize, query: &str) -> (String, Vec<String>) {
    let mut tokens = tokenize(strip_command_prefix(query));
    let args = if words > 0 && tokens.len() > words { tokens.split_off(words) } else { Vec::new() };
    (tokens.join(" "), args)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn split_query_takes_one_word_per_command_word() {
        let (command, args) = split_query(1, "echo hello world");
        assert_eq!(command, "echo");
        assert_eq!(args, ["hello", "world"]);

        let (command, args) = split_query(2, "> docker restart web");
        assert_eq!(command, "docker restart");
        assert_eq!(args, ["web"]);

        let (command, args) = split_query(2, "dckr");
        assert_eq!(command, "dckr");
        assert!(args.is_empty());
    }

    #[test]
    fn aliases_replace_only_the_first_word() {
        let aliases = HashMap::from([
            ("dr".to_string(), "docker restart".to_string()),
            ("g".to_string(), "search github".to_string()),
        ]);
        assert_eq!(expand_alias(&aliases, "dr"), "docker restart");
        assert_eq!(expand_alias(&aliases, "DR web  api"), "docker restart web  api");
        assert_eq!(expand_alias(&aliases, "> g \"my repo\""), "search github \"my repo\"");
        // Not the first word, only part of a word, or not an alias at all: untouched.
        assert_eq!(expand_alias(&aliases, "echo dr"), "echo dr");
        assert_eq!(expand_alias(&aliases, "drive"), "drive");
        assert_eq!(expand_alias(&aliases, ""), "");
        assert_eq!(expand_alias(&HashMap::new(), "dr web"), "dr web");
    }

    #[test]
    fn text_after_words_keeps_the_rest_as_typed() {
        assert_eq!(text_after_words("alias dr docker restart", 2), "docker restart");
        assert_eq!(text_after_words("> alias   say  echo \"hi  there\" ", 2), "echo \"hi  there\"");
        assert_eq!(text_after_words("alias dr", 2), "");
        assert_eq!(text_after_words("alias", 2), "");
        assert_eq!(text_after_words("alias dr x", 0), "alias dr x");
    }

    #[test]
    fn zero_command_words_means_no_arguments() {
        let (command, args) = split_query(0, "visual studio code");
        assert_eq!(command, "visual studio code");
        assert!(args.is_empty());
    }
}
