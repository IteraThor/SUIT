//! Desktop tweaks: touch scaling, SUIT GNOME Shell extensions (touch scaling, hardware overlay, minimal
//! desktop, on-screen keyboard), wallpaper, dark mode and the app grid.
use super::i18n::trf;
use super::util::{fmt_strv, gsettings_get, gsettings_set, home, parse_strv, project_dir, run};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub const EXTENSION_UUID: &str = "touch-scaling@suit";
pub const HW_OVERLAY_UUID: &str = "hw-overlay@suit";
pub const MINIMAL_DESKTOP_UUID: &str = "minimal-desktop@suit";
pub const KIOSK_SCREENS_UUID: &str = "kiosk-screens@suit";
pub const OSK_UUID: &str = "osk@suit";
pub const NO_OVERVIEW_UUID: &str = "no-overview@suit";

pub const HW_OVERLAY_METRICS: [&str; 14] = [
    "cpu", "temp", "ram", "gpu", "disk", "net", "ip_local", "ip_tailscale", "load", "uptime", "ad_state", "ad_fps", "ad_cams", "ad_proc",
];
/// Clickable Autodarts controls: start/stop, reset, debug snapshot (opt-in) and the update button (on by default)
pub const HW_OVERLAY_BUTTONS: [&str; 4] = ["ad_toggle", "ad_reset", "ad_dump", "ad_update"];

pub fn hw_overlay_choices(key: &str) -> &'static [&'static str] {
    match key {
        "style" => &["card", "minimal"],
        "position" => &["top-right", "top-left", "bottom-right", "bottom-left"],
        "size" => &["small", "medium", "large"],
        "accent" => &["blue", "teal", "green", "purple", "white"],
        _ => &[],
    }
}
pub const HW_OVERLAY_INTERVALS: [i64; 3] = [1, 2, 5];

fn ext_dir(uuid: &str) -> PathBuf {
    home().join(".local/share/gnome-shell/extensions").join(uuid)
}
fn asset(name: &str) -> PathBuf {
    project_dir().join("assets").join(name)
}
pub fn extension_source_dir() -> PathBuf {
    asset("touch_scaling_extension")
}
pub fn user_extension_dir() -> PathBuf {
    ext_dir(EXTENSION_UUID)
}
pub fn hw_overlay_source_dir() -> PathBuf {
    asset("hw_overlay_extension")
}
pub fn hw_overlay_user_dir() -> PathBuf {
    ext_dir(HW_OVERLAY_UUID)
}
/// Watched by the extension, which redraws live on every save
pub fn hw_overlay_config_path() -> PathBuf {
    home().join(".config/suit/hw_overlay.json")
}
pub fn minimal_desktop_source_dir() -> PathBuf {
    asset("minimal_desktop_extension")
}
pub fn minimal_desktop_user_dir() -> PathBuf {
    ext_dir(MINIMAL_DESKTOP_UUID)
}
pub fn kiosk_screens_source_dir() -> PathBuf {
    asset("kiosk_screens_extension")
}
pub fn kiosk_screens_user_dir() -> PathBuf {
    ext_dir(KIOSK_SCREENS_UUID)
}
pub fn no_overview_source_dir() -> PathBuf {
    asset("no_overview_extension")
}
pub fn no_overview_user_dir() -> PathBuf {
    ext_dir(NO_OVERVIEW_UUID)
}
pub fn osk_source_dir() -> PathBuf {
    asset("osk_extension")
}
pub fn osk_user_dir() -> PathBuf {
    ext_dir(OSK_UUID)
}
/// Watched by the keyboard extension, which resizes live on every save
pub fn osk_config_path() -> PathBuf {
    home().join(".config/suit/osk.json")
}
pub fn gtk4_css_path() -> PathBuf {
    home().join(".config/gtk-4.0/gtk.css")
}
pub fn gtk3_css_path() -> PathBuf {
    home().join(".config/gtk-3.0/gtk.css")
}
const WALLPAPER: &str = "wallpaper_stealth_grey_pattern_ultrasubtle.png";
fn wallpaper_installed() -> PathBuf {
    home().join(".local/share/suit").join(WALLPAPER)
}

pub const SUIT_TOUCH_MARKER_START: &str = "/* --- SUIT TOUCH SCALING START --- */";
pub const SUIT_TOUCH_MARKER_END: &str = "/* --- SUIT TOUCH SCALING END --- */";

/// Title-bar button CSS for a window button size; None for the theme's own size.
fn window_button_css(size: &str) -> Option<String> {
    let (px, icon) = match size {
        "medium" => (26, 14),
        "large" => (34, 18),
        "xlarge" => (42, 22),
        _ => return None,
    };
    Some(format!(
        "{}\nwindowcontrols button,\nheaderbar button.titlebutton,\n.titlebutton {{\n  min-width: {px}px;\n  min-height: {px}px;\n  padding: 2px;\n}}\n\nwindowcontrols button image,\nheaderbar button.titlebutton image,\n.titlebutton image {{\n  -gtk-icon-size: {icon}px;\n}}\n{}\n",
        SUIT_TOUCH_MARKER_START, SUIT_TOUCH_MARKER_END
    ))
}

