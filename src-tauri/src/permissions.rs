//! Plugin permissions. A plugin says what it needs (`permissions: ['shell', 'network']`), you
//! approve that once, and Node.js's permission model holds it to it: with `--permission` a plugin
//! can only read its own folder unless it was granted more.
//!
//! What this is and is not: Node.js calls its permission model a seat belt for code you trust,
//! not a sandbox for hostile code. `shell` is effectively full access, since a program a plugin
//! starts is not restricted. Network access can only be blocked by Node.js 25 and later.
//!
//! A plugin without a `permissions` list was written before they existed. It runs with full
//! access, exactly as before, once you approve that.

use std::ffi::OsString;
use std::path::Path;

use serde::Serialize;

/// Something a plugin can ask for, as written in its `permissions` list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Permission {
    Shell,
    Files,
    Network,
    Clipboard,
}

pub const ALL: [Permission; 4] = [Permission::Shell, Permission::Files, Permission::Network, Permission::Clipboard];

/// What an approval of a plugin without a `permissions` list is stored as.
pub const FULL: &str = "full";

impl Permission {
    pub fn name(self) -> &'static str {
        match self {
            Permission::Shell => "shell",
            Permission::Files => "files",
            Permission::Network => "network",
            Permission::Clipboard => "clipboard",
        }
    }

    pub fn parse(name: &str) -> Option<Permission> {
        ALL.into_iter().find(|p| p.name() == name)
    }

    /// What it lets a plugin do, in the words of the approval prompt.
    fn summary(self) -> (&'static str, &'static str) {
        match self {
            Permission::Shell => (
                "Run programs and commands",
                "Programs it starts are not restricted, so this is as good as full access.",
            ),
            Permission::Files => ("Read and change your files", "Anywhere your Windows account can."),
            Permission::Network => ("Use the internet", "Send and receive data from any website or server."),
            Permission::Clipboard => ("Read your clipboard", "Whatever you copied last is handed to it when it runs."),
        }
    }
}

/// What a plugin asked for: a list, or full access when it has no `permissions` list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Declared {
    Full,
    Only(Vec<Permission>),
}

impl Declared {
    /// From the names the runner reported, `None` meaning the plugin has no list. Sorted and
    /// without duplicates. Unknown names are rejected by the runner before they get here, and
    /// skipped if they do.
    pub fn from_names(names: Option<&[String]>) -> Declared {
        let Some(names) = names else { return Declared::Full };
        let mut list: Vec<Permission> = names.iter().filter_map(|n| Permission::parse(n)).collect();
        list.sort();
        list.dedup();
        Declared::Only(list)
    }

    pub fn has(&self, permission: Permission) -> bool {
        match self {
            Declared::Full => true,
            Declared::Only(list) => list.contains(&permission),
        }
    }

    /// Nothing to approve: a plugin that only works with what you type and its own folder.
    pub fn is_empty(&self) -> bool {
        matches!(self, Declared::Only(list) if list.is_empty())
    }

    /// How it is stored once approved.
    pub fn names(&self) -> Vec<String> {
        match self {
            Declared::Full => vec![FULL.to_string()],
            Declared::Only(list) => list.iter().map(|p| p.name().to_string()).collect(),
        }
    }

    /// Whether an earlier approval covers this. Approving full access covers anything, and an
    /// approval stays good while a plugin asks for the same or less.
    pub fn approved_by(&self, approved: &[String]) -> bool {
        if self.is_empty() || approved.iter().any(|a| a == FULL) {
            return true;
        }
        match self {
            Declared::Full => false,
            Declared::Only(list) => list.iter().all(|p| approved.iter().any(|a| a == p.name())),
        }
    }

