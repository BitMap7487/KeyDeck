//! Built-in results: Start Menu shortcuts, Microsoft Store apps and programs found on `PATH`.
//!
//! The index is built on a worker thread (listing Store apps takes a second or so) and rebuilt in
//! the background every so often, so new installs show up without a restart.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, RwLock, RwLockReadGuard};
use std::time::{Duration, Instant};

use log::{info, warn};

use crate::catalog::{Candidate, Kind};

/// Programs from `PATH` are plentiful and noisy (System32 alone has thousands), so they rank
/// below apps and plugins when the match is equally good.
const EXE_BIAS: i32 = -40;
const MAX_SHORTCUT_DEPTH: usize = 6;

#[derive(Debug, Clone)]
enum Launch {
    /// Open with Explorer: a `.lnk` shortcut or `shell:AppsFolder\<id>` for a Store app.
    Shell(String),
    /// Run the program directly, so arguments can be passed.
    Exe(PathBuf),
}

pub struct AppEntry {
    pub candidate: Candidate,
    launch: Launch,
}

#[derive(Default)]
pub struct AppIndex {
    entries: RwLock<Vec<AppEntry>>,
    built: Mutex<Option<Instant>>,
}

impl AppIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn entries(&self) -> RwLockReadGuard<'_, Vec<AppEntry>> {
        self.entries.read().unwrap()
    }

    /// Rebuild the index if it was never built or is older than `max_age`. Returns whether it
    /// did. Blocks while scanning, so call it from a worker thread.
    pub fn refresh_if_stale(&self, max_age: Duration) -> bool {
        // Held for the whole scan, so two callers never scan at the same time.
        let mut built = self.built.lock().unwrap();
        if built.is_some_and(|at| at.elapsed() < max_age) {
            return false;
        }
        let started = Instant::now();
        let entries = build();
        info!("indexed {} apps and programs in {} ms", entries.len(), started.elapsed().as_millis());
        *self.entries.write().unwrap() = entries;
        *built = Some(Instant::now());
        true
    }

    /// Start the app with this id. `args` only reach programs that take arguments.
    pub fn launch(&self, id: &str, args: &[String]) -> Result<(), String> {
        let entries = self.entries.read().unwrap();
        let entry = entries
            .iter()
            .find(|e| e.candidate.id == id)
            .ok_or_else(|| format!("\"{id}\" is no longer installed"))?;

        let name = &entry.candidate.title;
        let result = match &entry.launch {
            Launch::Shell(target) => Command::new("explorer").arg(target).spawn(),
            Launch::Exe(path) => {
                let mut cmd = Command::new(path);
                cmd.args(args);
                if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from).filter(|p| p.is_dir()) {
                    cmd.current_dir(home);
                }
                cmd.spawn()
            }
        };
        result.map(|_| ()).map_err(|err| format!("Could not start {name}: {err}"))
    }

    /// The file behind this app (its shortcut or program), if it has one. Store apps do not.
    pub fn file(&self, id: &str) -> Option<PathBuf> {
        let entries = self.entries.read().unwrap();
        match &entries.iter().find(|e| e.candidate.id == id)?.launch {
            Launch::Shell(target) if !target.starts_with("shell:") => Some(PathBuf::from(target)),
            Launch::Shell(_) => None,
            Launch::Exe(path) => Some(path.clone()),
        }
    }

    /// Start the app with administrator rights. Windows asks for permission first.
    pub fn launch_as_admin(&self, id: &str, args: &[String]) -> Result<(), String> {
        let file = self.file(id).ok_or_else(|| "This app cannot be run as administrator".to_string())?;
        let quote = |text: &str| format!("'{}'", text.replace('\'', "''"));
        let mut script = format!("Start-Process -FilePath {} -Verb RunAs", quote(&file.to_string_lossy()));
        if !args.is_empty() {
            let joined: Vec<String> = args.iter().map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.clone() }).collect();
            script.push_str(&format!(" -ArgumentList {}", quote(&joined.join(" "))));
        }
        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]).stdin(Stdio::null());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        cmd.spawn().map(|_| ()).map_err(|err| format!("Could not start {}: {err}", file.display()))
    }
}