pub fn hw_overlay_defaults() -> Value {
    let metrics: Map<String, Value> = HW_OVERLAY_METRICS
        .iter()
        .map(|m| (m.to_string(), json!(!["net", "ip_local", "ip_tailscale", "load", "ad_proc"].contains(m))))
        .collect();
    let buttons: Map<String, Value> = HW_OVERLAY_BUTTONS.iter().map(|b| (b.to_string(), json!(*b == "ad_update"))).collect();
    json!({
        "style": "card", "position": "top-right", "size": "medium", "accent": "blue", "opacity": 70,
        "meters": true, "headings": true, "button_colors": false, "interval": 2,
        "metrics": metrics, "buttons": buttons,
    })
}

pub fn is_dark_mode_enabled() -> bool {
    gsettings_get("org.gnome.desktop.interface", "color-scheme").contains("prefer-dark")
}

pub fn is_suit_wallpaper_set() -> bool {
    gsettings_get("org.gnome.desktop.background", "picture-uri-dark").contains("wallpaper_stealth_grey_pattern_ultrasubtle")
}

/// Legacy check kept for backwards compatibility.
pub fn is_map_wallpaper_set() -> bool {
    gsettings_get("org.gnome.desktop.background", "picture-uri-dark").contains("map-d.svg")
}

pub fn is_system_app_folder_configured() -> bool {
    gsettings_get("org.gnome.desktop.app-folders", "folder-children").contains("System")
}

// ---- Touchscreen settings, each on its own ----

/// Text sizes offered (GNOME's text scaling factor).
pub const TEXT_SCALES: [f64; 5] = [1.0, 1.1, 1.2, 1.3, 1.5];
/// Top bar sizes the touch-scaling extension knows; "off" turns the extension off.
pub const TOP_BAR_SIZES: [&str; 4] = ["off", "medium", "large", "xlarge"];
/// Title-bar button sizes; "standard" is the theme's own.
pub const WINDOW_BUTTON_SIZES: [&str; 4] = ["standard", "medium", "large", "xlarge"];

#[derive(Clone, Debug, PartialEq)]
pub struct TouchSettings {
    pub text_scale: f64,
    pub top_bar: String,
    pub window_buttons: String,
    /// Minimize and maximize next to close
    pub extra_buttons: bool,
    /// GNOME's own on-screen keyboard
    pub gnome_osk: bool,
}

/// ~/.config/suit/touch.json: the top bar and window button sizes (the extension reads `top_bar`).
fn touch_config_path() -> PathBuf {
    home().join(".config/suit/touch.json")
}

fn touch_config_get(key: &str, choices: &[&str], default: &str) -> String {
    let v = super::util::read_json(touch_config_path()).unwrap_or(Value::Null);
    v[key].as_str().filter(|s| choices.contains(s)).unwrap_or(default).to_string()
}

fn touch_config_set(key: &str, value: &str) {
    let mut v = super::util::read_json(touch_config_path()).filter(|v| v.is_object()).unwrap_or_else(|| json!({}));
    v[key] = json!(value);
    if let Err(e) = super::util::write_atomic(touch_config_path(), (serde_json::to_string_pretty(&v).unwrap() + "\n").as_bytes()) {
        log::error!("Failed saving touch settings: {}", e);
    }
}

pub fn get_touch_settings() -> TouchSettings {
    let text_scale = gsettings_get("org.gnome.desktop.interface", "text-scaling-factor").trim().parse().unwrap_or(1.0);
    let top_bar = if is_extension_enabled(EXTENSION_UUID, &user_extension_dir()) {
        touch_config_get("top_bar", &TOP_BAR_SIZES[1..], "large")
    } else {
        "off".into()
    };
    let css = std::fs::read_to_string(gtk4_css_path()).unwrap_or_default();
    // A block without a saved size is the old fixed 26 px one
    let window_buttons = if css.contains(SUIT_TOUCH_MARKER_START) {
        touch_config_get("window_buttons", &WINDOW_BUTTON_SIZES[1..], "medium")
    } else {
        "standard".into()
    };
    TouchSettings {
        text_scale,
        top_bar,
        window_buttons,
        extra_buttons: gsettings_get("org.gnome.desktop.wm.preferences", "button-layout").contains("minimize"),
        gnome_osk: gsettings_get("org.gnome.desktop.a11y.applications", "screen-keyboard-enabled").trim() == "true",
    }
}

pub fn set_text_scale(factor: f64) {
    gsettings_set("org.gnome.desktop.interface", "text-scaling-factor", &factor.clamp(0.5, 3.0).to_string());
}

