//! Installs, updates and controls AutoGlow 2 (github.com/IteraThor/Autoglow-2) as its systemd service.
use super::i18n::{tr, trf};
use super::systemd::{self, Scope};
use super::util::{home, run, run_in, shquote};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const REPO_URL: &str = "https://github.com/IteraThor/Autoglow-2.git";
pub const SERVICE_NAME: &str = "autoglow.service";
pub const UNIT_PATH: &str = "/etc/systemd/system/autoglow.service";
pub const WEB_URL: &str = "http://localhost:8080";
/// Browser policy files AutoGlow's setup.sh writes to force-install the AutoGlow Bridge extension
const POLICY_FILES: [&str; 5] = [
    "/etc/opt/chrome/policies/managed/autoglow.json",
    "/etc/chromium/policies/managed/autoglow.json",
    "/etc/chromium-browser/policies/managed/autoglow.json",
    "/etc/brave/policies/managed/autoglow.json",
    "/etc/opt/edge/policies/managed/autoglow.json",
];
/// SUIT's own policy file next to each autoglow.json: makes the browser uninstall every AutoGlow Bridge but this
/// install's. A file of its own, so AutoGlow's install.sh (which rewrites autoglow.json) leaves it alone.
const REMOVE_POLICY_NAME: &str = "suit-autoglow-bridge.json";
/// Files 2.1 tracked in git that are user data since 2.2; local edits to them block `git pull`
const LEGACY_TRACKED_FILES: [&str; 2] = ["game_flows.json", "presets/Default.json"];
const SETUP_TIMEOUT: u64 = 900;
/// Everything AutoGlow 2 writes for the user lives in its own folder. chrome_extension.key decides the AutoGlow
/// Bridge extension's ID, so carrying it over keeps the browser's extension connected.
const USER_DATA: [&str; 12] = [
    "config.json", "config.json.bak", "game_flows.json", "game_flows.json.bak", "presets", "club", "tournament", "studio", "defaults", "backups",
    "chrome_extension.key", "classic.json",
];
/// Tracked in git: only filled in when missing, never overwritten (that would block the next `git pull`)
const TRACKED_DATA: [&str; 1] = ["defaults"];
const PORT: &str = "8080";
/// Older copies moved out of the way are deleted this many days later
const OLD_KEEP_DAYS: i64 = 30;
/// Untracked files AutoGlow itself creates; anything else in a git checkout is someone's own work
const RUNTIME_FILES: [&str; 20] = [
    "venv", ".venv", "__pycache__", "*.pyc", "*.log", "*.log.*", "config.json", "config.json.*", "game_flows.json", "game_flows.json.*",
    "presets", "studio", "backups", "scratch", "chrome_extension.key", "online_signals.jsonl", ".sync_status.json", "build", "dist", "target",
];
const SKIP_DIRS: [&str; 5] = ["venv", "node_modules", "__pycache__", "site-packages", "snap"];

pub fn default_dir() -> PathBuf {
    home().join("Autoglow-2")
}
/// The new version is cloned here first, so a failed download leaves an older install untouched
fn staging_dir() -> PathBuf {
    home().join(".Autoglow-2.suit-new")
}
fn backup_root() -> PathBuf {
    home().join(".local/share/suit/autoglow-backups")
}
/// Older AutoGlow copies are moved here as <folder>-<date> instead of being deleted at once
pub fn old_copies_root() -> PathBuf {
    home().join(".autoglow-old")
}

fn canon(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// AutoGlow 1 used the same service name and also had a server.py, but no core/version.py
pub fn is_autoglow2_dir(p: &Path) -> bool {
    p.join("server.py").is_file() && p.join("core/version.py").is_file()
}

const RELEASES_API: &str = "https://api.github.com/repos/IteraThor/Autoglow-2/releases/latest";

/// The Rust AutoGlow 2: its built program or its source, next to the web interface. This is also what the one-line
/// installer puts into ~/autoglow.
fn is_rust_autoglow(p: &Path) -> bool {
    p.join("web").is_dir()
        && (p.join("autoglow").is_file()
            || std::fs::read_to_string(p.join("Cargo.toml")).is_ok_and(|t| t.lines().any(|l| l.replace(' ', "") == "name=\"autoglow\"")))
}

/// Any AutoGlow 2 folder: the Rust program, its source, or the older Python version
pub fn is_autoglow_dir(p: &Path) -> bool {
    is_autoglow2_dir(p) || is_rust_autoglow(p)
}

/// WorkingDirectory of autoglow.service, whatever it belongs to.
pub fn unit_dir() -> Option<PathBuf> {
    let t = std::fs::read_to_string(UNIT_PATH).ok()?;
    regex::Regex::new(r"(?m)^WorkingDirectory=(.+)$").unwrap().captures(&t).map(|c| PathBuf::from(c[1].trim()))
}

/// The AutoGlow 2 install SUIT manages: its git clone in ~/Autoglow-2. Every other copy is an older one.
pub fn get_install_dir() -> Option<PathBuf> {
    let git = default_dir();
    (is_autoglow_dir(&git) && git.join(".git").exists()).then_some(git)
}

/// The program a process runs, also for another user's process (then through sudo). An updated program that was
/// renamed into place still shows its path.
fn process_exe(pid: i32) -> Option<PathBuf> {
    let link = format!("/proc/{}/exe", pid);
    let s = match std::fs::read_link(&link) {
        Ok(p) => p.to_string_lossy().to_string(),
        Err(_) => {
            let r = run(&["sudo", "-n", "readlink", "--", &link], Some(5));
            if !r.ok() {
                return None;
            }
            r.stdout.trim().to_string()
        }
    };
    Some(PathBuf::from(s.trim_end_matches(" (deleted)")))
}

/// (pid, folder) of running AutoGlows: the Rust `autoglow` program, or python running a server.py or start.py.
fn autoglow_processes() -> Vec<(i32, PathBuf)> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir("/proc") else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Ok(pid) = name.parse::<i32>() else { continue };
        if let Ok(exe) = std::fs::read_link(format!("/proc/{}/exe", pid)) {
            let exe = PathBuf::from(exe.to_string_lossy().trim_end_matches(" (deleted)"));
            if exe.file_name().is_some_and(|n| n == "autoglow") {
                if let Some(d) = exe.parent() {
                    out.push((pid, d.to_path_buf()));
                }
                continue;
            }
        }
        let Ok(raw) = std::fs::read(format!("/proc/{}/cmdline", pid)) else { continue };
        let args: Vec<String> = String::from_utf8_lossy(&raw).split('\0').map(String::from).collect();
        if !args.first().map(|a| Path::new(a).file_name().map(|n| n.to_string_lossy().contains("python")).unwrap_or(false)).unwrap_or(false) {
            continue;
        }
        let Some(script) = args[1..].iter().find(|a| matches!(Path::new(a).file_name().and_then(|n| n.to_str()), Some("server.py" | "start.py"))) else {
            continue;
        };
        let p = if Path::new(script).is_absolute() {
            PathBuf::from(script)
        } else {
            match std::fs::read_link(format!("/proc/{}/cwd", pid)) {
                Ok(c) => c.join(script),
                Err(_) => continue,
            }
        };
        if let Some(parent) = p.parent() {
            out.push((pid, parent.to_path_buf()));
        }
    }
    out
}

