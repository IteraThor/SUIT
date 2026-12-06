//! Fullscreen Chromium kiosk autostart and the SUIT In-Page Controls extension with its native messaging host.
use super::i18n::trf;
use super::util::{has_cmd, home, project_dir, run, run_with_input, self_exe, sudo_write, write_file};
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// SUIT Kiosk Controls (kiosk_extension/, fixed by its manifest key): in-page controls and kiosk screen page switches.
pub const EXTENSION_ID: &str = "ifmcoidaalmjijjhnpafmjngeceapboj";
/// The separate SUIT Kiosk Screen extension older SUIT versions loaded into kiosk screens, now part of Kiosk Controls.
/// A kiosk screen browser started before the update still runs it: its host stays allowed until it is removed.
pub const OLD_SCREEN_EXTENSION_ID: &str = "aiadbndoeobnghiobeebelcecnhghkko";
pub const NATIVE_HOST_NAME: &str = "com.suit.kiosk";
pub const CHROMIUM_CONF_PATH: &str = "/etc/chromium/chromium.conf";
pub const SYSTEM_NATIVE_MESSAGING_DIR: &str = "/etc/chromium/native-messaging-hosts";
pub const SUIT_MARKER_START: &str = "# >>> SUIT Autodarts In-Page Controls >>>";
pub const SUIT_MARKER_END: &str = "# <<< SUIT Autodarts In-Page Controls <<<";
pub const LOCK_MARKER_START: &str = "# >>> SUIT Chromium profile lock >>>";
pub const LOCK_MARKER_END: &str = "# <<< SUIT Chromium profile lock <<<";
/// Fedora's /usr/bin/chromium-browser sources chromium.conf at every start, before Chromium checks its profile lock.
pub const LOCK_BLOCK_BODY: &str = r#"# A crash or power cut leaves Chromium's profile lock behind, stamped with the PC's name at that time. The name
# follows the network (fedora at boot, fedora.fritz.box once the router answers), and under the other name Chromium
# takes the lock for another computer's and does not open. A lock whose browser is gone is stale: remove it.
_suit_dir="${XDG_CONFIG_HOME:-$HOME/.config}/chromium"
_suit_lock=$(readlink "$_suit_dir/SingletonLock" 2>/dev/null)
if [ -n "$_suit_lock" ]; then
    case $(readlink "/proc/${_suit_lock##*-}/exe" 2>/dev/null) in
        */chromium-browser/chromium-browser*) ;;
        *) rm -f "$_suit_dir"/Singleton* ;;
    esac
fi
unset _suit_dir _suit_lock
"#;
/// The native host launcher inside the extension folder (manifests need a plain executable, no arguments).
pub const HOST_LAUNCHER: &str = "suit_kiosk_host";

pub fn autostart_file() -> PathBuf {
    home().join(".config/autostart/suit-kiosk.desktop")
}
pub fn extension_dir() -> PathBuf {
    project_dir().join("kiosk_extension")
}
pub fn installed_extension_dir() -> PathBuf {
    home().join(".local/share/suit/kiosk_extension")
}
pub fn old_screen_extension_dir() -> PathBuf {
    home().join(".local/share/suit/kiosk_screen_extension")
}
pub fn user_desktop_path() -> PathBuf {
    home().join(".local/share/applications/chromium-browser.desktop")
}
fn native_messaging_dirs() -> [PathBuf; 3] {
    let h = home();
    [
        h.join(".config/chromium/NativeMessagingHosts"),
        h.join(".config/google-chrome/NativeMessagingHosts"),
        h.join(".config/BraveSoftware/Brave-Browser/NativeMessagingHosts"),
    ]
}

pub fn get_extension_path() -> PathBuf {
    if installed_extension_dir().exists() { installed_extension_dir() } else { extension_dir() }
}

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)?.flatten() {
        let p = e.path();
        let t = dst.join(e.file_name());
        if p.is_dir() {
            copy_tree(&p, &t)?;
        } else {
            std::fs::copy(&p, &t)?;
        }
    }
    Ok(())
}

