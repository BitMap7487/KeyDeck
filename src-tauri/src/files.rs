//! File search: `f <name>` finds files and folders by name. Everything (Voidtools) answers when
//! its command-line tool `es.exe` is found and Everything is running; otherwise the Windows
//! Search index does, through one hidden PowerShell process that stays open between searches
//! and closes after a few idle minutes.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::catalog::{Candidate, Kind, SearchHit};
use crate::query::{strip_command_prefix, text_after_words, tokenize};
use crate::state::State;

pub const ID_PREFIX: &str = "file:";
/// Typed before a name to search files.
pub const KEYWORD: &str = "f";
/// The "Search files for ..." row under every search. The launcher turns it into `f <query>`.
pub const SEARCH_ID: &str = "files:search";
/// The row that says why no file can be found.
const UNAVAILABLE_ID: &str = "files:unavailable";

const MAX_FILES: usize = 50;
/// Everything matches any part of a name and returns results by name, so it is asked for more
/// than are shown and KeyDeck picks the best.
const EVERYTHING_FETCH: usize = 500;
const START_TIMEOUT: Duration = Duration::from_secs(10);
const QUERY_TIMEOUT: Duration = Duration::from_secs(5);
/// The Windows Search process is closed after this long without a search.
const IDLE: Duration = Duration::from_secs(5 * 60);
/// A failed start of Windows Search is not retried for this long.
const RETRY_AFTER: Duration = Duration::from_secs(60);

/// Opens a connection to the Windows Search index, says `ready`, then answers one SQL query per
/// line of input with one `file:` URL per line and an empty line. A failure is a line starting
/// with `!`.
const WORKER_SCRIPT: &str = r#"[Console]::InputEncoding = [Text.Encoding]::UTF8
$out = New-Object IO.StreamWriter([Console]::OpenStandardOutput(), (New-Object Text.UTF8Encoding $false))
$out.AutoFlush = $true
try {
  $c = New-Object -ComObject ADODB.Connection
  $c.Open('Provider=Search.CollatorDSO;Extended Properties=''Application=Windows'';')
} catch { $out.WriteLine('!' + $_.Exception.Message); exit 1 }
$out.WriteLine('ready')
while ($null -ne ($sql = [Console]::In.ReadLine())) {
  try {
    $rs = $c.Execute($sql)
    while (-not $rs.EOF) { $out.WriteLine($rs.Fields.Item(0).Value); $rs.MoveNext() }
    $rs.Close()
  } catch { $out.WriteLine('!' + $_.Exception.Message) }
  $out.WriteLine('')
}"#;

/// The name to look for when the query is `f <name>`.
pub fn file_query(query: &str) -> Option<&str> {
    let first = strip_command_prefix(query).split_whitespace().next()?;
    if !first.eq_ignore_ascii_case(KEYWORD) {
        return None;
    }
    Some(text_after_words(query, 1)).filter(|text| !text.is_empty())
}

/// The row offered under every search, to look for files with the same text.
pub fn search_hit(query: &str) -> SearchHit {
    let text = strip_command_prefix(query);
    SearchHit {
        id: SEARCH_ID.to_string(),
        kind: Kind::File,
        title: format!("Search files for \u{201c}{text}\u{201d}"),
        description: format!("Files and folders \u{b7} or type {KEYWORD} {text}"),
        label: KEYWORD.to_string(),
        params: Vec::new(),
        given: 0,
    }
}

pub fn unavailable_hit(reason: &str) -> SearchHit {
    SearchHit {
        id: UNAVAILABLE_ID.to_string(),
        kind: Kind::File,
        title: "File search is unavailable".to_string(),
        description: reason.to_string(),
        label: String::new(),
        params: Vec::new(),
        given: 0,
    }
}

/// Open a file with its default app, or a folder in Explorer.
pub fn open(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("{} no longer exists", path.display()));
    }
    Command::new("explorer").arg(path).spawn().map(|_| ()).map_err(|err| format!("Could not open {}: {err}", path.display()))
}

fn candidate(path: &Path, is_dir: bool) -> Candidate {
    let full = path.display().to_string();
    let name = path.file_name().map_or_else(|| full.clone(), |n| n.to_string_lossy().into_owned());
    Candidate {
        id: format!("{ID_PREFIX}{full}"),
        kind: Kind::File,
        title: name.clone(),
        description: path.parent().map(|p| p.display().to_string()).unwrap_or_default(),
        label: if is_dir { "folder".to_string() } else { String::new() },
        haystack: name,
        command_words: 0,
        bias: 0,
        strict: false,
        params: Vec::new(),
    }
}