/// Top bar size, or "off" for GNOME's own.
pub fn set_top_bar(size: &str) -> (bool, String) {
    if size == "off" || !TOP_BAR_SIZES.contains(&size) {
        disable_extension(EXTENSION_UUID);
        return (true, "Top bar back to its normal size.".into());
    }
    touch_config_set("top_bar", size);
    match enable_extension(EXTENSION_UUID, &extension_source_dir(), &user_extension_dir()) {
        "failed" => (false, "Top bar scaling failed to start. Check the GNOME Shell log.".into()),
        "relogin" => (true, "Top bar scaling installed. Log out and back in once to see it.".into()),
        _ => (true, "Top bar size changed.".into()),
    }
}

/// Title-bar button size in every GTK app (picked up when an app starts).
pub fn set_window_button_size(size: &str) -> (bool, String) {
    let block = window_button_css(size);
    if block.is_some() {
        touch_config_set("window_buttons", size);
    }
    for p in [gtk4_css_path(), gtk3_css_path()] {
        let existing = std::fs::read_to_string(&p).unwrap_or_default();
        let rest = strip_block(&existing).trim().to_string();
        let r = match &block {
            Some(b) => super::util::write_file(&p, &format!("{}\n", format!("{}\n\n{}", rest, b).trim())),
            None if !existing.contains(SUIT_TOUCH_MARKER_START) => Ok(()),
            None if rest.is_empty() => std::fs::remove_file(&p),
            None => std::fs::write(&p, rest + "\n"),
        };
        if let Err(e) = r {
            log::error!("Failed updating {}: {}", p.display(), e);
            return (false, trf("Failed updating window buttons: {error}", &[("error", &e)]));
        }
    }
    (true, "Window button size changed. Apps pick it up when they start.".into())
}

pub fn set_extra_window_buttons(enabled: bool) {
    set_button_layout(if enabled { "appmenu:minimize,maximize,close" } else { "appmenu:close" });
}

/// Every touchscreen setting at its touch default (Apply All with a touchscreen).
pub fn apply_touch_defaults() -> (bool, String) {
    // SUIT's own keyboard replaces GNOME's
    set_osk(false);
    let (ok_kb, kb_msg) = set_suit_keyboard(true);
    set_extra_window_buttons(true);
    set_text_scale(1.2);
    let (ok_bar, _) = set_top_bar("large");
    let (ok_btn, msg) = set_window_button_size("medium");
    if !ok_btn {
        return (false, msg);
    }
    log::info!("Touchscreen settings applied");
    (ok_bar && ok_kb, format!("Touchscreen tweaks and window controls applied. {}", kb_msg))
}

pub fn set_osk(enabled: bool) {
    gsettings_set("org.gnome.desktop.a11y.applications", "screen-keyboard-enabled", if enabled { "true" } else { "false" });
}

pub fn set_button_layout(layout: &str) {
    gsettings_set("org.gnome.desktop.wm.preferences", "button-layout", &format!("'{}'", layout));
}

/// Remove the SUIT block between the markers (keeping the rest of the file).
fn strip_block(content: &str) -> String {
    match content.find(SUIT_TOUCH_MARKER_START) {
        None => content.to_string(),
        Some(s) => match content.find(SUIT_TOUCH_MARKER_END) {
            Some(e) => format!("{}{}", &content[..s], &content[e + SUIT_TOUCH_MARKER_END.len()..]),
            None => content[..s].to_string(),
        },
    }
}

fn enabled_extensions() -> Vec<String> {
    parse_strv(&gsettings_get("org.gnome.shell", "enabled-extensions")).unwrap_or_default()
}

fn set_enabled_extensions(v: &[String]) {
    gsettings_set("org.gnome.shell", "enabled-extensions", &fmt_strv(v));
}

/// Copy a bundled shell extension into the user extension folder without enabling it. GNOME Shell on Wayland
/// only discovers extension folders at login, so SUIT installs the files ahead of time. True when files changed.
pub fn install_extension_files(src: &Path, dest: &Path) -> bool {
    let changed = copy_tree(src, dest);
    if changed {
        log::info!("Shell extension files installed to {}", dest.display());
    }
    changed
}

/// Copies changed files from `src` into `dest`, subfolders too. True when anything changed.
fn copy_tree(src: &Path, dest: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(src) else { return false };
    let _ = std::fs::create_dir_all(dest);
    let mut changed = false;
    for f in rd.flatten().map(|e| e.path()) {
        let name = f.file_name().unwrap();
        let target = dest.join(name);
        if f.is_dir() {
            changed |= copy_tree(&f, &target);
            continue;
        }
        if !f.is_file() {
            continue;
        }
        if name == "metadata.json" && target.exists() {
            if let Some(data) = merged_metadata(&f, &target) {
                if std::fs::read(&target).ok().as_deref() != Some(&data[..]) {
                    let _ = std::fs::write(&target, &data);
                    changed = true;
                }
                continue;
            }
        }
        if std::fs::read(&target).ok() != std::fs::read(&f).ok() {
            let _ = std::fs::copy(&f, &target);
            changed = true;
        }
    }
    changed
}

