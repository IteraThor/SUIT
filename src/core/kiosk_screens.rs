//! Kiosk screens: displays that each show one fullscreen web page, switched by scenes. Any screen can be one,
//! the main screen too (with a single screen, that is the classic kiosk); with several, the main screen is
//! most likely the touchscreen and stays the desktop.
//!
//! SUIT writes `~/.config/suit/kiosk_screens.json`. The `kiosk-screens@suit` shell extension reads it live: it
//! keeps each page fullscreen on its screen and moves every other window off the kiosk screens. Each screen's
//! Chromium has its own profile, so it is its own process; the login comes from one sign-in profile, copied
//! into each screen's profile before it starts. The SUIT Kiosk Screen Chrome
//! extension in it keeps a port to `suit kiosk-host` open, which opens the page this file asks for.
use super::display::{self, LogicalConfig, MutterState, PhysMonitor};
use super::i18n::tr;
use super::util::{home, project_dir, read_json, self_exe, write_atomic, write_file};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const DEFAULT_URL: &str = "https://play.autodarts.com/";
/// AutoGlow's live studio view and its live tournament dashboard (both made for a screen): suggested pages
/// for a kiosk screen.
/// localhost, not autoglow.local: AutoGlow runs on this PC, and its own mDNS name does not resolve here
/// (and is autoglow-<hostname>.local when another board took the name).
pub const AUTOGLOW_STUDIO_URL: &str = "http://localhost:8080/studio/live";
pub const AUTOGLOW_DASHBOARD_URL: &str = "http://localhost:8080/tournament/live";
/// AutoGlow's Club Stats on a TV, and the same following this PC's board: the live match while it plays
/// (AutoGlow opens the board's follow page in the Bridge's TV mode), Club Stats in between.
pub const AUTOGLOW_CLUB_URL: &str = "http://localhost:8080/club/live";
pub const AUTOGLOW_CLUB_FOLLOW_URL: &str = "http://localhost:8080/club/live?follow=1";
/// The AutoGlow address older SUIT versions saved for kiosk pages.
const OLD_AUTOGLOW_HOST: &str = "http://autoglow.local:8080";
/// The follow page of an Autodarts board: its live match, for a screen to watch.
pub fn board_follow_url(board_id: &str) -> Option<String> {
    let id = board_id.trim();
    let ok = !id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    ok.then(|| format!("https://play.autodarts.com/boards/{}/follow", id))
}

/// The follow page in the AutoGlow Bridge's TV mode: only the scores and the board, no buttons, no taps.
pub fn board_follow_tv_url(board_id: &str) -> Option<String> {
    board_follow_url(board_id).map(|u| format!("{}?agtv=1", u))
}

