//! Parsing of what the user types into the launcher.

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
    fn zero_command_words_means_no_arguments() {
        let (command, args) = split_query(0, "visual studio code");
        assert_eq!(command, "visual studio code");
        assert!(args.is_empty());
    }
}