/// The bundled metadata.json plus shell versions only the installed copy lists (kept after an OS upgrade
/// repair). None when the installed copy adds nothing.
fn merged_metadata(src: &Path, target: &Path) -> Option<Vec<u8>> {
    let mut new = super::util::read_json(src)?;
    let old = super::util::read_json(target)?;
    let s = |v: &Value| v.as_str().map(String::from).unwrap_or_else(|| v.to_string());
    let bundled: Vec<String> = new["shell-version"].as_array().map(|a| a.iter().map(s).collect()).unwrap_or_default();
    let extra: Vec<String> = old["shell-version"]
        .as_array()
        .map(|a| a.iter().map(s).filter(|v| !bundled.contains(v)).collect())
        .unwrap_or_default();
    if extra.is_empty() {
        return None;
    }
    new["shell-version"] = json!(bundled.into_iter().chain(extra).collect::<Vec<_>>());
    Some((serde_json::to_string_pretty(&new).ok()? + "\n").into_bytes())
}

/// Pre-install every switchable SUIT shell extension (disabled) for discovery at next login.
pub fn install_suit_extensions() -> anyhow::Result<()> {
    install_hw_overlay_files();
    install_minimal_desktop_files();
    install_extension_files(&kiosk_screens_source_dir(), &kiosk_screens_user_dir());
    install_extension_files(&osk_source_dir(), &osk_user_dir());
    install_extension_files(&no_overview_source_dir(), &no_overview_user_dir());
    Ok(())
}

/// The running GNOME Shell's (state, version) of an extension, None when it does not know it. Asked of the
/// shell itself: `gnome-extensions info` asks through a service of its own that starts on demand
/// (0.4 s of CPU on a slow PC).
fn shell_extension_info(uuid: &str) -> Option<(u32, Option<i64>)> {
    use gtk::glib::{prelude::ToVariant, Variant, VariantTy};
    let bus = gtk::gio::bus_get_sync(gtk::gio::BusType::Session, gtk::gio::Cancellable::NONE).ok()?;
    let reply = bus
        .call_sync(
            Some("org.gnome.Shell"),
            "/org/gnome/Shell",
            "org.gnome.Shell.Extensions",
            "GetExtensionInfo",
            Some(&(uuid,).to_variant()),
            Some(VariantTy::new("(a{sv})").unwrap()),
            gtk::gio::DBusCallFlags::NONE,
            10000,
            gtk::gio::Cancellable::NONE,
        )
        .ok()?;
    let info: std::collections::HashMap<String, Variant> = reply.child_value(0).get()?;
    let state = info.get("state")?.get::<f64>()? as u32;
    Some((state, info.get("version").and_then(|v| v.get::<f64>()).map(|v| v as i64)))
}

/// GNOME Shell's state for an extension ('ACTIVE', 'OUT OF DATE', 'ERROR', ..., as `gnome-extensions info`
/// says it), None if it does not know it.
pub fn extension_state(uuid: &str) -> Option<&'static str> {
    Some(match shell_extension_info(uuid)?.0 {
        1 => "ACTIVE",
        2 => "INACTIVE",
        3 => "ERROR",
        4 => "OUT OF DATE",
        5 => "DOWNLOADING",
        6 => "INITIALIZED",
        7 => "DEACTIVATING",
        8 => "ACTIVATING",
        99 => "UNINSTALLED",
        _ => "UNKNOWN",
    })
}

/// True when the running GNOME Shell knows the extension (discovered at login).
pub fn is_extension_loaded(uuid: &str) -> bool {
    shell_extension_info(uuid).is_some()
}

/// True when newer extension files are installed than the running GNOME Shell has loaded.
pub fn extension_needs_relogin(uuid: &str, dest: &Path) -> bool {
    let Some(on_disk) = super::util::read_json(dest.join("metadata.json")).and_then(|m| m["version"].as_i64()) else { return false };
    shell_extension_info(uuid).and_then(|i| i.1).is_some_and(|loaded| loaded < on_disk)
}

pub fn is_extension_enabled(uuid: &str, dest: &Path) -> bool {
    dest.join("extension.js").exists() && enabled_extensions().iter().any(|e| e == uuid)
}