/// The pages suggested for a kiosk screen, before the ones used before: Autodarts, this PC's board (its id
/// from the Autodarts config) as it is and in TV mode, AutoGlow Studio, Dashboard and Club Stats (also
/// following the board).
pub fn suggested() -> Vec<String> {
    let id = super::autodarts::read_stored_auth(None).0;
    [
        Some(DEFAULT_URL.to_string()),
        board_follow_url(&id),
        board_follow_tv_url(&id),
        Some(AUTOGLOW_STUDIO_URL.into()),
        Some(AUTOGLOW_DASHBOARD_URL.into()),
        Some(AUTOGLOW_CLUB_URL.into()),
        Some(AUTOGLOW_CLUB_FOLLOW_URL.into()),
    ]
    .into_iter()
    .flatten()
    .collect()
}
/// The window class (Wayland app id) of the kiosk pages, and the hidden app GNOME files them under.
pub const KIOSK_APP_CLASS: &str = "suit-kiosk";
fn kiosk_app_file() -> PathBuf {
    home().join(".local/share/applications").join(format!("{}.desktop", KIOSK_APP_CLASS))
}
/// A hidden app for the kiosk pages: GNOME shows them as "SUIT Kiosk", apart from Chromium, and SUIT's
/// dock leaves hidden apps out.
fn write_kiosk_app() {
    let icon = project_dir().join("assets/icons/suit-kiosk.svg");
    let text = format!("[Desktop Entry]\nType=Application\nName=SUIT Kiosk\nIcon={}\nExec=true\nNoDisplay=true\nStartupWMClass={}\n", icon.display(), KIOSK_APP_CLASS);
    let path = kiosk_app_file();
    if std::fs::read_to_string(&path).ok().as_deref() != Some(&text) {
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let _ = write_file(&path, &text);
    }
}
/// The scene the first kiosk screen starts.
pub const FIRST_SCENE: &str = "Autodarts";
const RECENT_MAX: usize = 8;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Screen {
    /// Stable id from the display's identity (survives a change of port).
    pub id: String,
    /// The port it was last seen on.
    pub connector: String,
    pub vendor: String,
    pub product: String,
    pub serial: String,
    /// Short display name for the picture and the quick settings menu.
    pub name: String,
    pub sound: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Scene {
    pub name: String,
    /// Screen id -> page (a screen the scene does not know shows Autodarts).
    pub pages: BTreeMap<String, String>,
}

/// One logical monitor of a saved display layout: position, scale, turn, primary, and (connector, mode id) of
/// each display in it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct SavedMonitor {
    pub x: i32,
    pub y: i32,
    pub scale: f64,
    pub trans: u32,
    pub primary: bool,
    pub monitors: Vec<(String, String)>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Config {
    /// The SUIT binary, which the shell extension runs to switch scenes.
    pub suit: String,
    pub screens: Vec<Screen>,
    pub scenes: Vec<Scene>,
    /// The scene shown now.
    pub scene: String,
    /// Screen id -> the page it shows now.
    pub current: BTreeMap<String, String>,
    /// Screen id -> sound of the page sent to it, instead of the screen's own setting.
    pub sent_sound: BTreeMap<String, bool>,
    /// Addresses used before, newest first.
    pub recent: Vec<String>,
    /// Texts the shell extension shows, in SUIT's language.
    pub labels: BTreeMap<String, String>,
    /// Set while the kiosk is off and every display mirrors the main screen: the layout to go back to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mirror: Option<Vec<SavedMonitor>>,
}

/// Lowercase letters, digits and single dashes.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// A display's screen id: its vendor, product and serial. Without a serial the port tells twins apart.
pub fn screen_id(m: &PhysMonitor) -> String {
    let serial = m.serial.trim();
    let no_serial = serial.is_empty() || serial.trim_start_matches("0x").chars().all(|c| c == '0');
    let id = if no_serial { slug(&format!("{}-{}-{}", m.vendor, m.product, m.connector)) } else { slug(&format!("{}-{}-{}", m.vendor, m.product, serial)) };
    if id.is_empty() { slug(&m.connector) } else { id }
}

/// A screen's name short enough for the picture: "HKC OVERSEAS LIMITED 27\"" -> "HKC 27\"".
pub fn short_name(m: &PhysMonitor) -> String {
    const COMPANY: [&str; 13] = ["overseas", "limited", "ltd", "co", "inc", "corp", "corporation", "company", "electronics", "technology", "technologies", "international", "gmbh"];
    let full = if m.display_name.is_empty() { &m.product } else { &m.display_name };
    let kept: Vec<&str> = full.split_whitespace().filter(|w| !COMPANY.contains(&w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase().as_str())).collect();
    if kept.is_empty() { full.clone() } else { kept.join(" ") }
}

/// "play.autodarts.com" -> "https://play.autodarts.com", "localhost:3180" -> "http://localhost:3180".
pub fn normalize_url(url: &str) -> String {
    let u = url.trim();
    if u.is_empty() {
        return DEFAULT_URL.into();
    }
    if u.contains("://") || ["about:", "data:", "file:", "chrome:"].iter().any(|p| u.starts_with(p)) {
        return u.into();
    }
    let host = u.split(['/', ':']).next().unwrap_or("");
    let local = host == "localhost" || host.ends_with(".local") || host.chars().next().is_some_and(|c| c.is_ascii_digit());
    format!("{}://{}", if local { "http" } else { "https" }, u)
}

/// Ends the address of a page that shows only its video, filling the screen: `#suit-video`, or
/// `#suit-video=754,3600` to go on at second 754 of a video 3600 s long. The browser never gets to see it: SUIT's
/// extension reads it (kiosk_extension/background.js).
const VIDEO_MARK: &str = "#suit-video";

/// A page's address without the video mark, and whether it had one.
pub fn split_video(url: &str) -> (&str, bool) {
    url.rsplit_once(VIDEO_MARK).map_or((url, false), |(page, _)| (page, true))
}

/// The address a kiosk browser opens for `page`, still with its mark. YouTube may hang when its video is moved from
/// outside, but starts where its address says.
pub fn browser_url(page: &str) -> String {
    let Some((addr, mark)) = page.rsplit_once(VIDEO_MARK) else { return page.into() };
    let start: u32 = mark.trim_start_matches('=').split(',').next().and_then(|s| s.parse().ok()).unwrap_or(0);
    match addr.split_once(".youtube.com/watch?") {
        Some((site, query)) if start > 0 => {
            let query: Vec<&str> = query.split('#').next().unwrap_or("").split('&').filter(|p| !p.starts_with("t=")).collect();
            format!("{}.youtube.com/watch?{}&t={}s{}{}", site, query.join("&"), start, VIDEO_MARK, mark)
        }
        _ => page.into(),
    }
}

/// A page to keep (scenes, addresses used before): its video starts from the beginning.
fn from_start(url: &str) -> String {
    let (page, video) = split_video(url);
    if video { format!("{}{}", page, VIDEO_MARK) } else { url.into() }
}

/// A short name for a page: Autodarts, AutoGlow, else its host.
pub fn page_label(url: &str) -> String {
    if let (page, true) = split_video(url) {
        return format!("{} (video)", page_label(page));
    }
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let (path, query) = rest[host.len()..].split_once('?').unwrap_or((&rest[host.len()..], ""));
    let flag = |k: &str| query.split('&').any(|p| p == format!("{}=1", k));
    if host.ends_with("autodarts.com") || host.ends_with("autodarts.io") {
        let path = path.trim_end_matches('/');
        if path.starts_with("/boards/") && path.ends_with("/follow") {
            if flag("agtv") { "AD Follow Board (TV)".into() } else { "AD Follow Board".into() }
        } else {
            "Play Autodarts".into()
        }
    } else if host.starts_with("autoglow") || host == "localhost:8080" || host == "127.0.0.1:8080" {
        let path = path.trim_start_matches('/');
        if path.starts_with("studio") {
            "AG Studio".into()
        } else if path.starts_with("club") {
            if query.split('&').any(|p| p.starts_with("follow=")) { "AG Club Stats + Board".into() } else { "AG Club Stats".into() }
        } else if path.starts_with("dashboard") || path.starts_with("tournament") {
            "AG Dashboard".into()
        } else {
            "AutoGlow".into()
        }
    } else if host.is_empty() {
        url.into()
    } else {
        host.trim_start_matches("www.").into()
    }
}

impl Config {
    pub fn screen(&self, id: &str) -> Option<&Screen> {
        self.screens.iter().find(|s| s.id == id)
    }
    pub fn screen_on(&self, connector: &str) -> Option<&Screen> {
        self.screens.iter().find(|s| s.connector == connector)
    }
    /// The page screen `id` shows now.
    pub fn page(&self, id: &str) -> String {
        self.current.get(id).cloned().unwrap_or_else(|| DEFAULT_URL.into())
    }
    /// Is screen `id` heard now?
    pub fn sound(&self, id: &str) -> bool {
        self.sent_sound.get(id).copied().unwrap_or_else(|| self.screen(id).is_some_and(|s| s.sound))
    }
    fn active_scene(&self) -> Option<&Scene> {
        self.scenes.iter().find(|s| s.name == self.scene)
    }

    /// The page scene `sc` shows on screen `id`.
    fn scene_page(sc: &Scene, id: &str) -> String {
        sc.pages.get(id).cloned().unwrap_or_else(|| DEFAULT_URL.into())
    }

    /// Make a display a kiosk screen. The very first one starts the scene "Autodarts"; a new screen shows
    /// Autodarts in every scene until it is changed.
    pub fn add_screen(&mut self, s: Screen) {
        let id = s.id.clone();
        if let Some(old) = self.screens.iter_mut().find(|o| o.id == id) {
            old.connector = s.connector;
            return;
        }
        self.screens.push(s);
        if self.scenes.is_empty() {
            self.scenes.push(Scene { name: FIRST_SCENE.into(), pages: BTreeMap::new() });
        }
        if self.active_scene().is_none() {
            self.scene = self.scenes[0].name.clone();
        }
        for sc in &mut self.scenes {
            sc.pages.entry(id.clone()).or_insert_with(|| DEFAULT_URL.into());
        }
        let page = self.active_scene().map(|sc| Self::scene_page(sc, &id)).unwrap_or_else(|| DEFAULT_URL.into());
        self.current.insert(id, page);
    }

    /// Back to a normal desktop screen: it leaves the scenes too (the scenes stay for the other screens).
    pub fn remove_screen(&mut self, id: &str) {
        self.screens.retain(|s| s.id != id);
        self.current.remove(id);
        self.sent_sound.remove(id);
        for sc in &mut self.scenes {
            sc.pages.remove(id);
        }
    }

    /// Show scene `name`: returns the screens whose page or sound changes (None: no such scene).
    pub fn switch_scene(&mut self, name: &str) -> Option<Vec<String>> {
        let sc = self.scenes.iter().find(|s| s.name == name)?.clone();
        let mut changed = vec![];
        for s in &self.screens {
            let url = Self::scene_page(&sc, &s.id);
            let sound = self.sent_sound.remove(&s.id).is_some_and(|on| on != s.sound);
            if self.current.insert(s.id.clone(), url.clone()) != Some(url) || sound {
                changed.push(s.id.clone());
            }
        }
        self.scene = sc.name;
        Some(changed)
    }

    /// Scene `scene` shows `url` on screen `id`. True when that screen's page changes now (the scene is shown).
    pub fn set_scene_page(&mut self, scene: &str, id: &str, url: &str) -> bool {
        if self.screen(id).is_none() {
            return false;
        }
        let url = normalize_url(url);
        let Some(sc) = self.scenes.iter_mut().find(|s| s.name == scene) else { return false };
        sc.pages.insert(id.into(), url.clone());
        self.recent.retain(|u| u != &url);
        self.recent.insert(0, url.clone());
        self.recent.truncate(RECENT_MAX);
        if self.scene != scene {
            return false;
        }
        let heard = self.sound(id);
        self.sent_sound.remove(id);
        self.current.insert(id.into(), url.clone()) != Some(url) || self.sound(id) != heard
    }

    /// Screen `id` shows `url` now, outside the scenes, with or without `sound` (None: as the screen is set): the
    /// next scene switch brings the scene's page back. True when its page or sound changes.
    pub fn show_page(&mut self, id: &str, url: &str, sound: Option<bool>) -> bool {
        if self.screen(id).is_none() {
            return false;
        }
        let url = normalize_url(url);
        let keep = from_start(&url);
        self.recent.retain(|u| u != &keep);
        self.recent.insert(0, keep);
        self.recent.truncate(RECENT_MAX);
        let heard = self.sound(id);
        match sound {
            Some(on) => self.sent_sound.insert(id.into(), on),
            None => self.sent_sound.remove(id),
        };
        self.current.insert(id.into(), url.clone()) != Some(url) || self.sound(id) != heard
    }

    /// The page the shown scene has for screen `id`.
    pub fn scene_page_of(&self, id: &str) -> String {
        self.active_scene().map(|sc| Self::scene_page(sc, id)).unwrap_or_else(|| DEFAULT_URL.into())
    }

    /// A new scene `name`, starting as a copy of the one shown now. False for an empty or taken name.
    pub fn add_scene(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || self.scenes.iter().any(|s| s.name == name) {
            return false;
        }
        let pages = self.screens.iter().map(|s| (s.id.clone(), from_start(&self.page(&s.id)))).collect();
        self.scenes.push(Scene { name: name.into(), pages });
        if self.active_scene().is_none() {
            self.scene = name.into();
        }
        true
    }

    pub fn rename_scene(&mut self, old: &str, new: &str) -> bool {
        let new = new.trim();
        if new.is_empty() || (new != old && self.scenes.iter().any(|s| s.name == new)) {
            return false;
        }
        let Some(sc) = self.scenes.iter_mut().find(|s| s.name == old) else { return false };
        sc.name = new.into();
        if self.scene == old {
            self.scene = new.into();
        }
        true
    }

    /// Delete a scene (never the last one): the screens whose page changes because the shown scene went.
    pub fn delete_scene(&mut self, name: &str) -> Option<Vec<String>> {
        if self.scenes.len() < 2 || !self.scenes.iter().any(|s| s.name == name) {
            return None;
        }
        self.scenes.retain(|s| s.name != name);
        if self.scene != name {
            return Some(vec![]);
        }
        let first = self.scenes[0].name.clone();
        self.switch_scene(&first)
    }

    /// Follow each screen to the port its display is on now. True when a port changed.
    pub fn resolve(&mut self, mons: &[PhysMonitor]) -> bool {
        let mut changed = false;
        let mut used: Vec<String> = vec![];
        for s in &mut self.screens {
            let hits: Vec<&PhysMonitor> = mons.iter().filter(|m| screen_id(m) == s.id && !used.contains(&m.connector)).collect();
            let Some(m) = hits.iter().find(|m| m.connector == s.connector).or(hits.first()) else { continue };
            used.push(m.connector.clone());
            if s.connector != m.connector {
                s.connector = m.connector.clone();
                changed = true;
            }
        }
        changed
    }
}

/// The main screen, where apps and dialogs open: the primary display, else the first active display a touchscreen
/// is tied to, else the first one.
pub fn pick_master(st: &MutterState, tied: &[String]) -> Option<String> {
    let active = |c: &String| st.logical.iter().any(|lm| lm.monitors.contains(c));
    let primary = st.logical.iter().find(|lm| lm.primary).and_then(|lm| lm.monitors.first().cloned());
    primary.or_else(|| tied.iter().find(|c| active(c)).cloned()).or_else(|| st.logical.first()?.monitors.first().cloned())
}

/// Connectors of the displays a touchscreen is tied to.
pub fn touch_connectors(st: &MutterState) -> Vec<String> {
    display::get_touchscreens()
        .iter()
        .filter_map(|t| display::touch_output(&t.id))
        .filter_map(|o| display::tied_monitor(&o, &st.monitors).map(|m| m.connector.clone()))
        .collect()
}

pub fn master(st: &MutterState) -> Option<String> {
    pick_master(st, &touch_connectors(st))
}

// ---- mirror ----

/// The layout now, to go back to after mirroring.
pub fn saved_layout(st: &MutterState) -> Vec<SavedMonitor> {
    let mode = |c: &String| st.monitors.iter().find(|m| &m.connector == c).and_then(|m| m.current.as_ref()).map(|m| m.id.clone()).unwrap_or_default();
    st.logical
        .iter()
        .map(|lm| SavedMonitor { x: lm.x, y: lm.y, scale: lm.scale, trans: lm.trans, primary: lm.primary, monitors: lm.monitors.iter().map(|c| (c.clone(), mode(c))).collect() })
        .collect()
}

/// Do two displays or more show the same picture now?
pub fn is_mirrored(st: &MutterState) -> bool {
    st.logical.iter().any(|lm| lm.monitors.len() > 1)
}

/// Every active display showing the main screen `main`: one logical monitor at the largest size they all have
/// (the main screen's own size when they all have it), turned and scaled like the main screen. Mutter mirrors
/// only displays of the same size. Err: what is missing.
pub fn mirror_layout(st: &MutterState, main: &str) -> Result<Vec<LogicalConfig>, String> {
    let active: Vec<&PhysMonitor> = st.monitors.iter().filter(|m| st.logical.iter().any(|lm| lm.monitors.contains(&m.connector))).collect();
    let (Some(lm), Some(m)) = (st.logical.iter().find(|lm| lm.monitors.iter().any(|c| c == main)), active.iter().find(|m| m.connector == main)) else {
        return Err(format!("{} is not an active display", main));
    };
    if active.len() < 2 {
        return Err(tr("Only one screen is on: nothing to mirror."));
    }
    let cur = m.current.as_ref().map(|c| (c.w, c.h));
    let mut sizes: Vec<(i32, i32)> = m.modes.iter().map(|x| (x.w, x.h)).collect();
    sizes.sort_by_key(|(w, h)| std::cmp::Reverse(w * h));
    let has = |p: &PhysMonitor, (w, h): (i32, i32)| p.modes.iter().any(|x| x.w == w && x.h == h);
    let size = cur.into_iter().chain(sizes).find(|s| active.iter().all(|p| has(p, *s))).ok_or_else(|| tr("The screens have no size in common to mirror."))?;
    // each display keeps its own mode when it has the size already, else the one with the highest rate
    let mode_of = |p: &PhysMonitor| {
        p.current.as_ref().filter(|c| (c.w, c.h) == size).or_else(|| p.modes.iter().filter(|x| (x.w, x.h) == size).max_by(|a, b| a.rate.total_cmp(&b.rate))).map(|x| x.id.clone())
    };
    let mut ordered = active.clone();
    ordered.sort_by_key(|p| p.connector != main);
    let phys = ordered.iter().filter_map(|p| Some((p.connector.clone(), mode_of(p)?, HashMap::new()))).collect();
    let scale = if Some(size) == cur { lm.scale } else { 1.0 };
    Ok(vec![(0, 0, scale, lm.trans, true, phys)])
}

/// The saved layout for the displays connected now: a display that is gone is left out (the rest move up to
/// 0,0, as Mutter wants), one with a new mode list gets a mode of the same size, else its preferred one.
pub fn restore_layout(saved: &[SavedMonitor], st: &MutterState) -> Vec<LogicalConfig> {
    let mut out: Vec<LogicalConfig> = saved
        .iter()
        .filter_map(|lm| {
            let phys: Vec<_> = lm
                .monitors
                .iter()
                .filter_map(|(c, id)| {
                    let m = st.monitors.iter().find(|m| &m.connector == c)?;
                    let size = id.split('@').next().unwrap_or("");
                    let mode = m.modes.iter().find(|x| &x.id == id).or_else(|| m.modes.iter().find(|x| format!("{}x{}", x.w, x.h) == size)).or_else(|| m.modes.iter().find(|x| x.preferred)).or(m.modes.first())?;
                    Some((c.clone(), mode.id.clone(), HashMap::new()))
                })
                .collect();
            (!phys.is_empty()).then(|| (lm.x, lm.y, lm.scale, lm.trans, lm.primary, phys))
        })
        .collect();
    let (min_x, min_y) = (out.iter().map(|l| l.0).min().unwrap_or(0), out.iter().map(|l| l.1).min().unwrap_or(0));
    for l in &mut out {
        l.0 -= min_x;
        l.1 -= min_y;
    }
    if !out.iter().any(|l| l.4) {
        if let Some(first) = out.first_mut() {
            first.4 = true;
        }
    }
    out
}

/// `suit kiosk-screens mirror on`: close the kiosk pages and show the main screen on every display, to show
/// something that is no web page. Temporary like the Wireless Screen's layouts: GNOME asks nothing, and the
/// next login has the saved layout again.
pub fn mirror_on() -> Result<(), String> {
    let mut cfg = load();
    if cfg.mirror.is_some() {
        return Ok(());
    }
    let st = display::get_current_mutter_state(2).ok_or_else(|| tr("No monitors detected via GNOME Mutter"))?;
    let main = master(&st).ok_or_else(|| tr("No monitors detected via GNOME Mutter"))?;
    let lms = mirror_layout(&st, &main)?;
    // saved first: the shell extension then stops placing kiosk pages (it minimizes them until they close)
    cfg.mirror = Some(saved_layout(&st));
    if !save(&mut cfg) {
        return Err("could not save the kiosk screens".into());
    }
    if !display::apply_monitors_config(st.serial, 1, lms) {
        cfg.mirror = None;
        save(&mut cfg);
        return Err(tr("Could not mirror the screens."));
    }
    log::info!("Kiosk off, every screen mirrors {}", main);
    stop_all();
    Ok(())
}

/// `suit kiosk-screens mirror off`: the layout from before, and the kiosk pages of the scene shown before.
pub fn mirror_off() -> Result<(), String> {
    if end_mirror()? {
        start();
        log::info!("Mirroring off, kiosk scene {} back", load().scene);
    }
    Ok(())
}

/// Put the layout from before mirroring back, without starting the kiosk pages. False: was not mirroring.
fn end_mirror() -> Result<bool, String> {
    let mut cfg = load();
    let Some(saved) = cfg.mirror.clone() else { return Ok(false) };
    let st = display::get_current_mutter_state(2).ok_or_else(|| tr("No monitors detected via GNOME Mutter"))?;
    // still mirrored (no login or display change put the saved layout back meanwhile): back to it
    if is_mirrored(&st) && !display::apply_monitors_config(st.serial, 1, restore_layout(&saved, &st)) {
        return Err(tr("Could not put the screens back."));
    }
    cfg.mirror = None;
    save(&mut cfg);
    // let Mutter and the shell extension see the new layout before the pages open on it
    std::thread::sleep(Duration::from_millis(800));
    Ok(true)
}

// ---- files ----

pub fn config_path() -> PathBuf {
    home().join(".config/suit/kiosk_screens.json")
}
pub fn autostart_file() -> PathBuf {
    home().join(".config/autostart/suit-kiosk-screens.desktop")
}
pub fn profiles_root() -> PathBuf {
    home().join(".local/share/suit/kiosk-screens")
}
/// The one profile the user signs in with; outside `kiosk-screens/`, so its window is an ordinary one.
pub fn signin_dir() -> PathBuf {
    home().join(".local/share/suit/kiosk-signin")
}
pub fn profile_dir(id: &str) -> PathBuf {
    profiles_root().join(id)
}
/// Per screen: `<id>.host` (pid of its connected native host), `<id>.page` (the page it was last sent) and
/// `<id>.controls` ("1" when its page shows the In-Page Controls).
pub fn runtime_dir() -> PathBuf {
    let base = std::env::var("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() })));
    base.join("suit-kiosk-screens")
}

pub fn load() -> Config {
    read_json(config_path())
        .and_then(|v| {
            // older suggestions: autoglow.local (does not resolve here) and AutoGlow's settings dashboard
            let text = v.to_string().replace(OLD_AUTOGLOW_HOST, "http://localhost:8080").replace("\"http://localhost:8080/dashboard\"", &format!("\"{}\"", AUTOGLOW_DASHBOARD_URL));
            serde_json::from_str(&text).ok()
        })
        .unwrap_or_default()
}

/// The texts the shell extension shows, in SUIT's language.
fn labels() -> BTreeMap<String, String> {
    [("scene", "Scene"), ("scenes", "Scenes"), ("mirror", "Mirror Touchscreen")].iter().map(|(k, v)| (k.to_string(), tr(v))).collect()
}

pub fn save(cfg: &mut Config) -> bool {
    cfg.suit = self_exe().display().to_string();
    cfg.labels = labels();
    let text = serde_json::to_string_pretty(cfg).unwrap_or_default() + "\n";
    match write_atomic(config_path(), text.as_bytes()) {
        Ok(_) => true,
        Err(e) => {
            log::error!("Failed saving kiosk screens: {}", e);
            false
        }
    }
}

// ---- browsers ----

/// The kiosk screen a Chromium command line belongs to: its `--user-data-dir` is SUIT's profile of that screen.
/// Chromium rewrites its process title, so its arguments are separated by spaces, not NULs: search the text.
pub fn screen_of_cmdline(cmd: &str) -> Option<String> {
    const FLAG: &str = "--user-data-dir=";
    const MARK: &str = "/suit/kiosk-screens/";
    let rest = &cmd[cmd.find(FLAG)? + FLAG.len()..];
    let at = rest.find(MARK)?;
    if rest[..at].contains(" --") {
        return None; // the profile is another one; the mark is in a later argument
    }
    let tail = &rest[at + MARK.len()..];
    let id: String = tail.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    let after = tail[id.len()..].chars().next();
    (!id.is_empty() && matches!(after, None | Some(' ') | Some('/'))).then_some(id)
}

/// A process's command line, its arguments joined by spaces.
pub fn cmdline(pid: i32) -> String {
    std::fs::read(format!("/proc/{}/cmdline", pid)).map(|b| String::from_utf8_lossy(&b).replace('\0', " ").trim_end().to_string()).unwrap_or_default()
}

/// The main browser process of each running kiosk screen (helpers carry `--type=`).
pub fn running() -> BTreeMap<String, i32> {
    let mut out = BTreeMap::new();
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else { continue };
        let cmd = cmdline(pid);
        if cmd.contains(" --type=") {
            continue;
        }
        if let Some(id) = screen_of_cmdline(&cmd) {
            out.entry(id).or_insert(pid);
        }
    }
    out
}

fn alive(pid: i32) -> bool {
    std::path::Path::new(&format!("/proc/{}", pid)).exists()
}

/// Is the kiosk extension of screen `id` connected (so a new page arrives without a restart)?
pub fn host_connected(id: &str) -> bool {
    std::fs::read_to_string(runtime_dir().join(format!("{}.host", id))).ok().and_then(|s| s.trim().parse::<i32>().ok()).is_some_and(alive)
}

/// The page `id` was last sent (or started with).
pub fn shown_page(id: &str) -> Option<String> {
    std::fs::read_to_string(runtime_dir().join(format!("{}.page", id))).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Does screen `id` show the In-Page Controls (set when its browser starts: only the main screen's does)?
pub fn shows_controls(id: &str) -> bool {
    std::fs::read_to_string(runtime_dir().join(format!("{}.controls", id))).is_ok_and(|s| s.trim() == "1")
}

pub fn set_shown_page(id: &str, url: &str) {
    let _ = write_file(runtime_dir().join(format!("{}.page", id)), url);
}

/// The kiosk-screens shell extension is running. Without it a kiosk page would open fullscreen wherever GNOME
/// puts it, often on the touchscreen, and cover it: then no kiosk page is started at all.
pub fn guard_active() -> bool {
    super::desktop::extension_state(super::desktop::KIOSK_SCREENS_UUID) == Some("ACTIVE")
}

/// An update installed newer kiosk-screens extension files than the running GNOME Shell has loaded.
pub fn guard_outdated() -> bool {
    super::desktop::extension_needs_relogin(super::desktop::KIOSK_SCREENS_UUID, &super::desktop::kiosk_screens_user_dir())
}

/// Is `connector` the main screen (GNOME's primary display) now?
fn is_main(connector: &str) -> bool {
    display::get_current_mutter_state(2).as_ref().and_then(master).as_deref() == Some(connector)
}

/// Start the browser of one screen: its own profile, with SUIT's extension, which mutes the page when the screen has
/// no sound, and the add-ons.
pub fn launch(s: &Screen, url: &str) -> bool {
    // the main screen's page is where it belongs anyway; any other screen's page needs the shell extension
    let main = is_main(&s.connector);
    if !main && !guard_active() {
        log::warn!("Kiosk screen {}: not started, GNOME Shell has not loaded {} (log out and in once)", s.id, super::desktop::KIOSK_SCREENS_UUID);
        return false;
    }
    let profile = profile_dir(&s.id);
    if copy_login(&signin_dir(), &profile) {
        log::info!("Kiosk screen {}: login copied from the sign-in profile", s.id);
    }
    seed_profile(&profile);
    let ext = super::kiosk::sync_kiosk_extension();
    super::kiosk::write_profile_manifest(&profile);
    super::kiosk::remove_old_screen_extension();
    let browser = super::kiosk::resolve_browser(None);
    let mut args: Vec<String> = vec![browser];
    args.extend(super::kiosk::base_kiosk_flags());
    args.push("--no-first-run".into());
    // its own app, not Chromium: else GNOME groups it with Chromium and a tap on Chromium in the dock
    // brings up this kiosk page instead of opening a browser on the main screen
    args.push(format!("--class={}", KIOSK_APP_CLASS));
    args.push(format!("--user-data-dir={}", profile.display()));
    // only the main screen's kiosk shows the In-Page Controls (power, exit kiosk), as it is the one you touch;
    // the extension asks `suit kiosk-host`, which reads this
    let _ = write_file(runtime_dir().join(format!("{}.controls", s.id)), if main { "1" } else { "0" });
    let mut exts = ext.display().to_string();
    for p in addons() {
        exts += &format!(",{}", p.display());
    }
    args.push(format!("--load-extension={}", exts));
    // nobody clicks here: a video may start by itself
    args.push("--autoplay-policy=no-user-gesture-required".into());
    // nor answers what a site asks for (notifications, location); the main screen can be touched, and Autodarts may
    // want its camera there
    args.push(if main { "--disable-notifications" } else { "--deny-permission-prompts" }.into());
    args.push(split_video(&browser_url(url)).0.into()); // the extension asks for the page with its mark
    set_shown_page(&s.id, url);
    log::info!("Kiosk screen {} ({}): starting {}", s.id, s.connector, url);
    let refs: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
    super::util::spawn(&refs)
}

/// The ad blocker and the cookie popup add-on to load; with one missing, the first browser this process starts waits
/// for its download.
fn addons() -> Vec<PathBuf> {
    static FIRST: std::sync::Once = std::sync::Once::new();
    if !super::adblock::complete() {
        FIRST.call_once(|| {
            if let Err(e) = super::adblock::update() {
                log::warn!("Kiosk screens: starting without {}", e);
            }
        });
    }
    super::adblock::installed()
}

/// After the start at login: look for newer add-ons, for the next start. The network may take a while to come up;
/// kiosk screens that had to start without one restart with it.
pub fn update_addons() {
    let before = super::adblock::installed().len();
    for _ in 0..20 {
        match super::adblock::update() {
            Ok(()) => break,
            Err(e) => log::info!("Kiosk screens: {}, trying again", e),
        }
        std::thread::sleep(Duration::from_secs(15));
    }
    if super::adblock::installed().len() > before {
        stop_all();
        start();
    }
}

/// A profile ready to start: no stale lock, and when new no translate bar and no "save password?".
fn seed_profile(profile: &Path) {
    let _ = std::fs::create_dir_all(profile);
    for p in glob::glob(&format!("{}/Singleton*", profile.display())).map(|g| g.flatten().collect::<Vec<_>>()).unwrap_or_default() {
        let _ = std::fs::remove_file(p);
    }
    let prefs = profile.join("Default/Preferences");
    if !prefs.exists() {
        let _ = write_file(&prefs, r#"{"translate":{"enabled":false},"credentials_enable_service":false,"profile":{"password_manager_enabled":false}}"#);
    }
}

/// Caches, not worth copying, and the service workers: copied, the extensions' registrations (Kiosk Controls,
/// AutoGlow Bridge) came without their scripts, so the next start ran no extension background at all and every
/// In-Page Control failed with "Receiving end does not exist". Not copied, Chromium registers them anew.
const NO_COPY: [&str; 9] = ["Cache", "Code Cache", "GPUCache", "GrShaderCache", "DawnCache", "DawnGraphiteCache", "DawnWebGPUCache", "CacheStorage", "Service Worker"];

fn copy_tree(from: &Path, to: &Path) {
    let _ = std::fs::create_dir_all(to);
    for e in std::fs::read_dir(from).into_iter().flatten().flatten() {
        let name = e.file_name();
        if NO_COPY.iter().any(|n| name == *n) {
            continue;
        }
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() {
            copy_tree(&e.path(), &to.join(&name));
        } else if t.is_file() {
            let _ = std::fs::copy(e.path(), to.join(&name));
        }
    }
}

/// What of the sign-in profile is handed to the screens: the login (cookies), the settings and the extensions
/// added in it (their folder changes when one comes or goes).
const SIGNIN_MARKS: [&str; 4] = ["Default/Cookies", "Default/Preferences", "Default/Secure Preferences", "Default/Extensions"];

/// Give the screen profile `to` the login and extensions of the sign-in profile `from`: its `Default` profile
/// (without NO_COPY) and `Local State`, once per sign-in (one of SIGNIN_MARKS changed since the last copy).
/// True when copied.
pub fn copy_login(from: &Path, to: &Path) -> bool {
    if !from.join("Default/Cookies").exists() && !from.join("Default/Extensions").exists() {
        return false;
    }
    let mark = SIGNIN_MARKS
        .iter()
        .map(|p| {
            std::fs::metadata(from.join(p)).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0).to_string()
        })
        .collect::<Vec<_>>()
        .join(" ");
    let stamp = to.join(".signin");
    if std::fs::read_to_string(&stamp).is_ok_and(|s| s.trim() == mark) {
        return false;
    }
    let _ = std::fs::remove_dir_all(to.join("Default"));
    copy_tree(&from.join("Default"), &to.join("Default"));
    if from.join("Local State").exists() {
        let _ = std::fs::copy(from.join("Local State"), to.join("Local State"));
    }
    let _ = write_file(&stamp, &mark);
    true
}

/// Is the sign-in browser open?
pub fn signin_open() -> bool {
    let flag = format!("--user-data-dir={}", signin_dir().display());
    std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|e| {
        let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else { return false };
        let cmd = cmdline(pid);
        !cmd.contains(" --type=") && cmd.split(' ').any(|a| a == flag)
    })
}

/// `suit kiosk-screens signin`: open every scene page in a normal browser window (it lands on the main screen),
/// wait until it is closed, then restart the kiosk screens with that login.
pub fn sign_in() -> Result<(), String> {
    let cfg = load();
    let mut pages: Vec<String> = vec![];
    for url in cfg.scenes.iter().flat_map(|sc| sc.pages.values()) {
        let url = split_video(url).0.to_string();
        if !pages.contains(&url) {
            pages.push(url);
        }
    }
    if pages.is_empty() {
        pages.push(DEFAULT_URL.into());
    }
    open_signin(pages)
}

/// `suit kiosk-screens extensions`: the kiosk browsers have no toolbar, so extensions are added in the sign-in
/// browser (Chrome Web Store, or "Load unpacked" on the extensions page); once it is closed every kiosk screen
/// restarts with them.
pub fn add_extensions() -> Result<(), String> {
    open_signin(vec!["chrome://extensions/".into(), "https://chromewebstore.google.com/category/extensions".into()])
}

/// Open `pages` in the sign-in browser, wait until it is closed, then restart the kiosk screens with its profile.
fn open_signin(pages: Vec<String>) -> Result<(), String> {
    let dir = signin_dir();
    if !signin_open() {
        seed_profile(&dir);
    }
    let mut args: Vec<String> = vec![super::kiosk::resolve_browser(None), "--no-first-run".into(), format!("--user-data-dir={}", dir.display()), "--new-window".into()];
    args.extend(pages);
    let refs: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
    if !super::util::spawn(&refs) {
        return Err(tr("Could not open the browser."));
    }
    log::info!("Kiosk screens: sign-in browser open");
    std::thread::sleep(Duration::from_secs(2));
    let t = Instant::now();
    while signin_open() && t.elapsed() < Duration::from_secs(4 * 3600) {
        std::thread::sleep(Duration::from_millis(500));
    }
    log::info!("Kiosk screens: sign-in browser closed, restarting the kiosk screens");
    stop_all();
    start();
    Ok(())
}

/// `suit kiosk-host` asked to leave the kiosk by the page it shows: close that screen's browser now (not the
/// others). False when the asking browser is no kiosk screen.
pub fn close_own(id: &str) -> bool {
    let Some(pid) = running().get(id).copied() else { return false };
    unsafe {
        libc::kill(pid, libc::SIGTERM);
    }
    true
}

/// Close one screen's browser and wait up to 5 s for it to go.
pub fn stop(id: &str) {
    let Some(pid) = running().get(id).copied() else { return };
    unsafe {
        libc::kill(pid, libc::SIGTERM);
    }
    let t = Instant::now();
    while alive(pid) && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(100));
    }
    log::info!("Kiosk screen {}: browser closed", id);
}