/// The found paths as results: names that match `text` best first, lifted by how often you
/// opened them. Paths whose name does not match (the backend matched in its own way) keep their
/// order at the end.
pub fn hits(paths: &[PathBuf], text: &str, usage: &State, now: u64) -> Vec<SearchHit> {
    let mut matcher = Matcher::new(Config::DEFAULT);
    let pattern = Pattern::parse(text, CaseMatching::Ignore, Normalization::Smart);
    let mut buf = Vec::new();
    let mut seen = HashSet::new();
    let mut scored: Vec<(Option<i64>, &PathBuf, Candidate)> = paths
        .iter()
        .filter(|path| seen.insert(path.to_string_lossy().to_lowercase()))
        .map(|path| {
            let c = candidate(path, false);
            let score = pattern
                .score(Utf32Str::new(&c.haystack, &mut buf), &mut matcher)
                .map(|score| i64::from(score) + usage.boost(&c.id, now));
            (score, path, c)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    // Only the rows that are shown are looked up on disk.
    scored.into_iter().take(MAX_FILES).map(|(_, path, _)| candidate(path, path.is_dir()).hit("")).collect()
}

/// The words to search for. Quotes keep words together; leading `-` and `/` are dropped so a
/// word is never read as an option of `es.exe`.
fn search_words(text: &str) -> Vec<String> {
    tokenize(text)
        .into_iter()
        .map(|word| word.chars().filter(|c| !c.is_control()).collect::<String>())
        .map(|word| word.trim_start_matches(['-', '/']).to_string())
        .filter(|word| !word.trim().is_empty())
        .collect()
}

/// A Windows Search query for files and folders with a word in their name starting with each
/// word, or `None` when no word is left to search for.
fn windows_search_sql(words: &[String]) -> Option<String> {
    let terms: Vec<String> = words
        .iter()
        .map(|word| word.chars().filter(|c| !matches!(c, '"' | '*')).collect::<String>())
        .filter(|word| !word.trim().is_empty())
        .map(|word| format!("CONTAINS(System.FileName, '\"{}*\"')", word.replace('\'', "''")))
        .collect();
    if terms.is_empty() {
        return None;
    }
    Some(format!(
        "SELECT TOP {MAX_FILES} System.ItemUrl FROM SystemIndex WHERE SCOPE='file:' AND {} ORDER BY System.Search.Rank DESC",
        terms.join(" AND ")
    ))
}

/// `file:C:/Users/me/a.txt` becomes `C:\Users\me\a.txt`, `file://server/share` becomes
/// `\\server\share`.
fn path_from_url(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file:")?;
    (!rest.is_empty()).then(|| PathBuf::from(rest.replace('/', "\\")))
}

/// The paths in a file that `es.exe -export-txt` wrote, one per line.
fn parse_everything(text: &str) -> Vec<PathBuf> {
    text.trim_start_matches('\u{feff}')
        .lines()
        .map(|line| line.trim().trim_matches('"'))
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect()
}

#[cfg(windows)]
fn no_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn no_window(_cmd: &mut Command) {}

/// `es.exe` on `PATH` or next to an installed Everything.
fn find_es() -> Option<PathBuf> {
    let on_path: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let installed = ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(|var| std::env::var_os(var))
        .map(|base| PathBuf::from(base).join("Everything"));
    on_path.into_iter().chain(installed).map(|dir| dir.join("es.exe")).find(|path| path.is_file())
}

/// Ask Everything. Fails when Everything is not running (`es.exe` exits with 8).
fn everything(es: &Path, words: &[String]) -> Result<Vec<PathBuf>, String> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    // Exported to a file, which is UTF-8; what es.exe prints depends on the console code page.
    let out = std::env::temp_dir().join(format!("keydeck-es-{}-{}.txt", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut cmd = Command::new(es);
    cmd.args(["-n", &EVERYTHING_FETCH.to_string(), "-export-txt"])
        .arg(&out)
        .args(words)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    no_window(&mut cmd);
    let status = cmd.status().map_err(|err| format!("Could not run {}: {err}", es.display()));
    let text = std::fs::read(&out);
    let _ = std::fs::remove_file(&out);
    let status = status?;
    if !status.success() {
        return Err(format!("es.exe exited with {status}"));
    }
    Ok(parse_everything(&String::from_utf8_lossy(&text.unwrap_or_default())))
}

/// The hidden PowerShell process that queries the Windows Search index.
struct Worker {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    used: Instant,
}

impl Worker {
    fn start() -> Result<Worker, String> {
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", WORKER_SCRIPT])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        no_window(&mut cmd);
        let mut child = cmd.spawn().map_err(|err| format!("Could not start Windows Search: {err}"))?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err("Could not talk to Windows Search".to_string());
        };
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut buf = Vec::new();
            while reader.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
                let line = String::from_utf8_lossy(&buf).trim_end_matches(['\r', '\n']).to_string();
                buf.clear();
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        // Dropping the worker on an error below kills the process.
        let worker = Worker { child, stdin, lines, used: Instant::now() };
        match worker.lines.recv_timeout(START_TIMEOUT) {
            Ok(line) if line == "ready" => Ok(worker),
            Ok(line) => Err(format!("Windows Search: {}", line.trim_start_matches('!').trim())),
            Err(_) => Err("Windows Search did not start".to_string()),
        }
    }

    /// The lines the query printed, up to the empty line that ends them.
    fn query(&mut self, sql: &str) -> Result<Vec<String>, String> {
        writeln!(self.stdin, "{sql}")
            .and_then(|()| self.stdin.flush())
            .map_err(|err| format!("Windows Search stopped: {err}"))?;
        let deadline = Instant::now() + QUERY_TIMEOUT;
        let mut lines = Vec::new();
        loop {
            match self.lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(line) if line.is_empty() => break,
                Ok(line) => lines.push(line),
                Err(_) => return Err("Windows Search did not answer".to_string()),
            }
        }
        self.used = Instant::now();
        Ok(lines)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Close the Windows Search process once it has been idle for a while.
fn close_when_idle(slot: Arc<Mutex<Option<Worker>>>) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(30));
            let mut worker = slot.lock().unwrap();
            if worker.as_ref().is_none_or(|w| w.used.elapsed() >= IDLE) {
                *worker = None;
                return;
            }
        }
    });
}