/// Install and enable a bundled extension: "active", "relogin" (picked up at next login) or "failed".
pub fn enable_extension(uuid: &str, src: &Path, dest: &Path) -> &'static str {
    let loaded = is_extension_loaded(uuid);
    install_extension_files(src, dest);
    gsettings_set("org.gnome.shell", "disable-user-extensions", "false");
    if loaded {
        // The shell updates enabled-extensions itself; writing the list here too could race with it.
        run(&["gnome-extensions", "enable", uuid], Some(10));
    } else {
        let mut l = enabled_extensions();
        if !l.iter().any(|e| e == uuid) {
            l.push(uuid.into());
            set_enabled_extensions(&l);
        }
    }
    log::info!("Extension {} enabled (loaded={})", uuid, loaded);
    if extension_state(uuid) == Some("ACTIVE") {
        "active"
    } else if loaded {
        "failed"
    } else {
        // GNOME Shell on Wayland only discovers new extension folders at login
        "relogin"
    }
}

pub fn disable_extension(uuid: &str) {
    if is_extension_loaded(uuid) {
        run(&["gnome-extensions", "disable", uuid], Some(10));
    } else {
        let mut l = enabled_extensions();
        let n = l.len();
        l.retain(|e| e != uuid);
        if l.len() != n {
            set_enabled_extensions(&l);
        }
    }
    log::info!("Extension {} disabled", uuid);
}

pub fn install_hw_overlay_files() -> bool {
    install_extension_files(&hw_overlay_source_dir(), &hw_overlay_user_dir())
}
pub fn hw_overlay_needs_relogin() -> bool {
    extension_needs_relogin(HW_OVERLAY_UUID, &hw_overlay_user_dir())
}
pub fn is_hw_overlay_enabled() -> bool {
    is_extension_enabled(HW_OVERLAY_UUID, &hw_overlay_user_dir())
}

/// Install and enable (or disable) the extension that draws live hardware and Autodarts stats on the desktop.
pub fn set_hw_overlay(enabled: bool) -> (bool, String) {
    if !enabled {
        disable_extension(HW_OVERLAY_UUID);
        return (true, "Hardware overlay hidden.".into());
    }
    match enable_extension(HW_OVERLAY_UUID, &hw_overlay_source_dir(), &hw_overlay_user_dir()) {
        "active" => (true, "Hardware overlay shown on the desktop.".into()),
        "failed" => (false, "Hardware overlay failed to start. Check the GNOME Shell log.".into()),
        _ => (true, "Hardware overlay installed. Log out and back in once to show it.".into()),
    }
}

pub fn install_minimal_desktop_files() -> bool {
    install_extension_files(&minimal_desktop_source_dir(), &minimal_desktop_user_dir())
}

/// True when the switch is on but the running shell has not loaded the extension yet, or runs older files.
pub fn minimal_desktop_needs_relogin() -> bool {
    let d = minimal_desktop_user_dir();
    if is_extension_enabled(MINIMAL_DESKTOP_UUID, &d) && !is_extension_loaded(MINIMAL_DESKTOP_UUID) {
        return true;
    }
    extension_needs_relogin(MINIMAL_DESKTOP_UUID, &d)
}

pub fn is_minimal_desktop_enabled() -> bool {
    is_extension_enabled(MINIMAL_DESKTOP_UUID, &minimal_desktop_user_dir())
}

pub fn set_minimal_desktop(enabled: bool) -> (bool, String) {
    if !enabled {
        disable_extension(MINIMAL_DESKTOP_UUID);
        return (true, "Minimal desktop turned off.".into());
    }
    match enable_extension(MINIMAL_DESKTOP_UUID, &minimal_desktop_source_dir(), &minimal_desktop_user_dir()) {
        "active" => (true, "Minimal desktop turned on.".into()),
        "failed" => (false, "Minimal desktop failed to start. Check the GNOME Shell log.".into()),
        _ => (true, "Minimal desktop installed. Log out and back in once to apply it.".into()),
    }
}

pub fn is_no_overview_enabled() -> bool {
    is_extension_enabled(NO_OVERVIEW_UUID, &no_overview_user_dir())
}

/// Start on the desktop after login instead of GNOME's Activities overview. Only login is affected, so a
/// newly installed extension needs no relogin to count as done: the next login uses it.
pub fn set_no_overview(enabled: bool) -> (bool, String) {
    if !enabled {
        disable_extension(NO_OVERVIEW_UUID);
        return (true, "GNOME will open the Activities overview after login again.".into());
    }
    match enable_extension(NO_OVERVIEW_UUID, &no_overview_source_dir(), &no_overview_user_dir()) {
        "failed" => (false, "Desktop at login failed to start. Check the GNOME Shell log.".into()),
        _ => (true, "The desktop shows after the next login, without the Activities overview.".into()),
    }
}

/// True when the switch is on but the running shell has not loaded the keyboard yet, or runs older files.
pub fn suit_keyboard_needs_relogin() -> bool {
    let d = osk_user_dir();
    if is_extension_enabled(OSK_UUID, &d) && !is_extension_loaded(OSK_UUID) {
        return true;
    }
    extension_needs_relogin(OSK_UUID, &d)
}