/// Show each screen its page: a connected screen extension picks the change up by itself; otherwise the
/// browser restarts with the page (its login stays in the profile). Screens not connected now are skipped.
pub fn deliver(cfg: &Config, ids: &[String]) {
    if cfg.mirror.is_some() {
        return; // the kiosk is off while mirroring; it comes back with the page in the config
    }
    let st = display::get_current_mutter_state(2);
    let run = running();
    for id in ids {
        let Some(s) = cfg.screen(id) else { continue };
        if run.contains_key(id) && host_connected(id) {
            continue;
        }
        if run.contains_key(id) {
            stop(id);
        }
        let connected = st.as_ref().map_or(true, |st| st.monitors.iter().any(|m| m.connector == s.connector));
        if connected {
            launch(s, &cfg.page(id));
        }
    }
}

/// `suit kiosk-screens start` (login autostart and after a change): follow ports, start every connected
/// kiosk screen that is not running.
pub fn start() -> usize {
    let mut cfg = load();
    if cfg.screens.is_empty() {
        return 0;
    }
    write_kiosk_app();
    if cfg.labels != labels() {
        save(&mut cfg); // saved by an older SUIT, without the newer texts
    }
    let st = display::get_current_mutter_state(10);
    if cfg.mirror.is_some() {
        if st.as_ref().is_some_and(is_mirrored) {
            return 0; // the kiosk is off while mirroring
        }
        // a login or a display change put a layout back: mirroring is over
        cfg.mirror = None;
        save(&mut cfg);
    }
    if let Some(st) = &st {
        if cfg.resolve(&st.monitors) {
            save(&mut cfg);
        }
    }
    // at login GNOME Shell may still be loading its extensions (only needed for screens other than the main one)
    let main = st.as_ref().and_then(master);
    let others = cfg.screens.iter().any(|s| Some(&s.connector) != main.as_ref());
    if others && !(0..30).any(|i| {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        guard_active()
    }) {
        log::warn!("Kiosk screens other than the main one not started: GNOME Shell has not loaded {}", super::desktop::KIOSK_SCREENS_UUID);
    }
    let run = running();
    let mut n = 0;
    for s in &cfg.screens {
        let connected = st.as_ref().map_or(true, |st| st.monitors.iter().any(|m| m.connector == s.connector));
        if connected && !run.contains_key(&s.id) && launch(s, &cfg.page(&s.id)) {
            n += 1;
        }
    }
    n
}