/// Copy the extension to the user data folder, deleting files a newer version no longer has (`host/` stays).
/// A profile that had an older version keeps running its cached background script, even with the newer one on
/// disk (Chromium 158, --load-extension): the copy names it by version, so an update gets a new file name.
fn copy_extension() -> std::io::Result<()> {
    let (src, inst) = (extension_dir(), installed_extension_dir());
    copy_tree(&src, &inst)?;
    for e in std::fs::read_dir(&inst)?.flatten() {
        if e.path().is_file() && !src.join(e.file_name()).exists() {
            std::fs::remove_file(e.path())?;
        }
    }
    let manifest = std::fs::read_to_string(inst.join("manifest.json"))?;
    let version = serde_json::from_str::<serde_json::Value>(&manifest).ok().and_then(|v| v["version"].as_str().map(String::from)).unwrap_or_default();
    let worker = format!("background-{}.js", version);
    std::fs::rename(inst.join("background.js"), inst.join(&worker))?;
    std::fs::write(inst.join("manifest.json"), manifest.replace("\"background.js\"", &format!("\"{}\"", worker)))
}

/// Write the host launcher that runs `suit kiosk-host` (in `dir`/host/).
fn write_host_launcher(dir: &Path) -> PathBuf {
    let p = dir.join("host").join(HOST_LAUNCHER);
    let content = format!("#!/bin/sh\nexec \"{}\" kiosk-host \"$@\"\n", self_exe().display());
    if std::fs::read_to_string(&p).ok().as_deref() != Some(content.as_str()) {
        let _ = write_file(&p, &content);
    }
    let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755));
    p
}

/// Syncs the latest extension files to the user data directory if already installed.
pub fn sync_extension_files() {
    let profiles: Vec<PathBuf> = std::fs::read_dir(super::kiosk_screens::profiles_root()).into_iter().flatten().flatten().map(|e| e.path()).collect();
    if !profiles.is_empty() || old_screen_extension_dir().exists() {
        sync_kiosk_extension();
        for p in &profiles {
            write_profile_manifest(p);
        }
    }
    remove_old_screen_extension();
    if installed_extension_dir().exists() && extension_dir().exists() {
        let _ = copy_extension();
        let host = write_host_launcher(&installed_extension_dir());
        // Manifests of older installs point at another host (the Python SUIT's suit_kiosk_host.py): re-point them
        let m = manifest(&host);
        for d in native_messaging_dirs() {
            let p = d.join(format!("{}.json", NATIVE_HOST_NAME));
            if p.exists() && std::fs::read_to_string(&p).ok().as_deref() != Some(m.as_str()) {
                let _ = write_file(&p, &m);
            }
        }
        let sys = PathBuf::from(format!("{}/{}.json", SYSTEM_NATIVE_MESSAGING_DIR, NATIVE_HOST_NAME));
        if sys.exists() && std::fs::read_to_string(&sys).ok().as_deref() != Some(m.as_str()) {
            sudo_write(&sys.to_string_lossy(), &m);
        }
        // Without passwordless sudo the system manifest keeps naming the Python host: make that file start ours
        let legacy = installed_extension_dir().join("host").join("suit_kiosk_host.py");
        if legacy.exists() && std::fs::read(&legacy).ok() != std::fs::read(&host).ok() {
            let _ = std::fs::copy(&host, &legacy);
        }
    }
}

/// Is the In-Page Controls extension permanently configured in Chromium?
pub fn is_permanent_extension_installed() -> bool {
    std::fs::read_to_string(CHROMIUM_CONF_PATH).map(|c| c.contains(SUIT_MARKER_START)).unwrap_or(false)
        || std::fs::read_to_string(user_desktop_path()).map(|c| c.contains("--load-extension")).unwrap_or(false)
}

fn allowed_origins() -> Vec<String> {
    let mut ids = vec![EXTENSION_ID];
    if old_screen_extension_dir().exists() {
        ids.push(OLD_SCREEN_EXTENSION_ID);
    }
    ids.iter().map(|id| format!("chrome-extension://{}/", id)).collect()
}

fn manifest(host: &Path) -> String {
    let path = std::fs::canonicalize(host).unwrap_or_else(|_| host.to_path_buf());
    serde_json::to_string_pretty(&json!({
        "name": NATIVE_HOST_NAME,
        "description": "SUIT Kiosk System Control Bridge",
        "path": path.to_string_lossy(),
        "type": "stdio",
        "allowed_origins": allowed_origins(),
    }))
    .unwrap()
}