/// The AutoGlow folder a systemd unit runs: the folder of an `autoglow` program or of a server.py it starts, or its
/// WorkingDirectory when that is an AutoGlow folder. %h and ~ stand for `home`. None for every other unit.
pub fn unit_autoglow_folder(text: &str, home: &Path) -> Option<PathBuf> {
    let expand = |s: &str| -> PathBuf {
        let s = s.replace("%h", &home.to_string_lossy());
        match s.strip_prefix('~') {
            Some("") => home.to_path_buf(),
            Some(r) if r.starts_with('/') => home.join(&r[1..]),
            _ => PathBuf::from(s),
        }
    };
    let (mut section, mut wd, mut execs) = ("", None, vec![]);
    for l in text.lines().map(str::trim) {
        if l.starts_with('[') {
            section = l;
        } else if section == "[Service]" {
            if let Some(v) = l.strip_prefix("WorkingDirectory=") {
                let v = v.trim().trim_start_matches('-');
                if !v.is_empty() {
                    wd = Some(expand(v));
                }
            } else if let Some(v) = l.strip_prefix("ExecStart=") {
                execs.push(v.trim());
            }
        }
    }
    for e in execs {
        // `bash -c "cd ~/autoglow-dev && ./autoglow"` runs from the folder after cd
        let mut cwd = wd.clone().unwrap_or_else(|| home.to_path_buf());
        let mut after_cd = false;
        let toks = e.split(|c: char| c.is_whitespace() || "'\";&|()".contains(c)).filter(|t| !t.is_empty());
        for (i, tok) in toks.enumerate() {
            // ExecStart's own prefixes (-@:+!) only on the program; later dashes are options
            let tok = if i == 0 { tok.trim_start_matches(['-', '@', ':', '+', '!']) } else { tok };
            if tok.starts_with('-') {
                continue;
            }
            let p = expand(tok);
            let p = if p.is_absolute() { p } else { cwd.join(p) };
            if after_cd {
                cwd = p;
                after_cd = false;
                continue;
            }
            after_cd = tok == "cd";
            let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
            match p.file_name().and_then(|n| n.to_str()) {
                // The program itself, not an option or a path that merely ends in "autoglow"
                Some("autoglow") if i == 0 || p.is_file() => return Some(dir),
                // AutoGlow 1 had a server.py too, in a folder named after it
                Some("server.py" | "start.py") if is_autoglow_dir(&dir) || dir.to_string_lossy().to_lowercase().contains("autoglow") => {
                    return Some(dir)
                }
                _ if p.is_dir() && is_autoglow_dir(&p) => return Some(p),
                _ => {}
            }
        }
    }
    wd.filter(|w| is_autoglow_dir(w))
}

/// A systemd service that runs another AutoGlow next to SUIT's autoglow.service.
#[derive(Debug, Clone)]
pub struct OldUnit {
    pub name: String,
    pub file: PathBuf,
    /// A `systemctl --user` unit of this user
    pub user: bool,
    pub folder: PathBuf,
}

/// Every system and user service that runs an AutoGlow, except SUIT's autoglow.service running ~/Autoglow-2.
/// Decided by what the unit runs, never by its name: autoglow-browser and the like are left alone.
pub fn find_old_units() -> Vec<OldUnit> {
    let own = canon(&default_dir());
    let mut out = vec![];
    for (file, name, user, text) in unit_files() {
        let Some(folder) = unit_autoglow_folder(&text, &home()) else { continue };
        if !user && name == SERVICE_NAME && canon(&folder) == own {
            continue;
        }
        out.push(OldUnit { name, file, user, folder });
    }
    out
}

/// (file, name, user unit, text) of the system services and this user's services. Masked units link to /dev/null
/// and read as empty.
fn unit_files() -> Vec<(PathBuf, String, bool, String)> {
    let mut out = vec![];
    for (dir, user) in [(PathBuf::from("/etc/systemd/system"), false), (home().join(".config/systemd/user"), true)] {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut files: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        files.sort();
        for file in files {
            let name = file.file_name().unwrap_or_default().to_string_lossy().to_string();
            if let Some(text) = name.ends_with(".service").then(|| std::fs::read_to_string(&file).ok()).flatten() {
                out.push((file, name, user, text));
            }
        }
    }
    out
}

/// Does the unit text name `folder` (or a file in it)? %h and ~ stand for `home`.
pub fn unit_mentions(text: &str, folder: &Path, home: &Path) -> bool {
    let h = home.to_string_lossy();
    let t = text.replace("%h", &h).replace("~/", &format!("{}/", h));
    let p = folder.to_string_lossy();
    t.match_indices(p.as_ref()).any(|(i, _)| t[i + p.len()..].chars().next().is_none_or(|c| c == '/' || c.is_whitespace() || "\"';:,=".contains(c)))
}

/// Services other than `removed` that still use `folder`, e.g. a kiosk browser loading the extension from it.
/// Such a folder stays where it is.
fn units_using(folder: &Path, removed: &[OldUnit]) -> Vec<String> {
    let c = canon(folder);
    unit_files()
        .into_iter()
        .filter(|(f, ..)| !removed.iter().any(|u| u.file == *f))
        .filter(|(_, _, _, t)| unit_mentions(t, folder, &home()) || unit_mentions(t, &c, &home()))
        .map(|(_, n, ..)| n)
        .collect()
}

/// (pid, program) of every process listening on AutoGlow's port 8080.
fn port_listeners() -> Vec<(i32, PathBuf)> {
    let filter = format!("sport = :{}", PORT);
    // Without root, ss leaves out the processes of other users
    let mut r = run(&["sudo", "-n", "ss", "-ltnpH", &filter], Some(10));
    if !r.ok() {
        r = run(&["ss", "-ltnpH", &filter], Some(10));
    }
    let mut pids: Vec<i32> = regex::Regex::new(r"pid=(\d+)").unwrap().captures_iter(&r.stdout).filter_map(|c| c[1].parse().ok()).collect();
    pids.sort();
    pids.dedup();
    pids.into_iter().map(|p| (p, process_exe(p).unwrap_or_default())).collect()
}

/// The AutoGlow folder a process on port 8080 runs from; None when it is not an AutoGlow.
fn listener_folder(pid: i32, exe: &Path) -> Option<PathBuf> {
    if exe.file_name().is_some_and(|n| n == "autoglow") {
        return exe.parent().map(Path::to_path_buf);
    }
    autoglow_processes().into_iter().find(|(p, _)| *p == pid).map(|(_, d)| d)
}

fn own_program() -> PathBuf {
    canon(&default_dir()).join("autoglow")
}

/// Older Python installs (and checkouts that still have server.py) anywhere below `root`
fn walk(root: &Path, depth: usize, max: usize, out: &mut Vec<PathBuf>) {
    if is_autoglow2_dir(root) {
        out.push(root.to_path_buf());
        return;
    }
    if depth >= max {
        return;
    }
    let Ok(rd) = std::fs::read_dir(root) else { return };
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.starts_with('.') || SKIP_DIRS.contains(&n.as_str()) {
            continue;
        }
        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            walk(&e.path(), depth + 1, max, out);
        }
    }
}

/// Every AutoGlow 2 copy on this computer except the one SUIT manages: what a service runs, what is running,
/// ~/autoglow from the one-line installer, ~/autoglow-dev and older Python installs.
pub fn find_old_installs() -> Vec<PathBuf> {
    let managed = get_install_dir();
    let mut cands = Vec::new();
    if let Some(u) = unit_dir() {
        cands.push(u);
    }
    cands.extend(find_old_units().into_iter().map(|u| u.folder));
    cands.extend(autoglow_processes().into_iter().map(|(_, d)| d));
    cands.extend(port_listeners().into_iter().filter_map(|(p, e)| listener_folder(p, &e)));
    cands.extend(["autoglow", "autoglow-dev"].map(|n| home().join(n)));
    if managed.is_none() {
        cands.push(default_dir());
    }
    for (root, max) in [(home(), 4), (PathBuf::from("/opt"), 2)] {
        if root.is_dir() {
            walk(&root, 0, max, &mut cands);
        }
    }
    let mut seen = HashSet::new();
    let staging = canon(&staging_dir());
    let managed_c = managed.as_ref().map(|m| canon(m));
    cands
        .into_iter()
        .filter(|c| {
            let k = canon(c);
            is_autoglow_dir(c) && seen.insert(k.clone()) && Some(&k) != managed_c.as_ref() && k != staging
        })
        .collect()
}