pub fn is_suit_keyboard_enabled() -> bool {
    is_extension_enabled(OSK_UUID, &osk_user_dir())
}

/// GNOME's keyboard takes its word suggestions from this IBus engine, and its keys jump each time it
/// refills them. The SUIT Keyboard has suggestions of its own.
pub const TYPING_BOOSTER_PKG: &str = "ibus-typing-booster";

/// True when the user picked Typing Booster as an input source of their own (`gsettings get
/// org.gnome.desktop.input-sources sources`): then it stays.
pub fn typing_booster_is_input_source(sources: &str) -> bool {
    sources.contains("'typing-booster'")
}

/// With the SUIT Keyboard switched on, GNOME's keyboard must not come back (SUIT start, after an update,
/// switching it on): a keyboard GNOME stopped (error, a disabled state) is switched on again, and Typing
/// Booster goes, unless it is an input source of its own. True when nothing is left to do.
pub fn ensure_suit_keyboard_alone() -> bool {
    if !is_suit_keyboard_enabled() {
        return true;
    }
    let mut ok = true;
    if gsettings_get("org.gnome.shell", "disable-user-extensions") == "true" {
        gsettings_set("org.gnome.shell", "disable-user-extensions", "false");
        log::info!("SUIT Keyboard: user extensions were switched off, on again");
    }
    if let Some(state @ ("INACTIVE" | "ERROR")) = extension_state(OSK_UUID) {
        let r = enable_extension(OSK_UUID, &osk_source_dir(), &osk_user_dir());
        log::warn!("SUIT Keyboard was {} in GNOME Shell (GNOME's keyboard showed), enabled again: {}", state, r);
        ok &= r != "failed";
    }
    if run(&["rpm", "-q", TYPING_BOOSTER_PKG], Some(10)).code == 0
        && !typing_booster_is_input_source(&gsettings_get("org.gnome.desktop.input-sources", "sources"))
    {
        let r = run(&["sudo", "-n", "dnf", "remove", "-y", TYPING_BOOSTER_PKG], Some(300));
        if r.code == 0 {
            log::info!("Removed {}: GNOME's keyboard no longer switches IBus to it", TYPING_BOOSTER_PKG);
        } else {
            log::warn!("Could not remove {}: {}", TYPING_BOOSTER_PKG, r.stderr.trim().lines().last().unwrap_or("failed"));
            ok = false;
        }
    }
    ok
}

/// Switch SUIT's own on-screen keyboard on or off. Off, GNOME's keyboard is back.
pub fn set_suit_keyboard(enabled: bool) -> (bool, String) {
    if !enabled {
        disable_extension(OSK_UUID);
        return (true, "SUIT keyboard turned off.".into());
    }
    let r = enable_extension(OSK_UUID, &osk_source_dir(), &osk_user_dir());
    ensure_suit_keyboard_alone();
    match r {
        "active" => (true, "SUIT keyboard turned on. Tap a text field to try it.".into()),
        "failed" => (false, "SUIT keyboard failed to start. Check the GNOME Shell log.".into()),
        _ => (true, "SUIT keyboard installed. Log out and back in once to use it.".into()),
    }
}

// Keyboard settings in osk.json: names, ranges and defaults match the extension's settings.js,
// which reads the file again on every save, so each change shows on the keyboard at once.

/// Height and floating width, in percent of the standard size
pub const OSK_PERCENT_MIN: i64 = 60;
pub const OSK_PERCENT_MAX: i64 = 150;
/// Languages the keyboard has (id, name in its own language)
pub const OSK_LAYOUTS: [(&str, &str); 2] = [("en", "English"), ("de", "Deutsch")];
pub const OSK_LONG_PRESS: [&str; 3] = ["short", "medium", "long"];
pub const OSK_KEY_STYLES: [&str; 2] = ["tiles", "flat"];
/// Snippets (saved texts the keyboard types with one tap): at most this many, names and texts cut to
/// these lengths in characters (as in the extension's snippets.js)
pub const OSK_SNIPPETS_MAX: usize = 50;
pub const OSK_SNIPPET_NAME_MAX: usize = 40;
pub const OSK_SNIPPET_TEXT_MAX: usize = 1000;

/// A size setting's range in percent (the docked width only shrinks: the keys are centered)
pub fn osk_percent_range(key: &str) -> (i64, i64) {
    match key {
        "dock_width" => (OSK_PERCENT_MIN, 100),
        _ => (OSK_PERCENT_MIN, OSK_PERCENT_MAX),
    }
}

pub fn osk_defaults() -> Value {
    json!({
        "number_row": false,
        "symbol_hints": false,
        "key_style": "tiles",
        "technician": true,
        "layouts": ["en", "de"],
        "height": 100,
        "dock_width": 100,
        "float_height": 100,
        "float_width": 100,
        "minimal": false,
        "lift_window": true,
        "monitor": "",
        "edge_swipe": true,
        "lock_screen": true,
        "glide": true,
        "suggestions": true,
        "autocorrect": true,
        "auto_caps": true,
        "preview": true,
        "long_press": "medium",
        "space_cursor": true,
        "backspace_words": true,
        "snippets": [],
    })
}