/// Close every kiosk screen browser, all at once, and wait up to 5 s for them to go.
pub fn stop_all() {
    let run = running();
    for pid in run.values() {
        unsafe {
            libc::kill(*pid, libc::SIGTERM);
        }
    }
    let t = Instant::now();
    while run.values().any(|p| alive(*p)) && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(100));
    }
    for id in run.keys() {
        log::info!("Kiosk screen {}: browser closed", id);
    }
}

fn write_autostart(on: bool) {
    let f = autostart_file();
    if !on {
        let _ = std::fs::remove_file(&f);
        return;
    }
    let content = format!(
        "[Desktop Entry]\nType=Application\nName=SUIT Kiosk Screens\nExec=\"{}\" kiosk-screens start\nHidden=false\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\nX-GNOME-Autostart-Delay=2\n",
        self_exe().display()
    );
    if let Err(e) = write_file(&f, &content) {
        log::error!("Failed writing {}: {}", f.display(), e);
    }
}

/// The older single kiosk (Kiosk Mode's "Start on Login" before screens and scenes) becomes the main screen's
/// kiosk screen with the same page; nothing starts now, it starts at the next login as before.
pub fn migrate_single_kiosk() {
    let old = super::kiosk::autostart_file();
    let Ok(entry) = std::fs::read_to_string(&old) else { return };
    let mut cfg = load();
    if !cfg.screens.is_empty() {
        let _ = std::fs::remove_file(&old);
        return;
    }
    let Some(st) = display::get_current_mutter_state(2) else { return };
    let Some(m) = master(&st).and_then(|c| st.monitors.iter().find(|m| m.connector == c).cloned()) else { return };
    // Exec=… "URL": the page is the last quoted word
    let url = entry.lines().find_map(|l| l.strip_prefix("Exec=")).and_then(|l| l.trim_end().strip_suffix('"')).and_then(|l| l.rsplit_once('"')).map(|(_, u)| u.to_string());
    let s = Screen { id: screen_id(&m), connector: m.connector.clone(), vendor: m.vendor.clone(), product: m.product.clone(), serial: m.serial.clone(), name: short_name(&m), sound: true };
    let id = s.id.clone();
    cfg.add_screen(s);
    if let Some(u) = url.filter(|u| !u.is_empty()) {
        let scene = cfg.scene.clone();
        cfg.set_scene_page(&scene, &id, &normalize_url(&u));
    }
    if save(&mut cfg) {
        write_autostart(true);
        let _ = std::fs::remove_file(&old);
        log::info!("The kiosk started at login is now the main screen's kiosk screen ({})", m.connector);
    }
}