/// True for a git checkout someone works in: edits or commits not on its remote, or files that are neither
/// AutoGlow's nor written by it at runtime. Such a folder is never deleted.
fn has_local_work(p: &Path) -> bool {
    if !p.join(".git").exists() {
        return false;
    }
    let st = run_in(p, &["git", "status", "--porcelain", "--ignored", "--untracked-files=normal"], Some(15));
    let un = run_in(p, &["git", "rev-list", "--count", "HEAD", "--not", "--remotes"], Some(15));
    if !st.ok() || !un.ok() {
        return true;
    }
    let pats: Vec<glob::Pattern> = RUNTIME_FILES.iter().filter_map(|p| glob::Pattern::new(p).ok()).collect();
    for line in st.stdout.lines() {
        if line.len() < 4 {
            continue;
        }
        let (code, rel) = (&line[..2], line[3..].trim().trim_matches('"').trim_end_matches('/'));
        if code == "??" || code == "!!" {
            if !rel.split('/').any(|part| pats.iter().any(|p| p.matches(part))) {
                return true;
            }
        } else if !LEGACY_TRACKED_FILES.contains(&rel) {
            return true;
        }
    }
    un.stdout.trim().parse::<i64>().unwrap_or(0) > 0
}

pub fn get_version(dir: &Path) -> String {
    if let Ok(t) = std::fs::read_to_string(dir.join("core/version.py")) {
        return regex::Regex::new(r#"__version__\s*=\s*["']([^"']+)["']"#).unwrap().captures(&t).map(|c| c[1].to_string()).unwrap_or_default();
    }
    if !dir.join("autoglow").is_file() {
        return String::new();
    }
    // Prints "AutoGlow 2 v0.33.1"
    let r = run(&[&dir.join("autoglow").to_string_lossy(), "version"], Some(10));
    r.stdout.trim().rsplit(" v").next().filter(|_| r.ok()).unwrap_or_default().to_string()
}

#[derive(Debug, Clone)]
pub struct OldInstall {
    pub path: PathBuf,
    pub version: String,
    pub keep: bool,
    pub active: bool,
    /// Services that run it
    pub units: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct AutoGlowStatus {
    pub installed: bool,
    pub legacy: bool,
    /// Other AutoGlow copies and the services that run them; installing or updating removes them
    pub old_installs: Vec<OldInstall>,
    pub install_dir: Option<PathBuf>,
    pub version: String,
    pub is_git: bool,
    pub service_present: bool,
    pub running: bool,
    pub active_state: String,
    pub enabled: bool,
    /// The AutoGlow Bridge extension in the browsers; None while AutoGlow is not running
    pub extension: Option<ExtensionState>,
    /// What TVs and phones need from this PC; checked while the service is there
    pub screens: ScreenSetup,
}

/// The older copies with the services that run them; a service of a folder that is no copy (gone, or SUIT's own
/// folder run a second time) is listed on its own.
fn describe_old_installs() -> Vec<OldInstall> {
    let ud = unit_dir();
    let running: HashSet<PathBuf> = autoglow_processes().into_iter().map(|(_, d)| canon(&d)).collect();
    let units = find_old_units();
    let units_of = |c: &PathBuf| units.iter().filter(|u| canon(&u.folder) == *c).map(|u| u.name.clone()).collect::<Vec<_>>();
    let mut out: Vec<OldInstall> = find_old_installs()
        .into_iter()
        .map(|d| {
            let c = canon(&d);
            let names = units_of(&c);
            OldInstall {
                version: get_version(&d),
                keep: has_local_work(&d) || !units_using(&d, &units).is_empty(),
                active: !names.is_empty() || running.contains(&c) || ud.as_ref().is_some_and(|u| canon(u) == c),
                units: names,
                path: d,
            }
        })
        .collect();
    for u in &units {
        let c = canon(&u.folder);
        if !out.iter().any(|o| canon(&o.path) == c) {
            out.push(OldInstall { path: u.folder.clone(), version: String::new(), keep: true, active: true, units: units_of(&c) });
        }
    }
    out
}

pub fn get_status() -> AutoGlowStatus {
    let inst = get_install_dir();
    let unit = systemd::get_status(SERVICE_NAME, Scope::System);
    let ud = unit_dir();
    let version = inst.as_ref().map(|d| get_version(d)).unwrap_or_default();
    let service_present = unit.active_state != "nofile" && Path::new(UNIT_PATH).is_file() && inst.is_some() && ud == inst;
    AutoGlowStatus {
        installed: inst.is_some(),
        // AutoGlow 1 used the same service name
        legacy: Path::new(UNIT_PATH).is_file() && !ud.as_ref().is_some_and(|u| is_autoglow_dir(u)),
        old_installs: describe_old_installs(),
        screens: if service_present { screen_setup(&version) } else { ScreenSetup::default() },
        version,
        is_git: inst.as_ref().map(|d| d.join(".git").exists()).unwrap_or(false),
        service_present,
        running: unit.active_state == "active",
        enabled: unit.unit_file_state == "enabled",
        extension: if unit.active_state == "active" { extension_state() } else { None },
        active_state: unit.active_state,
        install_dir: inst,
    }
}

/// The AutoGlow Bridge extension in the browsers, compared with the one the running AutoGlow serves
#[derive(Debug, Clone, PartialEq)]
pub enum ExtensionState {
    Missing,
    Current(String),
    /// Older than AutoGlow serves, or a copy from an older AutoGlow install (each install has its own extension ID)
    Outdated { installed: String, latest: String, old_copy: bool },
}

/// The ID and version of this install's AutoGlow Bridge extension, as the running AutoGlow serves them (the key is per install).
fn served_extension() -> Option<(String, String)> {
    let xml = String::from_utf8(super::http::get(&format!("{}/extension/update.xml", WEB_URL), 3.0)?).ok()?;
    let id = xml.split("appid='").nth(1)?.split('\'').next()?;
    let version = xml.split("<updatecheck").nth(1)?.split("version='").nth(1)?.split('\'').next()?;
    is_extension_id(id).then(|| (id.to_string(), version.to_string()))
}

fn read_json(p: &Path) -> Option<serde_json::Value> {
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
}

fn is_extension_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

/// (extension ID, version) of every AutoGlow Bridge a browser profile's (Secure) Preferences list. Unlike the
/// profile's Extensions folder this includes copies added with "Load unpacked" (AutoGlow's README suggests it),
/// whose ID differs from the one the policy installs. The manifest comes from the preferences or, when they do
/// not keep it, from the extension's folder (absolute for unpacked ones, else below <profile>/Extensions).
pub fn bridges_in_prefs(prefs: &serde_json::Value, profile: &Path) -> Vec<(String, String)> {
    let Some(settings) = prefs["extensions"]["settings"].as_object() else { return vec![] };
    settings
        .iter()
        .filter(|(id, _)| is_extension_id(id))
        .filter_map(|(id, s)| {
            let m = if s["manifest"].is_object() {
                s["manifest"].clone()
            } else {
                let p = Path::new(s["path"].as_str()?);
                let dir = if p.is_absolute() { p.to_path_buf() } else { profile.join("Extensions").join(p) };
                read_json(&dir.join("manifest.json"))?
            };
            m["name"].as_str()?.starts_with("AutoGlow Bridge").then(|| (id.clone(), m["version"].as_str().unwrap_or("").to_string()))
        })
        .collect()
}

/// (extension ID, version) of every AutoGlow Bridge in a profile of Chromium, Chrome, Brave or Edge
fn installed_bridges() -> Vec<(String, String)> {
    let mut out = vec![];
    for b in ["chromium", "google-chrome", "BraveSoftware/Brave-Browser", "microsoft-edge"] {
        for f in ["Preferences", "Secure Preferences"] {
            let pat = format!("{}/.config/{}/*/{}", home().display(), b, f);
            for p in glob::glob(&pat).into_iter().flatten().flatten() {
                if let (Some(prefs), Some(profile)) = (read_json(&p), p.parent()) {
                    out.extend(bridges_in_prefs(&prefs, profile));
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Extension IDs the browser policies currently force-install
fn policy_ids() -> Vec<String> {
    POLICY_FILES
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .filter_map(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .flat_map(|v| v["ExtensionInstallForcelist"].as_array().cloned().unwrap_or_default())
        .filter_map(|e| e.as_str().and_then(|s| s.split(';').next()).map(String::from))
        .collect()
}

/// Is the AutoGlow service running, and the extension state while it is: cheap enough for a periodic check
pub fn live_extension() -> (bool, Option<ExtensionState>) {
    let running = systemd::get_status(SERVICE_NAME, Scope::System).active_state == "active";
    (running, if running { extension_state() } else { None })
}

/// None while AutoGlow is not running (it serves the extension, so its ID and latest version are unknown)
pub fn extension_state() -> Option<ExtensionState> {
    let (id, latest) = served_extension()?;
    // A copy SUIT's policy removes no longer runs; one loaded with --load-extension still shows in the preferences
    let removed = removed_ids();
    let found: Vec<(String, String)> = installed_bridges().into_iter().filter(|(i, _)| *i == id || !removed.contains(i)).collect();
    if found.is_empty() {
        return Some(ExtensionState::Missing);
    }
    let mine = found.iter().filter(|(i, _)| *i == id).map(|(_, v)| v.clone()).max_by_key(|v| version_key(v));
    let old_copy = found.iter().any(|(i, _)| *i != id) || policy_ids().iter().any(|i| *i != id) || removed.contains(&id);
    match mine {
        Some(v) if !old_copy && version_key(&v) >= version_key(&latest) => Some(ExtensionState::Current(v)),
        mine => {
            let installed = mine.or_else(|| found.iter().map(|(_, v)| v.clone()).max_by_key(|v| version_key(v))).unwrap_or_default();
            Some(ExtensionState::Outdated { installed, latest, old_copy })
        }
    }
}

fn remove_policy_files() -> Vec<String> {
    POLICY_FILES.iter().map(|f| f.replace("autoglow.json", REMOVE_POLICY_NAME)).collect()
}

/// Extension IDs SUIT's policy has the browsers uninstall
fn removed_ids() -> Vec<String> {
    let mut ids: Vec<String> = remove_policy_files()
        .iter()
        .filter_map(|f| read_json(Path::new(f)))
        .flat_map(|v| v["ExtensionSettings"].as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()).unwrap_or_default())
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// The ExtensionSettings policy uninstalling `old` (and keeping it from being added again)
pub fn remove_policy(old: &[String]) -> String {
    let settings: serde_json::Map<String, serde_json::Value> =
        old.iter().map(|i| (i.clone(), serde_json::json!({ "installation_mode": "removed" }))).collect();
    serde_json::json!({ "ExtensionSettings": settings }).to_string()
}

/// Makes this install's AutoGlow Bridge the only one in the browsers: the force-install policy names only its ID,
/// and every other AutoGlow Bridge (an older install's, or one added with "Load unpacked") is uninstalled by the
/// browser through SUIT's ExtensionSettings policy. `known` are IDs seen before, e.g. in the policy an update
/// replaced. Writes nothing when all is in order already. False when AutoGlow is not running or root is missing.
pub fn remove_other_bridges(known: &[String]) -> bool {
    let Some((id, _)) = served_extension() else { return false };
    let forced = policy_ids();
    if forced.iter().any(|i| *i != id) && !write_policy(&[&id]) {
        return false;
    }
    let mut old: Vec<String> = installed_bridges()
        .into_iter()
        .map(|(i, _)| i)
        .chain(forced)
        .chain(removed_ids())
        .chain(known.iter().cloned())
        .filter(|i| *i != id && is_extension_id(i))
        .collect();
    old.sort();
    old.dedup();
    // Next to every autoglow.json, so exactly the browsers AutoGlow set up get it
    let dirs: Vec<String> = POLICY_FILES.iter().filter(|f| Path::new(f).is_file()).map(|f| f.trim_end_matches("/autoglow.json").to_string()).collect();
    if old == removed_ids() && (old.is_empty() || dirs.iter().all(|d| Path::new(d).join(REMOVE_POLICY_NAME).is_file())) {
        return true;
    }
    let script = if old.is_empty() {
        format!("rm -f {}", remove_policy_files().join(" "))
    } else {
        format!(
            "for d in {}; do printf '%s\\n' {} > \"$d/{}\" && chmod 644 \"$d/{}\" || exit 1; done",
            dirs.iter().map(|d| shquote(d)).collect::<Vec<_>>().join(" "),
            shquote(&remove_policy(&old)),
            REMOVE_POLICY_NAME,
            REMOVE_POLICY_NAME
        )
    };
    let r = run(&["sudo", "-n", "bash", "-c", &script], Some(30));
    if r.code != 0 {
        log::warn!("Writing the policy removing older AutoGlow Bridges failed: {}", r.stderr.trim());
        return false;
    }
    log::info!("AutoGlow Bridge {} stays, the browsers remove {:?}", id, old);
    true
}

/// The Bridge IDs the policies name before an install or update rewrites them
fn known_bridge_ids() -> Vec<String> {
    policy_ids().into_iter().chain(removed_ids()).collect()
}

/// Writes the browser policy for the same browsers as AutoGlow's install.sh, plus every browser that already has one.
/// An open browser applies it within seconds.
fn write_policy(ids: &[&str]) -> bool {
    let list: Vec<String> = ids.iter().map(|id| format!("\"{};{}/extension/update.xml\"", id, WEB_URL)).collect();
    let policy = format!("{{\"ExtensionInstallForcelist\": [{}]}}", list.join(", "));
    let existing: Vec<String> = POLICY_FILES.iter().filter(|f| Path::new(f).is_file()).map(|f| f.trim_end_matches("/policies/managed/autoglow.json").to_string()).collect();
    let script = format!(
        "has() {{ command -v \"$1\" >/dev/null 2>&1; }}; dirs='/etc/opt/chrome /etc/chromium {}'; \
         if has chromium-browser || [ -d /snap/chromium ]; then dirs=\"$dirs /etc/chromium-browser\"; fi; \
         if has brave-browser || has brave; then dirs=\"$dirs /etc/brave\"; fi; \
         if has microsoft-edge || has microsoft-edge-stable; then dirs=\"$dirs /etc/opt/edge\"; fi; \
         for d in $dirs; do mkdir -p \"$d/policies/managed\" && printf '%s\\n' {} > \"$d/policies/managed/autoglow.json\" \
         && chmod 644 \"$d/policies/managed/autoglow.json\" || exit 1; done",
        existing.join(" "),
        shquote(&policy)
    );
    let r = run(&["sudo", "-n", "bash", "-c", &script], Some(30));
    if r.code != 0 {
        log::warn!("Writing the AutoGlow Bridge browser policy failed: {}", r.stderr.trim());
    }
    r.code == 0
}

fn browser_running() -> bool {
    ["chromium", "chrome", "brave", "msedge"].iter().any(|b| run(&["pgrep", "-f", &format!("/{}", b)], Some(5)).code == 0)
}

/// Makes Chromium, Chrome, Brave and Edge install the AutoGlow Bridge extension from the running AutoGlow.
pub fn install_extension() -> (bool, String) {
    let Some((id, _)) = served_extension() else {
        return (false, tr("Start AutoGlow first: the browser gets the extension from it."));
    };
    if !write_policy(&[&id]) || !remove_other_bridges(&[]) {
        return (false, tr("Could not set up the AutoGlow Bridge extension (administrator rights needed)."));
    }
    (true, tr("AutoGlow Bridge is set up. An open browser adds it within a few seconds, otherwise the next time it starts."))
}

/// Removes every AutoGlow Bridge from the browsers and installs the latest one fresh: an extension taken off the
/// force-install policy is uninstalled by the browser, putting it back installs the version AutoGlow serves now.
pub fn reinstall_extension() -> (bool, String) {
    let Some((id, latest)) = served_extension() else {
        return (false, tr("Start AutoGlow first: the browser gets the extension from it."));
    };
    let admin_err = || (false, tr("Could not set up the AutoGlow Bridge extension (administrator rights needed)."));
    // Copies from older installs or "Load unpacked" go through SUIT's removal policy, this one through the force-install list
    if !remove_other_bridges(&[]) {
        return admin_err();
    }
    let open = browser_running();
    if open && !installed_bridges().is_empty() {
        if !write_policy(&[]) {
            return admin_err();
        }
        let t = Instant::now();
        while !installed_bridges().is_empty() && t.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(500));
        }
        let left = installed_bridges();
        if !left.is_empty() {
            log::warn!("The browser did not remove AutoGlow Bridge in time: {:?}", left);
        }
    }
    if !write_policy(&[&id]) {
        return admin_err();
    }
    if !open {
        return (true, trf("AutoGlow Bridge {version} is installed the next time the browser starts.", &[("version", &latest)]));
    }
    (true, trf("AutoGlow Bridge is reinstalled. The browser adds version {version} within a few seconds.", &[("version", &latest)]))
}

/// AutoGlow's own setup.sh: system packages, venv, browser extension policy and the service.
pub fn run_setup(dir: &Path) -> (bool, String) {
    let r = run_in(dir, &["sudo", "-n", "bash", &dir.join("setup.sh").to_string_lossy()], Some(SETUP_TIMEOUT));
    if r.timed_out {
        return (false, "AutoGlow setup timed out.".into());
    }
    if r.code != 0 {
        let src = if r.stderr.trim().is_empty() { r.stdout.trim() } else { r.stderr.trim() };
        let tail = src.lines().last().unwrap_or("unknown error").to_string();
        log::warn!("AutoGlow setup.sh failed: {}", r.stderr);
        return (false, trf("AutoGlow setup failed: {error}", &[("error", &tail)]));
    }
    (true, "AutoGlow 2 is installed and running.".into())
}

fn clone(dest: &Path) -> (bool, String) {
    let _ = std::fs::remove_dir_all(dest);
    let r = run(&["git", "clone", "--depth", "1", REPO_URL, &dest.to_string_lossy()], Some(180));
    if r.code != 0 {
        log::warn!("AutoGlow clone failed: {}", r.stderr.trim());
        let _ = std::fs::remove_dir_all(dest);
        return (false, "Download failed. Check internet connection.".into());
    }
    (true, String::new())
}

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)?.flatten() {
        let t = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &t)?;
        } else {
            std::fs::copy(e.path(), t)?;
        }
    }
    Ok(())
}

/// Copies the user's data from `src`. What `dst` already has is only replaced with `overwrite`, and files tracked in
/// git never. Returns the names copied.
fn copy_user_data(src: &Path, dst: &Path, overwrite: bool) -> std::io::Result<Vec<&'static str>> {
    std::fs::create_dir_all(dst)?;
    let mut done = vec![];
    for n in USER_DATA {
        let (s, d) = (src.join(n), dst.join(n));
        if !s.exists() || (d.exists() && (!overwrite || TRACKED_DATA.contains(&n))) {
            continue;
        }
        if s.is_dir() {
            copy_tree(&s, &d)?;
        } else {
            std::fs::copy(&s, &d)?;
        }
        done.push(n);
    }
    Ok(done)
}

/// Stop and remove the service, the browser extension policies (SUIT's removal one too) and the SELinux labels of old copies.
fn remove_system_parts(old: &[PathBuf]) -> bool {
    let script = format!(
        "systemctl disable --now {} 2>/dev/null || true; rm -f {} {} {}; {}",
        SERVICE_NAME,
        UNIT_PATH,
        PORT80_DROPIN,
        remove_policy_files().join(" "),
        forget_folders_script(old)
    );
    let r = run(&["sudo", "-n", "bash", "-c", &script], Some(60));
    if r.code != 0 {
        log::warn!("Removing the old AutoGlow service failed: {}", r.stderr.trim());
    }
    r.code == 0
}

/// Shell commands dropping the browser extension policies and SELinux labels of old copies, then reloading systemd
fn forget_folders_script(old: &[PathBuf]) -> String {
    let selinux: String = old
        .iter()
        .map(|d| format!("semanage fcontext -d {} 2>/dev/null || true;", shquote(&format!("{}/venv/bin(/.*)?", d.display()))))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "rm -f {}; if command -v semanage >/dev/null 2>&1; then {} fi; systemctl daemon-reload",
        if old.is_empty() { String::new() } else { POLICY_FILES.join(" ") },
        if selinux.is_empty() { "true;".to_string() } else { selinux }
    )
}