/// The snippets from whatever the file held: `{name, text, enter}` each, one line (control characters
/// dropped), text not blank, lengths and count capped. Anything else is left out.
pub fn normalize_osk_snippets(v: &Value) -> Value {
    let clean = |s: &str| s.chars().filter(|c| !c.is_control()).collect::<String>();
    let mut out = vec![];
    for item in v.as_array().into_iter().flatten() {
        if out.len() >= OSK_SNIPPETS_MAX {
            break;
        }
        let Some(text) = item.get("text").and_then(Value::as_str) else { continue };
        let text: String = clean(text).chars().take(OSK_SNIPPET_TEXT_MAX).collect();
        if text.trim().is_empty() {
            continue;
        }
        let name: String = item.get("name").and_then(Value::as_str).map(|n| clean(n).trim().chars().take(OSK_SNIPPET_NAME_MAX).collect()).unwrap_or_default();
        out.push(json!({"name": name, "text": text, "enter": item.get("enter").and_then(Value::as_bool) == Some(true)}));
    }
    json!(out)
}

/// Defaults with every valid value from `raw` laid over them; unknown or bad values are dropped.
pub fn normalize_osk_settings(raw: &Value) -> Value {
    let mut cfg = osk_defaults();
    let Some(r) = raw.as_object() else { return cfg };
    for (k, d) in cfg.as_object_mut().unwrap().iter_mut() {
        let Some(v) = r.get(k) else { continue };
        let ok = match k.as_str() {
            "height" | "dock_width" | "float_height" | "float_width" => {
                if let Some(n) = v.as_f64().filter(|n| n.is_finite()) {
                    let (lo, hi) = osk_percent_range(k);
                    *d = json!((n.round() as i64).clamp(lo, hi));
                }
                false
            }
            "layouts" => {
                let wanted = |id: &str| v.as_array().is_some_and(|a| a.iter().any(|x| x.as_str() == Some(id)));
                let l: Vec<&str> = OSK_LAYOUTS.iter().map(|(id, _)| *id).filter(|id| wanted(id)).collect();
                if !l.is_empty() {
                    *d = json!(l);
                }
                false
            }
            "key_style" => v.as_str().is_some_and(|s| OSK_KEY_STYLES.contains(&s)),
            "long_press" => v.as_str().is_some_and(|s| OSK_LONG_PRESS.contains(&s)),
            "monitor" => v.as_str().is_some_and(|s| s.len() < 64),
            "snippets" => {
                *d = normalize_osk_snippets(v);
                false
            }
            _ => v.is_boolean(),
        };
        if ok {
            *d = v.clone();
        }
    }
    cfg
}

pub fn get_osk_settings() -> Value {
    normalize_osk_settings(&super::util::read_json(osk_config_path()).unwrap_or(Value::Null))
}

/// Saves one keyboard setting (atomically, the others kept) and returns all of them as saved.
pub fn set_osk_setting(key: &str, value: Value) -> Value {
    let mut cfg = get_osk_settings();
    cfg[key] = value;
    save_osk_settings(&cfg)
}

/// Every keyboard setting back to its default.
pub fn reset_osk_settings() -> Value {
    save_osk_settings(&osk_defaults())
}

fn save_osk_settings(cfg: &Value) -> Value {
    let cfg = normalize_osk_settings(cfg);
    let s = serde_json::to_string_pretty(&cfg).unwrap() + "\n";
    if let Err(e) = super::util::write_atomic(osk_config_path(), s.as_bytes()) {
        log::error!("Failed saving keyboard settings: {}", e);
    }
    cfg
}

/// Screens the keyboard can be kept on: (connector, name), e.g. ("DP-3", "HKC 27\" (DP-3)").
pub fn osk_screens() -> Vec<(String, String)> {
    let Some(st) = super::display::get_current_mutter_state(1) else { return vec![] };
    st.monitors
        .iter()
        .map(|m| {
            let name = super::kiosk_screens::short_name(m);
            let label = if name.is_empty() { m.connector.clone() } else { format!("{} ({})", name, m.connector) };
            (m.connector.clone(), label)
        })
        .collect()
}