    /// One line per permission for the approval prompt and the settings.
    pub fn lines(&self) -> Vec<Line> {
        match self {
            Declared::Full => vec![Line {
                name: FULL.into(),
                label: "Full access".into(),
                detail: "This plugin does not say what it needs, so it can do anything you can.".into(),
            }],
            Declared::Only(list) => list
                .iter()
                .map(|p| {
                    let (label, detail) = p.summary();
                    Line { name: p.name().into(), label: label.into(), detail: detail.into() }
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Line {
    pub name: String,
    pub label: String,
    pub detail: String,
}

/// What the Node.js that runs plugins can enforce. Found by asking it once per reload.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NodeSupport {
    /// `--permission` (Node.js 22.13, 23.5 and later).
    pub permission: bool,
    /// `--allow-net` (Node.js 25 and later). Without it network access cannot be blocked.
    pub network: bool,
}

/// Script for `node -p` that prints the version and which permission flags it knows.
pub const PROBE: &str =
    "[process.version, ...['--permission', '--allow-net'].map((f) => process.allowedNodeEnvironmentFlags.has(f))].join(' ')";

/// Read the output of `PROBE`: the version and what it supports.
pub fn parse_probe(output: &str) -> Option<(String, NodeSupport)> {
    let mut words = output.split_whitespace();
    let version = words.next().filter(|v| v.starts_with('v'))?.to_string();
    let permission = words.next()? == "true";
    let network = words.next()? == "true";
    Some((version, NodeSupport { permission, network }))
}

/// The locked-down part every restricted run starts with: the permission model on, reading only
/// the KeyDeck folder (the runner, the SDK and the plugins), and no warning about it on stderr.
fn base_flags(keydeck_dir: &Path) -> Vec<OsString> {
    let mut read = OsString::from("--allow-fs-read=");
    read.push(keydeck_dir);
    vec!["--permission".into(), read, "--disable-warning=SecurityWarning".into()]
}

/// Flags for loading the plugin list. Loading runs every plugin's top-level code, so it never gets
/// more than reading the KeyDeck folder, whatever the plugin asks for.
pub fn list_flags(support: NodeSupport, keydeck_dir: &Path) -> Vec<OsString> {
    if support.permission { base_flags(keydeck_dir) } else { Vec::new() }
}

/// Flags for running a plugin: what it declared and nothing more. Full access means no flags.
pub fn run_flags(declared: &Declared, support: NodeSupport, keydeck_dir: &Path) -> Vec<OsString> {
    let Declared::Only(list) = declared else { return Vec::new() };
    if !support.permission {
        return Vec::new();
    }
    let mut flags = base_flags(keydeck_dir);
    for permission in list {
        match permission {
            Permission::Files => flags.extend(["--allow-fs-read=*".into(), "--allow-fs-write=*".into()]),
            Permission::Shell => flags.extend(
                ["--allow-child-process", "--allow-worker", "--allow-addons", "--allow-wasi"].map(OsString::from),
            ),
            Permission::Network if support.network => flags.push("--allow-net".into()),
            Permission::Network | Permission::Clipboard => {}
        }
    }
    flags
}

/// The key a plugin's approval is stored under: its file, the same however it is spelled.
pub fn approval_key(file: &Path) -> String {
    let text = file.to_string_lossy().replace('/', "\\");
    if cfg!(windows) { text.to_lowercase() } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn declared(list: &[&str]) -> Declared {
        Declared::from_names(Some(&names(list)))
    }

    const SUPPORTED: NodeSupport = NodeSupport { permission: true, network: false };

    #[test]
    fn a_missing_list_means_full_access() {
        assert_eq!(Declared::from_names(None), Declared::Full);
        assert!(Declared::Full.has(Permission::Network));
        assert!(!Declared::Full.is_empty());
    }

    #[test]
    fn lists_are_sorted_and_deduplicated() {
        assert_eq!(declared(&["network", "shell", "network"]), Declared::Only(vec![Permission::Shell, Permission::Network]));
        assert!(declared(&[]).is_empty());
    }

    #[test]
    fn approval_holds_while_a_plugin_asks_for_the_same_or_less() {
        let approved = names(&["shell", "network"]);
        assert!(declared(&["shell"]).approved_by(&approved));
        assert!(declared(&["network", "shell"]).approved_by(&approved));
        assert!(!declared(&["shell", "files"]).approved_by(&approved));
        assert!(!Declared::Full.approved_by(&approved));
    }

    #[test]
    fn full_approval_covers_anything_and_nothing_needs_no_approval() {
        assert!(Declared::Full.approved_by(&names(&[FULL])));
        assert!(declared(&["files"]).approved_by(&names(&[FULL])));
        assert!(declared(&[]).approved_by(&[]));
        assert!(!declared(&["clipboard"]).approved_by(&[]));
    }

    #[test]
    fn the_probe_output_is_read() {
        assert_eq!(
            parse_probe("v24.21.0 true false\n"),
            Some(("v24.21.0".into(), NodeSupport { permission: true, network: false }))
        );
        assert_eq!(parse_probe("v25.1.0 true true").unwrap().1, NodeSupport { permission: true, network: true });
        assert_eq!(parse_probe("v20.0.0 false false").unwrap().1, NodeSupport::default());
        assert_eq!(parse_probe("garbage"), None);
    }

    fn flags(declared: &Declared, support: NodeSupport) -> Vec<String> {
        run_flags(declared, support, Path::new("C:\\KeyDeck")).iter().map(|f| f.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn a_plugin_gets_only_what_it_declared() {
        let none = flags(&declared(&[]), SUPPORTED);
        assert_eq!(none, ["--permission", "--allow-fs-read=C:\\KeyDeck", "--disable-warning=SecurityWarning"]);

        let files = flags(&declared(&["files"]), SUPPORTED);
        assert!(files.contains(&"--allow-fs-write=*".to_string()));
        assert!(!files.contains(&"--allow-child-process".to_string()));

        let shell = flags(&declared(&["shell"]), SUPPORTED);
        assert!(shell.contains(&"--allow-child-process".to_string()));
        assert!(!shell.iter().any(|f| f.starts_with("--allow-fs-write")));
    }

    #[test]
    fn network_is_only_allowed_by_flag_where_node_can_block_it() {
        assert!(!flags(&declared(&["network"]), SUPPORTED).contains(&"--allow-net".to_string()));
        let with_net = NodeSupport { permission: true, network: true };
        assert!(flags(&declared(&["network"]), with_net).contains(&"--allow-net".to_string()));
        assert!(!flags(&declared(&[]), with_net).contains(&"--allow-net".to_string()));
    }

    #[test]
    fn full_access_and_old_node_run_without_flags() {
        assert!(flags(&Declared::Full, SUPPORTED).is_empty());
        assert!(flags(&declared(&["shell"]), NodeSupport::default()).is_empty());
        assert!(list_flags(NodeSupport::default(), Path::new("C:\\KeyDeck")).is_empty());
        assert_eq!(list_flags(SUPPORTED, Path::new("C:\\KeyDeck")).len(), 3);
    }

    #[test]
    fn approval_keys_ignore_case_and_slashes_on_windows() {
        if cfg!(windows) {
            assert_eq!(approval_key(Path::new("C:/Users/X/Plugins/a.js")), approval_key(Path::new("c:\\users\\x\\plugins\\A.js")));
        }
    }
}