/// Stops, disables and deletes the services, so the old copies no longer start at boot.
fn remove_units(units: &[OldUnit], old: &[PathBuf]) -> bool {
    let sys: String = units
        .iter()
        .filter(|u| !u.user)
        .map(|u| format!("systemctl disable --now {} 2>/dev/null || true; rm -f -- {}; ", shquote(&u.name), shquote(&u.file.to_string_lossy())))
        .collect();
    let mut ok = true;
    if !sys.is_empty() || !old.is_empty() {
        let r = run(&["sudo", "-n", "bash", "-c", &format!("{}{}", sys, forget_folders_script(old))], Some(120));
        if r.code != 0 {
            log::warn!("Removing the old AutoGlow services failed: {}", r.stderr.trim());
            ok = false;
        }
    }
    let user: Vec<&OldUnit> = units.iter().filter(|u| u.user).collect();
    for u in &user {
        let r = run(&["systemctl", "--user", "disable", "--now", &u.name], Some(60));
        if !r.ok() {
            log::warn!("systemctl --user disable --now {} failed: {}", u.name, r.stderr.trim());
        }
        if let Err(e) = std::fs::remove_file(&u.file) {
            log::warn!("Could not delete {}: {}", u.file.display(), e);
            ok = false;
        }
    }
    if !user.is_empty() {
        run(&["systemctl", "--user", "daemon-reload"], Some(30));
    }
    ok
}