/// What turning a screen into a kiosk needs from the user afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// GNOME Shell only finds the new extension at the next login.
    Relogin,
}

/// Make the display on `connector` a kiosk screen (or a normal one again).
pub fn set_kiosk(connector: &str, on: bool) -> Result<Outcome, String> {
    // without a kiosk screen the menu has no switch to end the mirroring
    let mirrored = end_mirror()?;
    let st = display::get_current_mutter_state(2).ok_or_else(|| tr("No monitors detected via GNOME Mutter"))?;
    let mut cfg = load();
    if !on {
        let Some(id) = cfg.screen_on(connector).map(|s| s.id.clone()) else {
            if mirrored {
                start();
            }
            return Ok(Outcome::Done);
        };
        stop(&id);
        cfg.remove_screen(&id);
        save(&mut cfg);
        if cfg.screens.is_empty() {
            write_autostart(false);
            super::desktop::disable_extension(super::desktop::KIOSK_SCREENS_UUID);
        } else if mirrored {
            start();
        }
        log::info!("Kiosk screen {} ({}) is a desktop screen again", id, connector);
        return Ok(Outcome::Done);
    }
    let m = st.monitors.iter().find(|m| m.connector == connector).ok_or_else(|| format!("{} is not connected", connector))?;
    let main = master(&st).as_deref() == Some(connector);
    if main && super::kiosk::autostart_file().exists() {
        // the main screen's kiosk is this one now, not the older single kiosk (its own autostart)
        super::kiosk::set_autostart(false, "", "", true);
    }
    // sound only on the main screen's page at first, so one page calls the scores
    cfg.add_screen(Screen { id: screen_id(m), connector: connector.into(), vendor: m.vendor.clone(), product: m.product.clone(), serial: m.serial.clone(), name: short_name(m), sound: main });
    if !save(&mut cfg) {
        return Err("could not save the kiosk screens".into());
    }
    write_autostart(true);
    let ext = super::desktop::enable_extension(super::desktop::KIOSK_SCREENS_UUID, &super::desktop::kiosk_screens_source_dir(), &super::desktop::kiosk_screens_user_dir());
    // a page on another screen only starts with the extension running (it keeps the page off the main screen)
    start();
    log::info!("{} is a kiosk screen (extension: {})", connector, ext);
    Ok(if ext == "relogin" && !main { Outcome::Relogin } else { Outcome::Done })
}