/// Permanently installs the extension: user data copy, native messaging hosts, chromium.conf flag and a
/// user desktop launcher override.
pub fn install_permanent_extension() -> (bool, String) {
    let r = (|| -> std::io::Result<()> {
        let inst = installed_extension_dir();
        std::fs::create_dir_all(&inst)?;
        if extension_dir().exists() {
            copy_extension()?;
        }
        let host = write_host_launcher(&inst);
        ensure_native_messaging_host(Some(&host));
        let sys_manifest = format!("{}/{}.json", SYSTEM_NATIVE_MESSAGING_DIR, NATIVE_HOST_NAME);
        run(&["sudo", "-n", "mkdir", "-p", SYSTEM_NATIVE_MESSAGING_DIR], Some(10));
        sudo_write(&sys_manifest, &manifest(&host));
        let ext = std::fs::canonicalize(&inst).unwrap_or(inst.clone()).display().to_string();
        if let Ok(content) = std::fs::read_to_string(CHROMIUM_CONF_PATH) {
            if !content.contains(SUIT_MARKER_START) {
                let snippet = format!("\n{}\nCHROMIUM_FLAGS+=\" --load-extension={}\"\n{}\n", SUIT_MARKER_START, ext, SUIT_MARKER_END);
                if !run_with_input(&["sudo", "-n", "tee", "-a", CHROMIUM_CONF_PATH], &snippet, Some(10)).ok() {
                    return Err(std::io::Error::other("could not write chromium.conf"));
                }
                log::info!("Configured {} with permanent extension", CHROMIUM_CONF_PATH);
            }
        }
        let desk = user_desktop_path();
        let src = std::fs::read_to_string("/usr/share/applications/chromium-browser.desktop")
            .or_else(|_| std::fs::read_to_string(&desk))
            .unwrap_or_default();
        if !src.is_empty() {
            let flag = format!("--load-extension={}", ext);
            let lines: Vec<String> = src
                .lines()
                .map(|l| {
                    if l.starts_with("Exec=") && !l.contains(&flag) {
                        if l.contains("%U") { l.replace("%U", &format!("{} %U", flag)) } else { format!("{} {}", l, flag) }
                    } else {
                        l.to_string()
                    }
                })
                .collect();
            write_file(&desk, &(lines.join("\n") + "\n"))?;
            log::info!("Created desktop launcher override at {}", desk.display());
        }
        Ok(())
    })();
    match r {
        Ok(_) => (true, "In-Page Controls extension installed into Chromium.".into()),
        Err(e) => {
            log::error!("Failed installing permanent extension into Chromium: {}", e);
            (false, trf("Installation failed: {error}", &[("error", &e)]))
        }
    }
}

pub fn uninstall_permanent_extension() -> (bool, String) {
    if let Ok(content) = std::fs::read_to_string(CHROMIUM_CONF_PATH) {
        if content.contains(SUIT_MARKER_START) {
            let mut out = Vec::new();
            let mut skip = false;
            for l in content.lines() {
                if l.contains(SUIT_MARKER_START) {
                    skip = true;
                    continue;
                }
                if l.contains(SUIT_MARKER_END) {
                    skip = false;
                    continue;
                }
                if !skip {
                    out.push(l);
                }
            }
            if !sudo_write(CHROMIUM_CONF_PATH, &(out.join("\n").trim().to_string() + "\n")) {
                return (false, trf("Removal failed: {error}", &[("error", &"could not write chromium.conf")]));
            }
            log::info!("Cleaned {}", CHROMIUM_CONF_PATH);
        }
    }
    let desk = user_desktop_path();
    if desk.exists() {
        let _ = std::fs::remove_file(&desk);
        log::info!("Removed {}", desk.display());
    }
    run(&["sudo", "-n", "rm", "-f", &format!("{}/{}.json", SYSTEM_NATIVE_MESSAGING_DIR, NATIVE_HOST_NAME)], Some(10));
    (true, "In-Page Controls extension removed from Chromium.".into())
}