/// SIGTERM, then SIGKILL for what is still running after 5 s; another user's process through sudo.
fn kill_all(pids: Vec<i32>) {
    let signal = |p: i32, sig: i32, name: &str| unsafe { libc::kill(p, sig) } == 0 || run(&["sudo", "-n", "kill", name, "--", &p.to_string()], Some(5)).ok();
    let mut pids: Vec<i32> = pids.into_iter().filter(|p| signal(*p, libc::SIGTERM, "-TERM")).collect();
    let end = Instant::now() + Duration::from_secs(5);
    while !pids.is_empty() && Instant::now() < end {
        pids.retain(|p| Path::new(&format!("/proc/{}", p)).exists());
        std::thread::sleep(Duration::from_millis(200));
    }
    for p in pids {
        signal(p, libc::SIGKILL, "-KILL");
    }
}

/// ~/x for a folder in the home folder
fn tilde(p: &Path) -> String {
    match p.strip_prefix(home()) {
        Ok(r) => format!("~/{}", r.display()),
        Err(_) => p.display().to_string(),
    }
}

/// Moves an old copy to ~/.autoglow-old/<folder>-<date>, so it can no longer run but is still there for a while.
fn move_aside(p: &Path, date: &str) -> Result<PathBuf, String> {
    // Guard against ever moving anything but an AutoGlow folder
    let c = canon(p);
    if !is_autoglow_dir(p) || c == canon(&home()) || c.components().count() < 3 {
        return Err(format!("{} is not an AutoGlow folder", p.display()));
    }
    let root = old_copies_root();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let base = format!("{}-{}", c.file_name().unwrap_or_default().to_string_lossy(), date);
    let mut dst = root.join(&base);
    let mut i = 2;
    while dst.exists() {
        dst = root.join(format!("{}-{}", base, i));
        i += 1;
    }
    if let Err(e) = std::fs::rename(p, &dst) {
        // Another disk (/opt), or a folder only root may change
        let r = run(&["sudo", "-n", "mv", "-T", "--", &p.to_string_lossy(), &dst.to_string_lossy()], Some(600));
        if !r.ok() {
            return Err(format!("{}: {}", e, r.stderr.trim()));
        }
    }
    Ok(dst)
}