/// Open Explorer with the file selected.
pub fn reveal(path: &Path) -> Result<(), String> {
    let mut cmd = Command::new("explorer");
    // Explorer wants `/select,"path"` as one argument, quoted its own way.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.raw_arg(format!("/select,\"{}\"", path.display()));
    }
    #[cfg(not(windows))]
    cmd.arg(path.parent().unwrap_or(path));
    cmd.spawn().map(|_| ()).map_err(|err| format!("Could not open Explorer: {err}"))
}

fn entry(id_prefix: &str, kind: Kind, name: &str, description: String, words: usize, bias: i32, launch: Launch) -> AppEntry {
    AppEntry {
        candidate: Candidate {
            id: format!("{id_prefix}:{}", name.to_lowercase()),
            kind,
            title: name.to_string(),
            description,
            label: String::new(),
            haystack: name.to_string(),
            command_words: words,
            bias,
            strict: false,
            params: Vec::new(),
        },
        launch,
    }
}

/// Everything launchable on this PC. Earlier sources win when two share a name.
fn build() -> Vec<AppEntry> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();

    let mut shortcuts = Vec::new();
    for dir in start_menu_dirs() {
        scan_shortcuts(&dir, 0, &mut shortcuts);
    }
    for (name, path) in shortcuts {
        if seen.insert(name.to_lowercase()) {
            let launch = Launch::Shell(path.to_string_lossy().into_owned());
            out.push(entry("app", Kind::App, &name, "Application".into(), 0, 0, launch));
        }
    }

    for (name, app_id) in store_apps() {
        if seen.insert(name.to_lowercase()) {
            let launch = Launch::Shell(format!("shell:AppsFolder\\{app_id}"));
            out.push(entry("app", Kind::App, &name, "Microsoft Store app".into(), 0, 0, launch));
        }
    }

    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    for (name, path) in scan_programs(&path_dirs) {
        if seen.insert(name.to_lowercase()) {
            let description = path.display().to_string();
            out.push(entry("exe", Kind::Exe, &name, description, 1, EXE_BIAS, Launch::Exe(path)));
        }
    }
    out
}

fn start_menu_dirs() -> Vec<PathBuf> {
    ["ProgramData", "APPDATA"]
        .iter()
        .filter_map(|var| std::env::var_os(var))
        .map(|base| PathBuf::from(base).join("Microsoft").join("Windows").join("Start Menu").join("Programs"))
        .collect()
}

/// `.lnk` files below `dir` as (display name, path). Uninstallers are left out.
fn scan_shortcuts(dir: &Path, depth: usize, out: &mut Vec<(String, PathBuf)>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = read.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            if depth < MAX_SHORTCUT_DEPTH {
                scan_shortcuts(&path, depth + 1, out);
            }
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
            let Some(name) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else { continue };
            if !name.to_lowercase().contains("uninstall") {
                out.push((name, path));
            }
        }
    }
}

/// `.exe` files directly inside `dirs` as (name without extension, path). The first directory
/// wins when a name appears twice, as it does when you run the program from a shell.
fn scan_programs(dirs: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        // Store app aliases live here; the apps themselves are listed from the Start menu.
        if dir.to_string_lossy().to_lowercase().contains("windowsapps") {
            continue;
        }
        let Ok(read) = std::fs::read_dir(dir) else { continue };
        let mut entries: Vec<_> = read.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
                continue;
            }
            let Some(name) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else { continue };
            if name.to_lowercase().starts_with("unins") {
                continue;
            }
            if seen.insert(name.to_lowercase()) {
                out.push((name, path));
            }
        }
    }
    out
}

/// Microsoft Store (UWP) apps as (name, app id), from `Get-StartApps`. Classic apps are in that
/// list too, but they are already covered by their Start Menu shortcuts, so only ids of the
/// form `PackageFamilyName!App` are kept.
fn store_apps() -> Vec<(String, String)> {
    let script = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-StartApps | ConvertTo-Json -Compress";
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = match cmd.output() {
        Ok(output) if output.status.success() => output,
        Ok(output) => {
            warn!("could not list Store apps: PowerShell exited with {}", output.status);
            return Vec::new();
        }
        Err(err) => {
            warn!("could not list Store apps: {err}");
            return Vec::new();
        }
    };
    parse_start_apps(&String::from_utf8_lossy(&output.stdout))
}