pub fn switch_scene(name: &str) -> Result<(), String> {
    let mut cfg = load();
    let changed = cfg.switch_scene(name).ok_or_else(|| format!("no scene named {}", name))?;
    save(&mut cfg);
    if cfg.mirror.is_some() {
        // a scene picked while mirroring ends it
        return mirror_off();
    }
    deliver(&cfg, &changed);
    log::info!("Kiosk scene {}", name);
    Ok(())
}

/// Scene `scene` shows `url` on screen `id`; when that scene is shown the screen switches at once.
pub fn set_scene_page(scene: &str, id: &str, url: &str) -> Result<(), String> {
    let mut cfg = load();
    if cfg.screen(id).is_none() {
        return Err(format!("{} is not a kiosk screen", id));
    }
    if !cfg.scenes.iter().any(|s| s.name == scene) {
        return Err(format!("no scene named {}", scene));
    }
    let now = cfg.set_scene_page(scene, id, url);
    save(&mut cfg);
    if now {
        deliver(&cfg, &[id.to_string()]);
    }
    Ok(())
}

/// Screen `id` shows `url` now (sent from a browser), with or without `sound`, until the next scene switch; `None`
/// for `url`: back to the shown scene's page.
pub fn send_page(id: &str, url: Option<&str>, sound: Option<bool>) -> Result<(), String> {
    let mut cfg = load();
    if cfg.screen(id).is_none() {
        return Err(format!("{} is not a kiosk screen", id));
    }
    if cfg.mirror.is_some() {
        return Err("The kiosk is off: the screens mirror the touchscreen now".into());
    }
    let url = url.map(String::from).unwrap_or_else(|| cfg.scene_page_of(id));
    if cfg.show_page(id, &url, sound) {
        save(&mut cfg);
        deliver(&cfg, &[id.to_string()]);
        log::info!("Kiosk screen {}: sent {}", id, url);
    }
    Ok(())
}