/// Is a folder in ~/.autoglow-old (named <folder>-<date>, maybe with -2 and so on) older than OLD_KEEP_DAYS?
pub fn old_copy_expired(name: &str, today: chrono::NaiveDate) -> bool {
    let Some(c) = regex::Regex::new(r"-(\d{4}-\d{2}-\d{2})(?:-\d+)?$").unwrap().captures(name) else { return false };
    chrono::NaiveDate::parse_from_str(&c[1], "%Y-%m-%d").is_ok_and(|d| (today - d).num_days() > OLD_KEEP_DAYS)
}

/// Deletes the copies in ~/.autoglow-old that were moved there more than 30 days ago.
fn prune_old_copies(today: chrono::NaiveDate) -> Vec<String> {
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(old_copies_root()) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if !e.file_type().is_ok_and(|t| t.is_dir()) || !old_copy_expired(&name, today) {
            continue;
        }
        if std::fs::remove_dir_all(&p).is_err() {
            // Files an older setup created as root
            run(&["sudo", "-n", "rm", "-rf", "--", &p.to_string_lossy()], Some(120));
        }
        if p.exists() {
            log::warn!("Could not delete the old AutoGlow copy {}", p.display());
        } else {
            log::info!("Deleted the old AutoGlow copy {}", p.display());
            out.push(trf("Deleted {path}, it was moved there more than {days} days ago.", &[("path", &tilde(&p)), ("days", &OLD_KEEP_DAYS)]));
        }
    }
    out
}