pub struct FileSearch {
    enabled: AtomicBool,
    worker: Arc<Mutex<Option<Worker>>>,
    failed: Mutex<Option<(Instant, String)>>,
}

impl FileSearch {
    pub fn new() -> Self {
        FileSearch { enabled: AtomicBool::new(true), worker: Arc::default(), failed: Mutex::new(None) }
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
        if !on {
            self.worker.lock().unwrap().take();
        }
    }

    /// Files and folders with these words in their name, from Everything if it answers, else
    /// from Windows Search. Blocks while searching, so call it off the main thread.
    pub fn find(&self, text: &str) -> Result<Vec<PathBuf>, String> {
        let words = search_words(text);
        if words.is_empty() {
            return Ok(Vec::new());
        }
        if let Some(es) = find_es() {
            match everything(&es, &words) {
                Ok(paths) => return Ok(paths),
                Err(err) => log::debug!("Everything did not answer, using Windows Search: {err}"),
            }
        }
        self.windows_search(&words)
    }

    fn windows_search(&self, words: &[String]) -> Result<Vec<PathBuf>, String> {
        let Some(sql) = windows_search_sql(words) else { return Ok(Vec::new()) };
        let mut slot = self.worker.lock().unwrap();
        if slot.is_none() {
            let mut failed = self.failed.lock().unwrap();
            if let Some((at, reason)) = failed.as_ref().filter(|(at, _)| at.elapsed() < RETRY_AFTER) {
                log::debug!("not retrying Windows Search yet ({}s ago)", at.elapsed().as_secs());
                return Err(reason.clone());
            }
            match Worker::start() {
                Ok(worker) => {
                    *failed = None;
                    *slot = Some(worker);
                    close_when_idle(Arc::clone(&self.worker));
                }
                Err(reason) => {
                    log::warn!("file search: {reason}");
                    *failed = Some((Instant::now(), reason.clone()));
                    return Err(reason);
                }
            }
        }
        let result = slot.as_mut().map_or_else(|| Err("Windows Search is not running".to_string()), |w| w.query(&sql));
        if let Err(reason) = &result {
            log::warn!("file search: {reason}");
            *slot = None;
        }
        let lines = result?;
        if let Some(error) = lines.iter().find_map(|line| line.strip_prefix('!')) {
            // The index is there but did not like these words.
            log::info!("file search query failed: {}", error.trim());
            return Ok(Vec::new());
        }
        Ok(lines.iter().filter_map(|line| path_from_url(line)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|w| w.to_string()).collect()
    }

    fn ids(found: &[SearchHit]) -> Vec<&str> {
        found.iter().map(|h| h.id.as_str()).collect()
    }

    #[test]
    fn only_f_and_a_name_is_a_file_search() {
        assert_eq!(file_query("f roadmap"), Some("roadmap"));
        assert_eq!(file_query("F  road map "), Some("road map"));
        assert_eq!(file_query("> f \"my notes\""), Some("\"my notes\""));
        for query in ["f", "f ", "", "firefox", "ff roadmap", "roadmap f"] {
            assert_eq!(file_query(query), None, "query {query:?}");
        }
    }

    #[test]
    fn words_never_become_options_or_break_a_line() {
        assert_eq!(search_words("road map"), ["road", "map"]);
        assert_eq!(search_words("\"my notes\" -n /x"), ["my notes", "n", "x"]);
        assert!(search_words("-- / ").is_empty());
    }

    #[test]
    fn windows_search_matches_the_start_of_each_word_and_escapes_quotes() {
        let sql = windows_search_sql(&words(&["road", "it's", "a\"b*"])).unwrap();
        assert!(sql.starts_with("SELECT TOP 50 System.ItemUrl FROM SystemIndex WHERE SCOPE='file:' AND "), "{sql}");
        assert!(sql.contains("CONTAINS(System.FileName, '\"road*\"') AND "), "{sql}");
        assert!(sql.contains("CONTAINS(System.FileName, '\"it''s*\"')"), "{sql}");
        assert!(sql.contains("CONTAINS(System.FileName, '\"ab*\"')"), "{sql}");
        assert!(sql.ends_with("ORDER BY System.Search.Rank DESC"), "{sql}");
        assert_eq!(windows_search_sql(&words(&["\"*\""])), None);
        assert_eq!(windows_search_sql(&[]), None);
    }

    #[test]
    fn index_urls_become_windows_paths() {
        assert_eq!(path_from_url("file:C:/Users/me/My Notes/a#1.md"), Some(PathBuf::from(r"C:\Users\me\My Notes\a#1.md")));
        assert_eq!(path_from_url("file://server/share/x.txt"), Some(PathBuf::from(r"\\server\share\x.txt")));
        assert_eq!(path_from_url("mapi://outlook/item"), None);
        assert_eq!(path_from_url("file:"), None);
    }

    #[test]
    fn everything_exports_are_read_line_by_line() {
        let text = "\u{feff}C:\\a\\Road map.txt\r\n\"D:\\b,c\\x.md\"\r\n\r\n";
        assert_eq!(parse_everything(text), [PathBuf::from(r"C:\a\Road map.txt"), PathBuf::from(r"D:\b,c\x.md")]);
        assert!(parse_everything("").is_empty());
    }

    #[test]
    fn closer_names_and_files_you_open_rank_first() {
        let paths = [
            PathBuf::from(r"C:\x\xrxoxaxdxmxaxpx.txt"),
            PathBuf::from(r"C:\z\other.txt"),
            PathBuf::from(r"C:\y\ROADMAP.md"),
            PathBuf::from(r"C:\w\roadmap-2025.md"),
            PathBuf::from(r"C:\Y\roadmap.md"),
        ];
        let found = hits(&paths, "roadmap", &State::default(), 0);
        // The same path in other capitals is listed once; a name that does not match comes last.
        assert_eq!(
            ids(&found),
            [r"file:C:\y\ROADMAP.md", r"file:C:\w\roadmap-2025.md", r"file:C:\x\xrxoxaxdxmxaxpx.txt", r"file:C:\z\other.txt"]
        );
        assert_eq!(found[0].title, "ROADMAP.md");
        assert_eq!(found[0].description, r"C:\y");
        assert_eq!(found[0].kind, Kind::File);

        let now = 1_000_000;
        let mut usage = State::default();
        usage.record(r"file:C:\w\roadmap-2025.md", now);
        assert_eq!(ids(&hits(&paths, "roadmap", &usage, now))[0], r"file:C:\w\roadmap-2025.md");
    }

    #[test]
    fn folders_are_labelled() {
        let dir = std::env::temp_dir().join(format!("keydeck-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let found = hits(&[dir.clone()], "keydeck", &State::default(), 0);
        assert_eq!(found[0].label, "folder");
        assert!(candidate(Path::new(r"C:\a.txt"), false).label.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_search_row_and_a_missing_file_say_what_to_do() {
        let row = search_hit("> roadmap ");
        assert_eq!(row.id, SEARCH_ID);
        assert_eq!(row.title, "Search files for \u{201c}roadmap\u{201d}");
        assert!(row.description.ends_with("or type f roadmap"));
        assert!(open(Path::new(r"C:\does\not\exist\keydeck.txt")).is_err());
    }
}