/// Has Chromium drop a stale profile lock before it starts (the block in chromium.conf, kept up to date).
/// Nothing without the Chromium package: creating the file would hide the package's own defaults later.
pub fn ensure_lock_cleanup() {
    let Ok(content) = std::fs::read_to_string(CHROMIUM_CONF_PATH) else { return };
    let block = format!("{}\n{}{}\n", LOCK_MARKER_START, LOCK_BLOCK_BODY, LOCK_MARKER_END);
    if content.contains(&block) {
        return;
    }
    let rest = super::performance::strip_marked(&content, LOCK_MARKER_START, LOCK_MARKER_END);
    if sudo_write(CHROMIUM_CONF_PATH, &format!("{}\n{}", rest, block)) {
        log::info!("Chromium now drops a stale profile lock before it starts ({})", CHROMIUM_CONF_PATH);
    } else {
        log::warn!("Could not add the stale profile lock cleanup to {}", CHROMIUM_CONF_PATH);
    }
}

/// Install the native messaging host manifest for Chromium, Google Chrome, and Brave.
pub fn ensure_native_messaging_host(host: Option<&Path>) -> bool {
    let host = host.map(|h| h.to_path_buf()).unwrap_or_else(|| write_host_launcher(&get_extension_path()));
    let m = manifest(&host);
    for d in native_messaging_dirs() {
        if let Err(e) = write_file(d.join(format!("{}.json", NATIVE_HOST_NAME)), &m) {
            log::error!("Failed installing native messaging host manifest: {}", e);
            return false;
        }
    }
    log::info!("Ensured SUIT Kiosk native messaging host manifests across browsers");
    true
}

/// Copy the SUIT Kiosk Controls extension to the user data folder (with its host launcher); its path.
pub fn sync_kiosk_extension() -> PathBuf {
    let inst = installed_extension_dir();
    if extension_dir().exists() {
        if let Err(e) = copy_extension() {
            log::error!("Failed copying the kiosk extension: {}", e);
        }
    }
    write_host_launcher(&inst);
    std::fs::canonicalize(&inst).unwrap_or(inst)
}

/// The separate SUIT Kiosk Screen extension is part of Kiosk Controls now: delete its folder once no kiosk
/// screen browser runs it any more (one started before the update keeps it until it closes). A browser started
/// without it no longer lists it, so the profiles need nothing.
pub fn remove_old_screen_extension() {
    let old = old_screen_extension_dir();
    if !old.exists() {
        return;
    }
    let in_use = super::kiosk_screens::running().values().any(|pid| super::kiosk_screens::cmdline(*pid).contains("/kiosk_screen_extension"));
    if in_use {
        log::info!("Old SUIT Kiosk Screen extension still in use by a kiosk screen: removed once it closes");
        return;
    }
    match std::fs::remove_dir_all(&old) {
        Ok(()) => {
            log::info!("Removed the old SUIT Kiosk Screen extension ({})", old.display());
            // the host no longer allows it
            let m = manifest(&write_host_launcher(&installed_extension_dir()));
            let mut files: Vec<PathBuf> = native_messaging_dirs().iter().map(|d| d.join(format!("{}.json", NATIVE_HOST_NAME))).collect();
            for e in std::fs::read_dir(super::kiosk_screens::profiles_root()).into_iter().flatten().flatten() {
                files.push(e.path().join("NativeMessagingHosts").join(format!("{}.json", NATIVE_HOST_NAME)));
            }
            for p in files.iter().filter(|p| p.exists()) {
                if std::fs::read_to_string(p).ok().as_deref() != Some(m.as_str()) {
                    let _ = write_file(p, &m);
                }
            }
            let sys = PathBuf::from(format!("{}/{}.json", SYSTEM_NATIVE_MESSAGING_DIR, NATIVE_HOST_NAME));
            if sys.exists() && std::fs::read_to_string(&sys).ok().as_deref() != Some(m.as_str()) {
                sudo_write(&sys.to_string_lossy(), &m);
            }
        }
        Err(e) => log::warn!("Could not remove the old SUIT Kiosk Screen extension: {}", e),
    }
}