/// Makes `target` (~/Autoglow-2, or its new clone) the only AutoGlow on this computer, before its service starts:
/// services that run another copy are stopped, disabled and deleted, a copy still on port 8080 is stopped, the
/// user's data `target` lacks is copied from the old copies, and those are moved to ~/.autoglow-old.
/// Returns what was done, one line each; nothing when there was nothing to do.
fn remove_other_copies(target: &Path, has_own_data: bool) -> Result<Vec<String>, String> {
    let today = chrono::Local::now().date_naive();
    let mut report = prune_old_copies(today);
    let units = find_old_units();
    let own_dir = canon(&default_dir());
    let running: HashSet<PathBuf> = autoglow_processes().into_iter().map(|(_, d)| canon(&d)).collect();
    // A folder that stays (it has work in it, or another service uses it) only matters while something runs it
    let old: Vec<PathBuf> = find_old_installs()
        .into_iter()
        .filter(|d| {
            let c = canon(d);
            units.iter().any(|u| canon(&u.folder) == c) || running.contains(&c) || (!has_local_work(d) && units_using(d, &units).is_empty())
        })
        .collect();
    // An AutoGlow on port 8080 that is not ~/Autoglow-2/autoglow is stopped; any other program there is not ours to stop
    let mut on_port = vec![];
    for (pid, exe) in port_listeners().into_iter().filter(|(_, e)| canon(e) != own_program()) {
        match listener_folder(pid, &exe) {
            Some(d) if canon(&d) == own_dir => {}
            Some(d) => on_port.push((pid, d)),
            None => {
                let program = if exe.as_os_str().is_empty() { tr("another program") } else { exe.display().to_string() };
                return Err(trf("Port 8080 is used by {program}, not by AutoGlow. Stop it, then try again.", &[("program", &program)]));
            }
        }
    }
    if units.is_empty() && old.is_empty() && on_port.is_empty() {
        return Ok(report);
    }
    log::info!("Older AutoGlow copies: folders {:?}, services {:?}, on port {}: {:?}", old, units, PORT, on_port);

    // The copy the service ran is the one in use; otherwise the most recently saved settings win.
    let ud = unit_dir().map(|u| canon(&u));
    let mut by_age = old.clone();
    by_age.sort_by_key(|d| std::cmp::Reverse(std::fs::metadata(d.join("config.json")).and_then(|m| m.modified()).ok()));
    let mut primary = old.iter().find(|d| Some(canon(d)) == ud).cloned();
    if primary.is_none() && !(has_own_data && target.join("config.json").exists()) {
        primary = by_age.iter().find(|d| d.join("config.json").is_file()).cloned();
    }
    if !old.is_empty() {
        let backup = backup_root().join(chrono::Local::now().format("%Y%m%d-%H%M%S").to_string());
        let mut sources: Vec<PathBuf> = old.to_vec();
        if has_own_data && primary.is_some() {
            sources.push(target.to_path_buf());
        }
        for (i, d) in sources.iter().enumerate() {
            let dst = backup.join(format!("{}-{}", i + 1, d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
            if let Err(e) = copy_user_data(d, &dst, true).and_then(|_| std::fs::write(dst.join("ORIGIN.txt"), format!("{}\n", d.display()))) {
                log::error!("Failed backing up AutoGlow user data: {}", e);
                return Err(trf("Could not back up the older AutoGlow profiles: {error}", &[("error", &e)]));
            }
        }
        log::info!("Backed up AutoGlow user data to {}", backup.display());
    }

    // 1. Services, so nothing starts an old copy again
    if !remove_units(&units, &old) {
        return Err(tr("Failed removing the AutoGlow service."));
    }
    for u in &units {
        let scope = if u.user { "user" } else { "system" };
        log::info!("Removed {} service {} ({}), it ran {}", scope, u.name, u.file.display(), u.folder.display());
        report.push(trf("Stopped and removed the service {unit} ({path}).", &[("unit", &u.name), ("path", &tilde(&u.folder))]));
    }
    // 2. Copies started by hand, or still on port 8080
    let targets: HashSet<PathBuf> = old.iter().map(|d| canon(d)).collect();
    let mut pids: Vec<i32> = autoglow_processes().into_iter().filter(|(_, f)| targets.contains(&canon(f))).map(|(p, _)| p).collect();
    pids.extend(on_port.iter().map(|(p, _)| *p));
    pids.sort();
    pids.dedup();
    kill_all(pids);
    for (pid, d) in &on_port {
        log::info!("Stopped AutoGlow {} on port {} (pid {})", d.display(), PORT, pid);
        report.push(trf("Stopped the AutoGlow from {path} that used port 8080.", &[("path", &tilde(d))]));
    }
    // 3. The user's data
    let r = (|| -> std::io::Result<Vec<String>> {
        let mut lines = vec![];
        let mut order: Vec<&PathBuf> = primary.iter().collect();
        order.extend(by_age.iter().filter(|d| Some(*d) != primary.as_ref()));
        for d in order {
            let mut got = copy_user_data(d, target, Some(d) == primary.as_ref())?;
            // Profiles that exist only in the other copies: AutoGlow imports presets/*.json on start
            if d.join("presets").is_dir() && !got.contains(&"presets") {
                std::fs::create_dir_all(target.join("presets"))?;
                for f in std::fs::read_dir(d.join("presets"))?.flatten() {
                    let n = f.file_name();
                    if n.to_string_lossy().ends_with(".json") && !target.join("presets").join(&n).exists() {
                        std::fs::copy(f.path(), target.join("presets").join(&n))?;
                        if !got.contains(&"presets") {
                            got.push("presets");
                        }
                    }
                }
            }
            if !got.is_empty() {
                log::info!("Carried over {:?} from {}", got, d.display());
                lines.push(trf("Carried over {files} from {path}.", &[("files", &got.join(", ")), ("path", &tilde(d))]));
            }
        }
        Ok(lines)
    })();
    match r {
        Ok(lines) => report.extend(lines),
        Err(e) => {
            log::error!("Failed carrying over AutoGlow user data: {}", e);
            return Err(trf("Could not carry over the older AutoGlow profiles: {error}", &[("error", &e)]));
        }
    }
    // 4. The folders, out of the way instead of deleted
    let date = today.format("%Y-%m-%d").to_string();
    for d in &old {
        if has_local_work(d) {
            log::warn!("Keeping {}: it has git changes not on its remote", d.display());
            report.push(trf("Kept {path} where it is: it has changes that are not on GitHub. Nothing starts it any more.", &[("path", &tilde(d))]));
            continue;
        }
        let users = units_using(d, &units);
        if !users.is_empty() {
            log::warn!("Keeping {}: {:?} still use it", d.display(), users);
            report.push(trf(
                "Kept {path} where it is: {units} still uses it. Nothing starts this AutoGlow any more.",
                &[("path", &tilde(d)), ("units", &users.join(", "))],
            ));
            continue;
        }
        match move_aside(d, &date) {
            Ok(dst) => {
                log::info!("Moved the older AutoGlow copy {} to {}", d.display(), dst.display());
                report.push(trf("Moved {path} to {dest}.", &[("path", &tilde(d)), ("dest", &tilde(&dst))]));
            }
            Err(e) => {
                log::error!("Could not move {}: {}", d.display(), e);
                report.push(trf("Could not move {path}: {error}", &[("path", &tilde(d)), ("error", &e)]));
            }
        }
    }
    Ok(report)
}

/// After the service started: port 8080 must belong to ~/Autoglow-2/autoglow and serve the current menu.
fn verify_running() -> Result<(), String> {
    let own = own_program();
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        let listeners = port_listeners();
        let page = super::http::get(&format!("{}/", WEB_URL), 3.0).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
        let err = match listeners.iter().find(|(_, e)| canon(e) != own) {
            Some((_, e)) => Some(trf("Port 8080 belongs to {program}, not to {path}.", &[("program", &e.display()), ("path", &tilde(&own))])),
            None if listeners.is_empty() || page.is_empty() => Some(tr("AutoGlow does not answer on port 8080.")),
            None if !(page.contains("data-view=\"dashboard\"") && page.contains("data-view=\"overlay\"")) => {
                Some(tr("AutoGlow on port 8080 shows no Dashboard and Overlay, it is an outdated version."))
            }
            None => None,
        };
        match err {
            None => return Ok(()),
            Some(e) if Instant::now() >= end => {
                log::warn!("AutoGlow check failed: {} (listeners {:?})", e, listeners);
                return Err(e);
            }
            Some(_) => std::thread::sleep(Duration::from_secs(1)),
        }
    }
}

/// The result message, with what was done to older copies below it
fn with_report(msg: &str, report: &[String]) -> String {
    if report.is_empty() {
        return msg.to_string();
    }
    let lines: Vec<String> = report.iter().map(|l| format!("• {}", l)).collect();
    format!("{}\n\n{}\n{}", tr(msg), tr("Older AutoGlow copies:"), lines.join("\n"))
}

/// The setup's result, checked: only ~/Autoglow-2 may answer on port 8080.
fn finish(setup: (bool, String), report: &[String]) -> (bool, String) {
    let (ok, msg) = setup;
    if !ok {
        return (false, with_report(&msg, report));
    }
    match verify_running() {
        Ok(()) => (true, with_report(&msg, report)),
        Err(e) => (false, with_report(&e, report)),
    }
}

/// Install (or repair) AutoGlow 2 in ~/Autoglow-2; every other copy is taken out, its data carried over.
pub fn install() -> (bool, String) {
    let known = known_bridge_ids();
    let inst = get_install_dir();
    let dd = default_dir();
    if inst.is_none() && dd.exists() && std::fs::read_dir(&dd).map(|mut r| r.next().is_some()).unwrap_or(false) {
        if !find_old_installs().iter().any(|o| canon(o) == canon(&dd)) {
            return (false, trf("{path} already exists and is not an AutoGlow 2 folder.", &[("path", &dd.display())]));
        }
        if has_local_work(&dd) {
            return (false, trf("{path} has changes that are not on GitHub. Move the folder and try again.", &[("path", &dd.display())]));
        }
    }
    let target = match &inst {
        Some(d) => d.clone(),
        None => {
            let (ok, msg) = clone(&staging_dir());
            if !ok {
                return (ok, msg);
            }
            staging_dir()
        }
    };
    let report = match remove_other_copies(&target, inst.is_some()) {
        Ok(r) => r,
        Err(e) => return (false, e),
    };
    if target == staging_dir() {
        if let Err(e) = std::fs::rename(staging_dir(), &dd) {
            return (false, with_report(&trf("AutoGlow setup failed: {error}", &[("error", &e)]), &report));
        }
    }
    with_one_bridge(finish(run_setup(&dd), &report), &known)
}

/// After a successful install or update: the browsers keep only the new install's AutoGlow Bridge.
/// `known` are the Bridge IDs the policies named before; a failure here is logged, the install stands.
fn with_one_bridge(result: (bool, String), known: &[String]) -> (bool, String) {
    if result.0 && !remove_other_bridges(known) {
        log::warn!("Could not make the browsers drop older AutoGlow Bridge copies");
    }
    result
}

/// Puts the latest release's ready-built program into the git folder, so the update does not compile.
/// False (nothing changed) when there is no build for this CPU or the download fails.
fn fetch_latest_binary(dir: &Path) -> bool {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        _ => return false,
    };
    let Some(tag) = super::http::get_json(RELEASES_API, 15.0).and_then(|j| j["tag_name"].as_str().map(String::from)) else {
        return false;
    };
    let url = format!("https://github.com/IteraThor/Autoglow-2/releases/download/{tag}/autoglow-linux-{arch}.tar.gz");
    let tmp = std::env::temp_dir().join(format!("suit-autoglow-bin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    if std::fs::create_dir_all(&tmp).is_err() {
        return false;
    }
    let tarball = tmp.join("a.tar.gz");
    let ok = super::http::download(&url, &tarball, 300.0).is_ok()
        && run_in(&tmp, &["tar", "-xzf", "a.tar.gz", "./autoglow"], Some(60)).code == 0
        && std::fs::copy(tmp.join("autoglow"), dir.join(".autoglow.new")).is_ok()
        && std::fs::set_permissions(dir.join(".autoglow.new"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).is_ok()
        // Renamed into place, so a running AutoGlow keeps its program until it restarts
        && std::fs::rename(dir.join(".autoglow.new"), dir.join("autoglow")).is_ok();
    let _ = std::fs::remove_dir_all(&tmp);
    ok
}

/// install.sh of the git folder, with the program already in place (what setup.sh does after fetching a release)
fn run_installer_from_source(dir: &Path) -> (bool, String) {
    let r = run_in(
        dir,
        &["sudo", "-n", "env", &format!("AUTOGLOW_DIR={}", dir.display()), "AUTOGLOW_FROM_SOURCE=1", "bash", &dir.join("install.sh").to_string_lossy()],
        Some(SETUP_TIMEOUT),
    );
    if r.timed_out {
        return (false, "AutoGlow setup timed out.".into());
    }
    if r.code != 0 {
        let out = format!("{}\n{}", r.stdout, r.stderr);
        let tail = out.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("unknown error").to_string();
        log::warn!("AutoGlow install.sh failed: {}", out.trim());
        return (false, trf("AutoGlow setup failed: {error}", &[("error", &tail)]));
    }
    (true, "AutoGlow 2 is installed and running.".into())
}

/// "0.33.1" -> (0, 33, 1)
pub fn version_key(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches('v').split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn check_update() -> super::update::UpdateInfo {
    match get_install_dir() {
        Some(d) => super::update::check_update(Some(&d)),
        None => super::update::UpdateInfo {
            error: Some("AutoGlow was not installed with git, so it cannot update here.".into()),
            ..Default::default()
        },
    }
}

pub fn update() -> (bool, String) {
    let Some(dir) = get_install_dir() else {
        return (false, "AutoGlow was not installed with git, so it cannot update here.".into());
    };
    let known = known_bridge_ids();
    // Coming from 2.1: keep the user's flows, then drop the local edits that block the pull
    let mut flows = None;
    for rel in LEGACY_TRACKED_FILES {
        let tracked = run_in(&dir, &["git", "ls-files", "--error-unmatch", rel], Some(15)).code == 0;
        if tracked && run_in(&dir, &["git", "diff", "--quiet", "--", rel], Some(15)).code != 0 {
            if rel == "game_flows.json" {
                flows = std::fs::read(dir.join(rel)).ok();
            }
            run_in(&dir, &["git", "checkout", "--", rel], Some(15));
        }
    }
    let r = run_in(&dir, &["git", "pull", "--ff-only", "origin", "main"], Some(120));
    // presets/ is regenerated from config.json, only the flows are restored
    if let Some(f) = flows {
        let _ = std::fs::write(dir.join("game_flows.json"), f);
    }
    if r.code != 0 {
        log::warn!("AutoGlow git pull failed: {}", r.stderr.trim());
        return (false, "Update download failed. Local changes in the AutoGlow folder may block it.".into());
    }
    // Prefer the latest release's ready-built program; compiling (setup.sh) takes many minutes
    let prebuilt = fetch_latest_binary(&dir);
    let report = match remove_other_copies(&dir, true) {
        Ok(r) => r,
        Err(e) => return (false, e),
    };
    let (ok, msg) = with_one_bridge(finish(if prebuilt { run_installer_from_source(&dir) } else { run_setup(&dir) }, &report), &known);
    if !ok {
        return (ok, msg);
    }
    let v = get_version(&dir);
    let done = if v.is_empty() { tr("AutoGlow 2 updated to the latest version.") } else { trf("AutoGlow 2 updated to {version}.", &[("version", &v)]) };
    (true, with_report(&done, &report))
}

pub fn start() -> bool {
    systemd::reset_failed(SERVICE_NAME, Scope::System);
    systemd::start_unit_scoped(SERVICE_NAME, Scope::System)
}

pub fn stop() -> bool {
    systemd::stop_unit_scoped(SERVICE_NAME, Scope::System)
}

pub fn restart() -> bool {
    systemd::reset_failed(SERVICE_NAME, Scope::System);
    systemd::restart_unit_scoped(SERVICE_NAME, Scope::System)
}

pub fn set_enabled(enabled: bool) -> bool {
    let a = if enabled { "enable" } else { "disable" };
    let r = run(&["sudo", "-n", "systemctl", a, SERVICE_NAME], Some(10));
    if r.code != 0 {
        log::warn!("systemctl {} autoglow failed: {}", a, r.stderr.trim());
    }
    r.code == 0
}

// ---------------------------------------------------------------- TV screens

/// The same file AutoGlow's install.sh writes
const WIFI_CONF: &str = "/etc/NetworkManager/conf.d/90-autoglow-wifi-powersave.conf";
const WIFI_CONF_TEXT: &str = "[connection]\n# AutoGlow: TVs stutter when the PC saves power on WiFi\nwifi.powersave = 2\n";
const PORT80_DROPIN: &str = "/etc/systemd/system/autoglow.service.d/port80.conf";
/// The first AutoGlow that also answers on port 80: the short address http://<PC>/tv
const PORT80_SINCE: &str = "0.74.0";

/// What TVs, phones and other screens need from this PC (AutoGlow's install.sh sets the same); all false: ready.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScreenSetup {
    /// The firewall blocks 8080 (or 80)
    pub firewall_closed: bool,
    /// The service may not use port 80
    pub no_port80: bool,
    /// Connected WiFi devices that save power: TVs stutter
    pub wifi_power_save: Vec<String>,
}

impl ScreenSetup {
    pub fn ready(&self) -> bool {
        !self.firewall_closed && !self.no_port80 && self.wifi_power_save.is_empty()
    }
}

/// Whether firewalld's --list-ports opens a TCP port: "8080/tcp" or a range "1025-65535/tcp"
pub fn port_listed(list: &str, port: u16) -> bool {
    list.split_whitespace().any(|p| {
        let Some((range, "tcp")) = p.split_once('/') else { return false };
        let (a, b) = range.split_once('-').unwrap_or((range, range));
        matches!((a.parse::<u16>(), b.parse::<u16>()), (Ok(a), Ok(b)) if a <= port && port <= b)
    })
}

fn sudo(args: &[&str], timeout: u64) -> super::util::Output {
    let mut a = vec!["sudo", "-n"];
    a.extend_from_slice(args);
    run(&a, Some(timeout))
}

pub fn screen_setup(version: &str) -> ScreenSetup {
    let port80 = !version.is_empty() && version_key(version) >= version_key(PORT80_SINCE);
    // not firewall-cmd --state: it waits 10 s for a firewalld that does not run
    let firewall_closed = run(&["systemctl", "is-active", "firewalld"], Some(10)).stdout.trim() == "active" && {
        let ports = sudo(&["firewall-cmd", "--list-ports"], 10).stdout;
        let http = sudo(&["firewall-cmd", "--list-services"], 10).stdout.split_whitespace().any(|s| s == "http");
        !port_listed(&ports, 8080) || (port80 && !http && !port_listed(&ports, 80))
    };
    let unit = run(&["systemctl", "show", SERVICE_NAME, "-p", "User", "-p", "AmbientCapabilities"], Some(10)).stdout;
    let prop = |k: &str| unit.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").to_string();
    let user = prop("User=");
    let no_port80 = port80 && !(user.is_empty() || user == "root" || prop("AmbientCapabilities=").contains("cap_net_bind_service"));
    let wifi_power_save = run(&["nmcli", "-t", "-f", "DEVICE,TYPE,STATE", "device"], Some(10))
        .stdout
        .lines()
        .filter_map(|l| match l.split(':').collect::<Vec<_>>()[..] {
            [dev, "wifi", "connected", ..] => Some(dev.to_string()),
            _ => None,
        })
        .filter(|d| run(&["iw", "dev", d, "get", "power_save"], Some(5)).stdout.contains(": on"))
        .collect();
    ScreenSetup { firewall_closed, no_port80, wifi_power_save }
}

/// Sets what is missing the way AutoGlow's install.sh does, so it counts at once and after a restart; then checks again.
pub fn fix_screen_setup(need: &ScreenSetup, version: &str) -> (bool, String) {
    if need.firewall_closed {
        sudo(&["firewall-cmd", "--permanent", "--add-port=8080/tcp"], 20);
        sudo(&["firewall-cmd", "--permanent", "--add-service=http"], 20);
        sudo(&["firewall-cmd", "--reload"], 30);
    }
    if need.no_port80 {
        let _ = sudo(&["mkdir", "-p", "/etc/systemd/system/autoglow.service.d"], 10).ok()
            && super::util::sudo_write(PORT80_DROPIN, "[Service]\n# Port 80 too, so TVs open http://<PC>/tv without a port\nAmbientCapabilities=CAP_NET_BIND_SERVICE\n")
            && sudo(&["systemctl", "daemon-reload"], 30).ok()
            // only a running AutoGlow: one stopped on purpose stays stopped
            && sudo(&["systemctl", "try-restart", SERVICE_NAME], 60).ok();
    }
    if !need.wifi_power_save.is_empty() {
        super::util::sudo_write(WIFI_CONF, WIFI_CONF_TEXT);
        sudo(&["nmcli", "general", "reload", "conf"], 20);
        for d in &need.wifi_power_save {
            sudo(&["iw", "dev", d, "set", "power_save", "off"], 10);
        }
    }
    let after = screen_setup(version);
    if after.ready() {
        return (true, tr("AutoGlow is ready for TV screens."));
    }
    log::warn!("TV screen settings still missing after the fix: {:?}", after);
    (false, tr("Some settings could not be set. Try Repair in the ⋮ menu."))
}

/// SUIT's clone in ~/Autoglow-2: a folder that only holds AutoGlow
pub fn is_own_folder(d: &Path) -> bool {
    d == default_dir()
}

pub fn uninstall(remove_files: bool) -> (bool, String) {
    let inst = get_install_dir();
    if !remove_system_parts(&inst.iter().cloned().collect::<Vec<_>>()) {
        return (false, "Failed removing the AutoGlow service.".into());
    }
    // Only the folder SUIT cloned itself is deleted, never a copy the user set up elsewhere
    if let Some(d) = inst.filter(|d| remove_files && is_own_folder(d)) {
        if let Err(e) = std::fs::remove_dir_all(&d) {
            return (false, trf("Uninstall failed: {error}", &[("error", &e)]));
        }
        return (true, "AutoGlow 2 removed.".into());
    }
    (true, "AutoGlow 2 service removed, its folder was kept.".into())
}