pub fn delete_scene(name: &str) -> bool {
    let mut cfg = load();
    let Some(changed) = cfg.delete_scene(name) else { return false };
    save(&mut cfg);
    deliver(&cfg, &changed);
    true
}

/// Make `connector` the main screen (GNOME's primary display, where apps and dialogs open). GNOME asks to keep
/// it on `ask_on`, the screen the user is at.
pub fn set_main(connector: &str, ask_on: Option<&str>) -> Result<(), String> {
    display::set_primary(connector, ask_on)
}

/// Screen `id` with or without sound, from now on.
pub fn set_sound(id: &str, on: bool) {
    let mut cfg = load();
    let Some(s) = cfg.screens.iter_mut().find(|s| s.id == id) else { return };
    s.sound = on;
    cfg.sent_sound.remove(id);
    save(&mut cfg);
    deliver(&cfg, &[id.to_string()]);
}

/// Screen `id` is heard or not, until the next scene switch.
pub fn hear(id: &str, on: bool) {
    let mut cfg = load();
    if cfg.screen(id).is_some() && cfg.sound(id) != on {
        cfg.sent_sound.insert(id.into(), on);
        save(&mut cfg); // its host sees the change
    }
}

pub fn edit_scenes(f: impl FnOnce(&mut Config) -> bool) -> bool {
    let mut cfg = load();
    f(&mut cfg) && save(&mut cfg)
}