/// Defaults with every valid value from `raw` laid over them; unknown or bad values are dropped.
pub fn normalize_hw_overlay_config(raw: &Value) -> Value {
    let mut cfg = hw_overlay_defaults();
    let Some(r) = raw.as_object() else { return cfg };
    for key in ["style", "position", "size", "accent"] {
        if let Some(v) = r.get(key).and_then(|v| v.as_str()) {
            if hw_overlay_choices(key).contains(&v) {
                cfg[key] = json!(v);
            }
        }
    }
    if let Some(i) = r.get("interval").and_then(|v| if v.is_boolean() { None } else { v.as_i64() }) {
        if HW_OVERLAY_INTERVALS.contains(&i) {
            cfg["interval"] = json!(i);
        }
    }
    for key in ["meters", "headings", "button_colors"] {
        if let Some(b) = r.get(key).and_then(|v| v.as_bool()) {
            cfg[key] = json!(b);
        }
    }
    if let Some(o) = r.get("opacity").and_then(|v| if v.is_boolean() { None } else { v.as_f64() }) {
        cfg["opacity"] = json!(o.clamp(0.0, 100.0) as i64);
    }
    for (sec, names) in [("metrics", &HW_OVERLAY_METRICS[..]), ("buttons", &HW_OVERLAY_BUTTONS[..])] {
        if let Some(m) = r.get(sec).and_then(|v| v.as_object()) {
            for n in names {
                if let Some(b) = m.get(*n).and_then(|v| v.as_bool()) {
                    cfg[sec][*n] = json!(b);
                }
            }
        }
    }
    cfg
}

pub fn get_hw_overlay_config() -> Value {
    normalize_hw_overlay_config(&super::util::read_json(hw_overlay_config_path()).unwrap_or_else(|| json!({})))
}

/// Write the overlay look and metric choices (atomically); the running extension picks them up at once.
pub fn save_hw_overlay_config(cfg: &Value) -> Value {
    let clean = normalize_hw_overlay_config(cfg);
    let s = serde_json::to_string_pretty(&clean).unwrap() + "\n";
    if let Err(e) = super::util::write_atomic(hw_overlay_config_path(), s.as_bytes()) {
        log::error!("Failed saving hardware overlay config: {}", e);
    }
    clean
}

#[derive(Debug, Clone, Default)]
pub struct VisualsStatus {
    pub all_ok: bool,
}

pub fn get_visuals_status() -> VisualsStatus {
    let dm = is_dark_mode_enabled();
    let wp = is_suit_wallpaper_set() || is_map_wallpaper_set();
    let grid = is_system_app_folder_configured();
    VisualsStatus { all_ok: dm && wp && grid }
}

pub fn apply_desktop_visuals() -> (bool, String) {
    // 1. Wallpaper: install bundled asset to a stable user path, then apply
    let inst = wallpaper_installed();
    if let Some(p) = inst.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    if asset(WALLPAPER).exists() {
        if let Err(e) = std::fs::copy(asset(WALLPAPER), &inst) {
            return (false, trf("Failed applying visuals: {error}", &[("error", &e)]));
        }
    }
    let uri = format!("'file://{}'", inst.display());
    gsettings_set("org.gnome.desktop.background", "picture-uri", &uri);
    gsettings_set("org.gnome.desktop.background", "picture-uri-dark", &uri);
    gsettings_set("org.gnome.desktop.background", "picture-options", "'zoom'");
    // 2. Dark mode
    gsettings_set("org.gnome.desktop.interface", "color-scheme", "'prefer-dark'");
    // 3. Organize App Grid
    let apps: Vec<String> = [
        "org.gnome.Ptyxis.desktop",
        "org.gnome.Terminal.desktop",
        "Waydroid.desktop",
        "waydroid.desktop",
        "waydroid.com.aurora.store.desktop",
        "org.gnome.seahorse.Application.desktop",
        "seahorse.desktop",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let mut children = parse_strv(&gsettings_get("org.gnome.desktop.app-folders", "folder-children")).unwrap_or_default();
    if !children.iter().any(|c| c == "System") {
        children.push("System".into());
        gsettings_set("org.gnome.desktop.app-folders", "folder-children", &fmt_strv(&children));
    }
    let schema = "org.gnome.desktop.app-folders.folder:/org/gnome/desktop/app-folders/folders/System/";
    gsettings_set(schema, "name", "'X-GNOME-System.directory'");
    gsettings_set(schema, "translate", "true");
    let mut cur = parse_strv(&gsettings_get(schema, "apps")).unwrap_or_default();
    for a in &apps {
        if !cur.contains(a) {
            cur.push(a.clone());
        }
    }
    gsettings_set(schema, "apps", &fmt_strv(&cur));
    let util = "org.gnome.desktop.app-folders.folder:/org/gnome/desktop/app-folders/folders/Utilities/";
    let ua = parse_strv(&gsettings_get(util, "apps")).unwrap_or_default();
    let clean: Vec<String> = ua.iter().filter(|a| !apps.contains(a)).cloned().collect();
    if clean.len() != ua.len() {
        gsettings_set(util, "apps", &fmt_strv(&clean));
    }
    log::info!("Visuals and App Grid organized successfully");
    (true, "Desktop visuals and App Grid organized successfully.".into())
}
