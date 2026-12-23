//! What every kiosk browser loads next to SUIT's own extension, from GitHub releases: an ad blocker, and an add-on
//! that answers cookie popups, which nobody can tap away on a kiosk screen. Each version has its own folder: with
//! the files changed in place a profile would keep running the older version's cached background script (see
//! kiosk.rs copy_extension).
use super::autoglow::version_key;
use super::util::{home, run};
use super::{http, kiosk_screens};
use std::path::{Path, PathBuf};
use std::time::Duration;

const CHECK_EVERY: Duration = Duration::from_secs(24 * 3600);

struct Addon {
    name: &'static str,
    repo: &'static str,
    /// How the name of its Chromium build ends in a release.
    zip: &'static str,
    /// Its folder in ~/.local/share/suit.
    dir: &'static str,
}

const ADDONS: [Addon; 2] = [
    Addon { name: "uBlock Origin Lite", repo: "uBlockOrigin/uBOL-home", zip: ".chromium.zip", dir: "adblock" },
    Addon { name: "I Still Don't Care About Cookies", repo: "OhMyGuus/I-Still-Dont-Care-About-Cookies", zip: "-chrome-source.zip", dir: "nocookies" },
];

impl Addon {
    fn root(&self) -> PathBuf {
        home().join(".local/share/suit").join(self.dir)
    }
}

fn versions(root: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("manifest.json").is_file()).collect();
    v.sort_by_key(|p| version_key(&p.file_name().unwrap_or_default().to_string_lossy()));
    v
}

/// The newest version of each add-on on this PC.
pub fn installed() -> Vec<PathBuf> {
    ADDONS.iter().filter_map(|a| versions(&a.root()).pop()).collect()
}

/// Is every add-on on this PC?
pub fn complete() -> bool {
    installed().len() == ADDONS.len()
}

/// Version, address and sha256 of the Chromium build in a GitHub release, the file ending in `zip`.
pub fn chromium_build(release: &serde_json::Value, zip: &str) -> Option<(String, String, String)> {
    let tag = release["tag_name"].as_str()?.trim_start_matches('v');
    if tag.is_empty() || !tag.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let asset = release["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(|n| n.ends_with(zip)))?;
    let sha = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    Some((tag.into(), asset["browser_download_url"].as_str()?.into(), sha.into()))
}

/// Get the newest versions, looking for them once a day. The kiosk browsers use them from their next start on.
pub fn update() -> Result<(), String> {
    let failed: Vec<String> = ADDONS.iter().filter_map(|a| update_one(a).err().map(|e| format!("{}: {}", a.name, e))).collect();
    if failed.is_empty() { Ok(()) } else { Err(failed.join(", ")) }
}

fn update_one(addon: &Addon) -> Result<(), String> {
    let root = addon.root();
    let checked = root.join("checked");
    let recent = std::fs::metadata(&checked).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age < CHECK_EVERY);
    if recent && !versions(&root).is_empty() {
        return Ok(());
    }
    let release = http::get_json(&format!("https://api.github.com/repos/{}/releases/latest", addon.repo), 15.0).ok_or("GitHub did not answer")?;
    let (version, url, sha) = chromium_build(&release, addon.zip).ok_or("no Chromium build in the latest release")?;
    let dir = root.join(&version);
    if !dir.join("manifest.json").is_file() {
        // unpacked next to its place and renamed, so a half-written version never loads
        let tmp = root.join(format!(".new-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let r = fetch(&url, &sha, &tmp).and_then(|unpacked| std::fs::rename(unpacked, &dir).map_err(|e| e.to_string()));
        let _ = std::fs::remove_dir_all(&tmp);
        // another SUIT process may have put it there meanwhile
        if !dir.join("manifest.json").is_file() {
            return Err(r.err().unwrap_or_else(|| "the download has no manifest.json".into()));
        }
        log::info!("Kiosk screens: {} {}", addon.name, version);
    }
    let _ = std::fs::write(&checked, "");
    // older versions go once no kiosk browser runs them
    let used: Vec<String> = kiosk_screens::running().values().map(|pid| kiosk_screens::cmdline(*pid)).collect();
    for old in versions(&root).into_iter().filter(|p| *p != dir) {
        if !used.iter().any(|c| c.contains(&*old.to_string_lossy())) {
            let _ = std::fs::remove_dir_all(old);
        }
    }
    Ok(())
}

fn fetch(url: &str, sha: &str, tmp: &Path) -> Result<PathBuf, String> {
    let (zip, out) = (tmp.join("addon.zip"), tmp.join("addon"));
    let (z, o) = (zip.to_string_lossy(), out.to_string_lossy());
    http::download(url, &zip, 120.0)?;
    if !run(&["sha256sum", &z], Some(20)).stdout.starts_with(sha) {
        return Err("the download is damaged".into());
    }
    let r = run(&["python3", "-I", "-m", "zipfile", "-e", &z, &o], Some(60));
    if r.code != 0 {
        return Err(format!("unpacking failed: {}", r.stderr.trim()));
    }
    Ok(out)
}