/// A Chromium profile of its own (`--user-data-dir`) looks for native hosts inside it.
pub fn write_profile_manifest(profile: &Path) {
    let host = installed_extension_dir().join("host").join(HOST_LAUNCHER);
    let p = profile.join("NativeMessagingHosts").join(format!("{}.json", NATIVE_HOST_NAME));
    let m = manifest(&host);
    if std::fs::read_to_string(&p).ok().as_deref() != Some(m.as_str()) {
        if let Err(e) = write_file(&p, &m) {
            log::error!("Failed writing {}: {}", p.display(), e);
        }
    }
}

/// Fullscreen without browser chrome, error dialogs or update checks.
pub fn base_kiosk_flags() -> Vec<String> {
    [
        "--ozone-platform=wayland",
        "--kiosk",
        "--noerrdialogs",
        "--disable-session-crashed-bubble",
        "--disable-infobars",
        "--check-for-update-interval=31536000",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

pub fn get_kiosk_flags(enable_controls: bool) -> Vec<String> {
    let mut f = base_kiosk_flags();
    if enable_controls {
        let d = get_extension_path();
        if d.exists() {
            f.push(format!("--load-extension={}", std::fs::canonicalize(&d).unwrap_or(d).display()));
        }
    }
    f
}

pub fn ensure_launcher_script() -> PathBuf {
    let p = home().join(".local/share/suit/bin/launch-kiosk.sh");
    let content = r#"#!/usr/bin/env bash
# SUIT Autodarts Kiosk Launcher
# Remove stale lock files to ensure unattended boot never hangs after crash or hostname change
rm -f "$HOME/.config/chromium/Singleton"* "$HOME/.config/google-chrome/Singleton"* 2>/dev/null

# Automatically dismiss GNOME Shell Overview on startup so kiosk displays fullscreen seamlessly
(
    for i in $(seq 1 40); do
        if [ "$(busctl --user get-property org.gnome.Shell /org/gnome/Shell org.gnome.Shell OverviewActive 2>/dev/null)" = "b true" ]; then
            gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell --method org.freedesktop.DBus.Properties.Set org.gnome.Shell OverviewActive "<false>" >/dev/null 2>&1
        fi
        sleep 0.25
    done
) &

exec "$@"
"#;
    let _ = write_file(&p, content);
    let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755));
    p
}

pub fn find_browser_binary() -> String {
    ["chromium-browser", "chromium", "google-chrome", "brave-browser"]
        .iter()
        .find(|c| has_cmd(c))
        .map(|s| s.to_string())
        .unwrap_or_else(|| "chromium".into())
}

pub fn resolve_browser(browser: Option<&str>) -> String {
    match browser {
        Some(b) if !b.is_empty() && has_cmd(b) => b.into(),
        Some(b) if !b.is_empty() => {
            let d = find_browser_binary();
            if has_cmd(&d) { d } else { b.into() }
        }
        _ => find_browser_binary(),
    }
}

pub fn generate_desktop_entry(url: &str, browser: &str, enable_controls: bool) -> String {
    let l = ensure_launcher_script();
    let cmd = format!("{} {} {} \"{}\"", l.display(), resolve_browser(Some(browser)), get_kiosk_flags(enable_controls).join(" "), url);
    format!("[Desktop Entry]\nType=Application\nName=Autodarts Kiosk\nExec={}\nHidden=false\nNoDisplay=false\nX-GNOME-Autostart-enabled=true\n", cmd)
}

pub fn set_autostart(enabled: bool, url: &str, browser: &str, enable_controls: bool) -> bool {
    let t = autostart_file();
    if !enabled {
        let _ = std::fs::remove_file(&t);
        log::info!("Removed kiosk autostart file: {}", t.display());
        return true;
    }
    if enable_controls {
        ensure_native_messaging_host(None);
    }
    match write_file(&t, &generate_desktop_entry(url, browser, enable_controls)) {
        Ok(_) => {
            let _ = std::fs::set_permissions(&t, std::fs::Permissions::from_mode(0o644));
            log::info!("Created kiosk autostart file: {}", t.display());
            true
        }
        Err(e) => {
            log::error!("Failed configuring kiosk autostart: {}", e);
            false
        }
    }
}