fn parse_start_apps(json: &str) -> Vec<(String, String)> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json.trim()) else { return Vec::new() };
    // A single app is printed as an object, several as an array.
    let items = match value {
        serde_json::Value::Array(items) => items,
        other @ serde_json::Value::Object(_) => vec![other],
        _ => return Vec::new(),
    };
    items
        .iter()
        .filter_map(|item| {
            let name = item.get("Name")?.as_str()?.trim();
            let app_id = item.get("AppID")?.as_str()?;
            (!name.is_empty() && app_id.contains('!')).then(|| (name.to_string(), app_id.to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("keydeck-apps-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }

    #[test]
    fn shortcuts_are_found_in_subfolders_and_uninstallers_skipped() {
        let dir = temp_dir("lnk");
        touch(&dir.join("Alpha.lnk"));
        touch(&dir.join("Uninstall Alpha.lnk"));
        touch(&dir.join("Tools").join("Beta.LNK"));
        touch(&dir.join("readme.txt"));

        let mut found = Vec::new();
        scan_shortcuts(&dir, 0, &mut found);
        let names: Vec<_> = found.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Alpha", "Beta"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn programs_on_path_use_the_first_directory_and_skip_uninstallers() {
        let first = temp_dir("path1");
        let second = temp_dir("path2");
        touch(&first.join("tool.exe"));
        touch(&second.join("tool.exe"));
        touch(&second.join("other.EXE"));
        touch(&second.join("unins000.exe"));
        touch(&second.join("script.bat"));

        let found = scan_programs(&[first.clone(), second.clone(), PathBuf::from("does-not-exist")]);
        let names: Vec<_> = found.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["tool", "other"]);
        assert!(found[0].1.starts_with(&first));
        let _ = std::fs::remove_dir_all(&first);
        let _ = std::fs::remove_dir_all(&second);
    }

    #[test]
    fn store_apps_keep_only_package_ids() {
        let many = r#"[{"Name":"Calculator","AppID":"Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"},
                       {"Name":"7-Zip","AppID":"{6D809377}\\7-Zip\\7zFM.exe"}]"#;
        assert_eq!(
            parse_start_apps(many),
            [("Calculator".to_string(), "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".to_string())]
        );
        let one = r#"{"Name":"Photos","AppID":"Microsoft.Windows.Photos_8wekyb3d8bbwe!App"}"#;
        assert_eq!(parse_start_apps(one).len(), 1);
        assert!(parse_start_apps("").is_empty());
        assert!(parse_start_apps("not json").is_empty());
    }

    #[test]
    fn only_apps_with_a_file_can_be_revealed() {
        let index = AppIndex::new();
        *index.entries.write().unwrap() = vec![
            entry("app", Kind::App, "Alpha", String::new(), 0, 0, Launch::Shell(r"C:\Start\Alpha.lnk".into())),
            entry("app", Kind::App, "Photos", String::new(), 0, 0, Launch::Shell("shell:AppsFolder\\Photos!App".into())),
            entry("exe", Kind::Exe, "tool", String::new(), 1, 0, Launch::Exe(PathBuf::from(r"C:\bin\tool.exe"))),
        ];
        assert_eq!(index.file("app:alpha"), Some(PathBuf::from(r"C:\Start\Alpha.lnk")));
        assert_eq!(index.file("app:photos"), None);
        assert_eq!(index.file("exe:tool"), Some(PathBuf::from(r"C:\bin\tool.exe")));
        assert_eq!(index.file("app:gone"), None);
        assert!(index.launch_as_admin("app:photos", &[]).is_err());
    }

    #[test]
    fn index_builds_on_this_machine_and_ids_are_unique() {
        let index = AppIndex::new();
        assert!(index.refresh_if_stale(Duration::from_secs(60)));
        assert!(!index.refresh_if_stale(Duration::from_secs(60)), "fresh index is kept");

        let entries = index.entries();
        let ids: HashSet<_> = entries.iter().map(|e| e.candidate.id.as_str()).collect();
        assert_eq!(ids.len(), entries.len(), "duplicate ids");
        assert!(!entries.is_empty());
    }
}
