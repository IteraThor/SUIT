//! Display rotation through Mutter's DisplayConfig D-Bus API, and the touch fix: each touchscreen is tied to
//! its display in GNOME's own settings, so Mutter turns and places the touch with that display in every
//! orientation and layout, also after a rotation made in GNOME Settings.
use super::util::{fmt_strv, gsettings_set, home, parse_strv, read_json, read_trim, run, spawn, sudo_write, write_json};
use gtk::gio;
use gtk::gio::prelude::*;
use gtk::glib::{self, prelude::ToVariant, Variant};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Left by SUIT versions that turned the touch with a fixed udev calibration matrix.
const LEGACY_UDEV_RULE: &str = "/etc/udev/rules.d/99-suit-touch.rules";
fn legacy_config() -> PathBuf {
    home().join(".suit_rotation_config.json")
}
fn legacy_autostart() -> PathBuf {
    home().join(".config/autostart/suit-rotation.desktop")
}

#[derive(Debug, Clone)]
pub struct Mode {
    pub id: String,
    pub w: i32,
    pub h: i32,
    pub rate: f64,
    pub preferred: bool,
}

#[derive(Debug, Clone)]
pub struct PhysMonitor {
    pub connector: String,
    pub vendor: String,
    pub product: String,
    pub serial: String,
    /// Mutter's name for it, e.g. "Acer 24\"" (empty when it has none)
    pub display_name: String,
    pub current: Option<Mode>,
    pub modes: Vec<Mode>,
}

#[derive(Debug, Clone)]
pub struct LogicalMonitor {
    pub x: i32,
    pub y: i32,
    pub scale: f64,
    pub trans: u32,
    pub primary: bool,
    pub monitors: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct MutterState {
    pub serial: u32,
    pub monitors: Vec<PhysMonitor>,
    pub logical: Vec<LogicalMonitor>,
    /// layout positions in logical (scaled) pixels, Mutter's default on Wayland
    pub logical_layout: bool,
}

impl MutterState {
    fn current_mode(&self, name: &str) -> Option<&Mode> {
        self.monitors.iter().find(|m| m.connector == name).and_then(|m| m.current.as_ref())
    }

    /// Size of a logical monitor in layout coordinates when it has transform `trans`.
    pub fn logical_size(&self, lm: &LogicalMonitor, trans: u32) -> (i32, i32) {
        let (w, h) = lm.monitors.first().and_then(|n| self.current_mode(n)).map_or((0, 0), |m| (m.w, m.h));
        // odd transforms (90, 270 and their flipped forms) stand the display on its side
        let (w, h) = if trans % 2 == 1 { (h, w) } else { (w, h) };
        if self.logical_layout {
            ((w as f64 / lm.scale).round() as i32, (h as f64 / lm.scale).round() as i32)
        } else {
            (w, h)
        }
    }
}

fn parse_state(v: &Variant) -> Option<MutterState> {
    let serial: u32 = v.child_value(0).get()?;
    let mons = v.child_value(1);
    let mut monitors = Vec::new();
    for i in 0..mons.n_children() {
        let m = mons.child_value(i);
        let spec: (String, String, String, String) = m.child_value(0).get()?;
        let modes = m.child_value(1);
        let mut current = None;
        let mut all = Vec::new();
        for j in 0..modes.n_children() {
            let md = modes.child_value(j);
            let props = glib::VariantDict::new(Some(&md.child_value(6)));
            let mode = Mode {
                id: md.child_value(0).get()?,
                w: md.child_value(1).get()?,
                h: md.child_value(2).get()?,
                rate: md.child_value(3).get()?,
                preferred: props.contains("is-preferred"),
            };
            if props.contains("is-current") {
                current = Some(mode.clone());
            }
            all.push(mode);
        }
        let display_name = glib::VariantDict::new(Some(&m.child_value(2))).lookup::<String>("display-name").ok().flatten().unwrap_or_default();
        monitors.push(PhysMonitor { connector: spec.0, vendor: spec.1, product: spec.2, serial: spec.3, display_name, current, modes: all });
    }
    let lms = v.child_value(2);
    let mut logical = Vec::new();
    for i in 0..lms.n_children() {
        let l = lms.child_value(i);
        let pm = l.child_value(5);
        let names = (0..pm.n_children())
            .filter_map(|j| pm.child_value(j).child_value(0).get::<String>())
            .collect();
        logical.push(LogicalMonitor {
            x: l.child_value(0).get()?,
            y: l.child_value(1).get()?,
            scale: l.child_value(2).get()?,
            trans: l.child_value(3).get()?,
            primary: l.child_value(4).get()?,
            monitors: names,
        });
    }
    // layout-mode 1 = logical, 2 = physical
    let logical_layout = glib::VariantDict::new(Some(&v.child_value(3))).lookup::<u32>("layout-mode").ok().flatten() != Some(2);
    Some(MutterState { serial, monitors, logical, logical_layout })
}

fn mutter_proxy(retries: u32, delay: f64) -> Option<gio::DBusProxy> {
    for attempt in 0..retries.max(1) {
        let p = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok().and_then(|bus| {
            gio::DBusProxy::new_sync(
                &bus,
                gio::DBusProxyFlags::NONE,
                None,
                Some("org.gnome.Mutter.DisplayConfig"),
                "/org/gnome/Mutter/DisplayConfig",
                "org.gnome.Mutter.DisplayConfig",
                gio::Cancellable::NONE,
            )
            .ok()
        });
        if p.is_some() {
            return p;
        }
        if attempt + 1 < retries {
            std::thread::sleep(std::time::Duration::from_secs_f64(delay));
        }
    }
    log::debug!("Mutter DisplayConfig DBus interface unavailable");
    None
}

pub fn get_current_mutter_state(retries: u32) -> Option<MutterState> {
    for attempt in 0..retries.max(1) {
        if let Some(p) = mutter_proxy(1, 0.5) {
            match p.call_sync("GetCurrentState", None, gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE) {
                Ok(v) => return parse_state(&v),
                Err(e) => log::debug!("Error querying Mutter GetCurrentState: {}", e),
            }
        }
        if attempt + 1 < retries {
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    }
    None
}

#[derive(Debug, Clone)]
pub struct MonitorView {
    pub w: i32,
    pub h: i32,
    pub is_primary: bool,
    pub rotation: u32,
}

pub fn get_monitors() -> Vec<MonitorView> {
    let Some(st) = get_current_mutter_state(1) else { return vec![] };
    let mut out = Vec::new();
    for lm in &st.logical {
        for name in &lm.monitors {
            let (w, h) = st.current_mode(name).map_or((0, 0), |m| (m.w, m.h));
            out.push(MonitorView { w, h, is_primary: lm.primary, rotation: lm.trans });
        }
    }
    out
}

/// One logical monitor for ApplyMonitorsConfig: (x, y, scale, transform, primary, [(connector, mode id, props)]).
pub type LogicalConfig = (i32, i32, f64, u32, bool, Vec<(String, String, HashMap<String, Variant>)>);

fn apply_variant(v: &Variant) -> Result<(), glib::Error> {
    let Some(p) = mutter_proxy(1, 0.5) else { return Err(glib::Error::new(gio::IOErrorEnum::NotFound, "Mutter DisplayConfig unavailable")) };
    p.call_sync("ApplyMonitorsConfig", Some(v), gio::DBusCallFlags::NONE, 3000, gio::Cancellable::NONE).map(|_| ())
}

/// Apply a whole layout (method 1=temporary, 2=persistent).
pub fn apply_monitors_config(serial: u32, method: u32, lms: Vec<LogicalConfig>) -> bool {
    match apply_variant(&(serial, method, lms, HashMap::<String, Variant>::new()).to_variant()) {
        Ok(_) => true,
        Err(e) => {
            log::error!("Failed applying monitor layout: {}", e);
            false
        }
    }
}

/// The layout with the logical monitor holding `connector` turned to `rotation`. Displays right of or below
/// it move by its change in size, so the layout stays connected as Mutter requires.
pub fn rotated_layout(st: &MutterState, connector: &str, rotation: u32) -> Option<Vec<LogicalConfig>> {
    let i = st.logical.iter().position(|lm| lm.monitors.iter().any(|m| m == connector))?;
    let t = &st.logical[i];
    let (ow, oh) = st.logical_size(t, t.trans);
    let (nw, nh) = st.logical_size(t, rotation);
    let layout = st
        .logical
        .iter()
        .enumerate()
        .map(|(j, lm)| {
            let (mut x, mut y, mut tr) = (lm.x, lm.y, lm.trans);
            if j == i {
                tr = rotation;
            } else {
                if lm.x >= t.x + ow {
                    x += nw - ow;
                }
                if lm.y >= t.y + oh {
                    y += nh - oh;
                }
            }
            (x, y, lm.scale, tr, lm.primary, phys_of(st, lm))
        })
        .collect();
    Some(layout)
}

/// The physical monitors of a logical one, each with its current mode, for ApplyMonitorsConfig.
fn phys_of(st: &MutterState, lm: &LogicalMonitor) -> Vec<(String, String, HashMap<String, Variant>)> {
    lm.monitors.iter().map(|n| (n.clone(), st.current_mode(n).map(|m| m.id.clone()).unwrap_or_default(), HashMap::new())).collect()
}

/// The layout with `connector` as the primary display, all else unchanged.
pub fn primary_layout(st: &MutterState, connector: &str) -> Option<Vec<LogicalConfig>> {
    st.logical.iter().any(|lm| lm.monitors.iter().any(|m| m == connector)).then(|| {
        st.logical.iter().map(|lm| (lm.x, lm.y, lm.scale, lm.trans, lm.monitors.iter().any(|m| m == connector), phys_of(st, lm))).collect()
    })
}

/// Move the mouse pointer onto `connector`. GNOME opens its "Keep these display settings?" dialog on the
/// screen with the pointer, and touch does not move it: on a touch kiosk that is often a screen the user
/// cannot reach, so the change goes back after 20 s. Through a Mutter remote desktop session, the same way
/// GNOME Remote Desktop moves it.
fn point_at(st: &MutterState, connector: &str, new: &[LogicalConfig]) {
    if st.logical.len() < 2 {
        return; // one screen: the dialog is on it anyway
    }
    let Some((ax, ay)) = pointer_spot(st, connector, new) else { return };
    let r = (|| -> Result<(), glib::Error> {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?;
        let call = |svc: &str, path: &str, iface: &str, method: &str, args: Option<Variant>| {
            bus.call_sync(Some(svc), path, iface, method, args.as_ref(), None, gio::DBusCallFlags::NONE, 3000, gio::Cancellable::NONE)
        };
        let path = |v: Variant| v.child_value(0).str().unwrap_or_default().to_string();
        let (rd, sc) = ("org.gnome.Mutter.RemoteDesktop", "org.gnome.Mutter.ScreenCast");
        let (rds, scs) = (format!("{}.Session", rd), format!("{}.Session", sc));
        let session = path(call(rd, "/org/gnome/Mutter/RemoteDesktop", rd, "CreateSession", None)?);
        let id = call(rd, &session, "org.freedesktop.DBus.Properties", "Get", Some((rds.as_str(), "SessionId").to_variant()))?;
        let id = id.child_value(0).as_variant().and_then(|v| v.str().map(String::from)).unwrap_or_default();
        let res = (|| {
            let opts = HashMap::from([("remote-desktop-session-id", id.to_variant())]);
            let cast = path(call(sc, "/org/gnome/Mutter/ScreenCast", sc, "CreateSession", Some((opts,).to_variant()))?);
            let stream = path(call(sc, &cast, &scs, "RecordMonitor", Some((connector, HashMap::<String, Variant>::new()).to_variant()))?);
            call(rd, &session, &rds, "Start", None)?;
            // A fresh virtual pointer (the first session after login) gets only part of the way per move,
            // a screen boundary at a time: repeat it. Once there, a move changes nothing.
            for _ in 0..5 {
                call(rd, &session, &rds, "NotifyPointerMotionAbsolute", Some((stream.as_str(), ax, ay).to_variant()))?;
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            Ok(())
        })();
        let _ = call(rd, &session, &rds, "Stop", None);
        res
    })();
    match r {
        Ok(()) => log::info!("Moved the pointer onto {}, where GNOME will ask to keep the change", connector),
        Err(e) => log::warn!("Could not move the pointer onto {}: {}", connector, e),
    }
}

/// A spot on `connector` that stays on it in the `new` layout (same order as `st.logical`), where the screens
/// right of or below a turned one move: the middle of where it is now and where it will be. In the screen's own
/// pixels, as a Mutter remote desktop stream of it takes them.
pub fn pointer_spot(st: &MutterState, connector: &str, new: &[LogicalConfig]) -> Option<(f64, f64)> {
    let i = st.logical.iter().position(|lm| lm.monitors.iter().any(|m| m == connector))?;
    let (lm, n) = (&st.logical[i], new.get(i)?);
    let ((ow, oh), (nw, nh)) = (st.logical_size(lm, lm.trans), st.logical_size(lm, n.3));
    let mid = |o: i32, os: i32, n: i32, ns: i32| {
        let (a, b) = (o.max(n), (o + os).min(n + ns));
        f64::from(if a < b { a + b } else { o + o + os }) / 2.0 - f64::from(o) // no overlap: its middle now
    };
    let scale = if st.logical_layout { lm.scale } else { 1.0 };
    Some((mid(lm.x, ow, n.0, nw) * scale, mid(lm.y, oh, n.1, nh) * scale))
}

/// Make `connector` the primary display (top bar, dock, notifications, new windows). Persistent: GNOME Shell
/// asks to keep it on `ask_on` (the screen the user is at; None: the new primary) and goes back by itself after 20 s.
pub fn set_primary(connector: &str, ask_on: Option<&str>) -> Result<(), String> {
    let st = get_current_mutter_state(1).ok_or("Mutter DisplayConfig unavailable")?;
    let lms = primary_layout(&st, connector).ok_or_else(|| format!("{} is not an active display", connector))?;
    point_at(&st, ask_on.unwrap_or(connector), &lms);
    apply_variant(&(st.serial, 2u32, lms, HashMap::<String, Variant>::new()).to_variant()).map_err(|e| e.message().to_string())?;
    log::info!("Made {} the primary display", connector);
    Ok(())
}

/// Turn one display (0 normal, 1 right, 2 inverted, 3 left). Persistent like GNOME Settings: GNOME Shell
/// asks to keep it on `ask_on` (the screen the user is at; None: the turned one) and goes back by itself after 20 s.
pub fn rotate(connector: &str, rotation: u32, ask_on: Option<&str>) -> Result<(), String> {
    let st = get_current_mutter_state(1).ok_or("Mutter DisplayConfig unavailable")?;
    tie_lone_display(&st);
    let lms = rotated_layout(&st, connector, rotation).ok_or_else(|| format!("{} is not an active display", connector))?;
    point_at(&st, ask_on.unwrap_or(connector), &lms);
    apply_variant(&(st.serial, 2u32, lms, HashMap::<String, Variant>::new()).to_variant()).map_err(|e| {
        log::error!("Failed rotating {}: {}", connector, e);
        e.message().to_string()
    })?;
    log::info!("Rotated {} to {}", connector, rotation);
    keep_legacy_turn(connector, rotation);
    Ok(())
}

/// The old SUIT config turns its screens back at every login (see `migrate_legacy`). Once the user keeps a new
/// turn of such a screen, that is the saved way from now on: without this, every login turned it back and
/// GNOME's keep dialog held all touch input for 20 s.
fn keep_legacy_turn(connector: &str, rotation: u32) {
    let has = |c: &str| read_json(legacy_config()).is_some_and(|v| v.get(c).is_some());
    if !has(connector) {
        return;
    }
    let c = connector.to_string();
    std::thread::spawn(move || {
        // after GNOME's keep dialog went back by itself, if it was not kept
        std::thread::sleep(std::time::Duration::from_secs(25));
        let st = get_current_mutter_state(1);
        let kept = st.is_some_and(|st| st.logical.iter().any(|lm| lm.trans == rotation && lm.monitors.contains(&c)));
        let Some(mut cfg) = read_json(legacy_config()).filter(|_| kept && has(&c)) else { return };
        cfg[&c]["rotation"] = rotation.into();
        match write_json(legacy_config(), &cfg) {
            Ok(()) => log::info!("{} stays turned to {} at login now, as the user kept it", c, rotation),
            Err(e) => log::warn!("Could not save the turn of {} in the old rotation config: {}", c, e),
        }
    });
}

/// True while the old SUIT touch matrix rule is in place (its move to GNOME's mapping has not finished).
fn legacy_rule() -> bool {
    Path::new(LEGACY_UDEV_RULE).exists()
}

/// With a single display, every touchscreen GNOME has not tied yet belongs to it: tie it, so the touch turns along.
pub fn tie_lone_display(st: &MutterState) {
    if legacy_rule() {
        return; // GNOME's mapping on top of the old matrix would turn the touch twice
    }
    if let [only] = st.monitors.as_slice() {
        for t in get_touchscreens().iter().filter(|t| touch_output(&t.id).is_none()) {
            map_touchscreen(&t.id, Some(only));
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Touchscreen {
    pub name: String,
    /// "vvvv:pppp" (USB vendor:product), the key GNOME keeps the touchscreen's settings under
    pub id: String,
    /// its input device in sysfs
    pub sys: PathBuf,
}

/// Physical touchscreens (udev ID_INPUT_TOUCHSCREEN), one per vendor:product. Virtual ones are left out:
/// Sunshine's touch device for the Wireless Screen sits on no display.
pub fn get_touchscreens() -> Vec<Touchscreen> {
    let mut out: Vec<Touchscreen> = Vec::new();
    for ev in glob::glob("/sys/class/input/event*").map(|g| g.flatten().collect::<Vec<_>>()).unwrap_or_default() {
        // udev keeps the event node's properties in /run/udev/data/c<major>:<minor>
        let Some(dev) = read_trim(ev.join("dev")) else { continue };
        let props = std::fs::read_to_string(format!("/run/udev/data/c{}", dev)).unwrap_or_default();
        if !props.lines().any(|l| l == "E:ID_INPUT_TOUCHSCREEN=1") {
            continue;
        }
        let Ok(sys) = std::fs::canonicalize(ev.join("device")) else { continue };
        if sys.starts_with("/sys/devices/virtual") {
            continue;
        }
        let id = |f: &str| read_trim(sys.join("id").join(f)).unwrap_or_default();
        let t = Touchscreen { name: read_trim(sys.join("name")).unwrap_or_default(), id: format!("{}:{}", id("vendor"), id("product")), sys };
        if !out.iter().any(|o| o.id == t.id) {
            out.push(t);
        }
    }
    out
}

fn touch_path(id: &str) -> String {
    format!("/org/gnome/desktop/peripherals/touchscreens/{}/", id)
}

/// The display a touchscreen is tied to, as GNOME stores it: [vendor, product, serial, connector].
/// None while GNOME picks one by itself (often none at all: the touch then spans every screen and
/// ignores rotation).
pub fn touch_output(id: &str) -> Option<Vec<String>> {
    let v = run(&["dconf", "read", &format!("{}output", touch_path(id))], Some(5)).stdout;
    parse_strv(&v).filter(|v| v.len() >= 3 && v[..3].iter().any(|s| !s.is_empty()))
}

/// The `output` value that ties a touchscreen to `m` (the connector only tells two identical displays apart).
pub fn output_of(m: &PhysMonitor) -> Vec<String> {
    vec![m.vendor.clone(), m.product.clone(), m.serial.clone(), m.connector.clone()]
}

/// Set a touchscreen's `output`, or with None let GNOME pick again. Mutter applies it at once.
pub fn set_touch_output(id: &str, out: Option<&[String]>) -> bool {
    if out.is_some() && legacy_rule() {
        log::warn!("Not tying touchscreen {}: the old SUIT touch matrix ({}) is still in place", id, LEGACY_UDEV_RULE);
        return false;
    }
    let schema = format!("org.gnome.desktop.peripherals.touchscreen:{}", touch_path(id));
    let ok = match out {
        Some(o) => gsettings_set(&schema, "output", &fmt_strv(o)),
        None => run(&["gsettings", "reset", &schema, "output"], Some(10)).ok(),
    };
    match (ok, out) {
        (true, Some(o)) => log::info!("Tied touchscreen {} to {:?}", id, o),
        (true, None) => log::info!("Touchscreen {} back on automatic", id),
        (false, _) => log::error!("Failed setting the display of touchscreen {}", id),
    }
    ok
}

/// Tie a touchscreen to a display, or with None let GNOME pick again.
pub fn map_touchscreen(id: &str, mon: Option<&PhysMonitor>) -> bool {
    set_touch_output(id, mon.map(output_of).as_deref())
}

/// The connected display an `output` value points at. Like Mutter, the connector only decides between twins.
pub fn tied_monitor<'a>(out: &[String], mons: &'a [PhysMonitor]) -> Option<&'a PhysMonitor> {
    let hits: Vec<&PhysMonitor> = mons.iter().filter(|m| out.len() >= 3 && m.vendor == out[0] && m.product == out[1] && m.serial == out[2]).collect();
    match out.get(3) {
        Some(c) if hits.len() > 1 => hits.into_iter().find(|m| &m.connector == c),
        _ => hits.into_iter().next(),
    }
}

fn norm(s: &str) -> String {
    s.trim().to_lowercase().replace('_', " ")
}

/// Unplug and replug a USB touchscreen in software, so libinput reads its udev properties again.
fn replug_usb(t: &Touchscreen) -> bool {
    let usb = t.sys.ancestors().find(|p| p.join("idVendor").exists() && p.join("busnum").exists());
    let Some(b) = usb.and_then(|p| p.file_name()).map(|f| f.to_string_lossy().to_string()) else {
        log::info!("{} is not a USB device: the old touch matrix goes away at the next login", t.name);
        return false;
    };
    let line = format!("{}\n", b);
    if !sudo_write("/sys/bus/usb/drivers/usb/unbind", &line) {
        return false;
    }
    std::thread::sleep(std::time::Duration::from_secs(1));
    sudo_write("/sys/bus/usb/drivers/usb/bind", &line)
}

/// One screen in the old SUIT rotation config (~/.suit_rotation_config.json).
#[derive(Debug, Clone, PartialEq)]
pub struct LegacyScreen {
    pub connector: String,
    /// Mutter transform the old SUIT turned it to at every login
    pub rotation: u32,
    /// the touchscreen's name, empty for none
    pub touch: String,
}

/// The old config: {"<connector>": {"rotation": 1 | "right", "touch_device": "<name>" | "None"}}.
pub fn legacy_screens(cfg: &serde_json::Value) -> Vec<LegacyScreen> {
    let rotation = |v: &serde_json::Value| -> u32 {
        let r = match v {
            serde_json::Value::String(s) => match s.trim().to_lowercase().as_str() {
                "normal" => 0,
                "right" => 1,
                "inverted" => 2,
                "left" => 3,
                other => other.parse().unwrap_or(0),
            },
            v => v.as_i64().unwrap_or(0),
        };
        r.clamp(0, 3) as u32
    };
    cfg.as_object()
        .map(|o| {
            o.iter()
                .map(|(c, s)| {
                    let t = s["touch_device"].as_str().unwrap_or("").trim();
                    LegacyScreen { connector: c.clone(), rotation: rotation(&s["rotation"]), touch: if t.eq_ignore_ascii_case("none") { String::new() } else { t.into() } }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What moving an old setup to GNOME's mapping does.
#[derive(Debug, Default, PartialEq)]
pub struct LegacyPlan {
    /// (touchscreen id, connector): tie these touchscreens (GNOME has none for them yet)
    pub ties: Vec<(String, String)>,
    /// touchscreen ids to replug once the rule is gone, so libinput forgets the matrix
    pub replug: Vec<String>,
    /// (connector, rotation): screens no longer turned the way the old SUIT kept them at login
    pub turns: Vec<(String, u32)>,
    /// a saved touchscreen is unplugged: keep the old setup (it still works for it) and try again later
    pub wait: bool,
}

/// Plan the move from what is connected: `trans` is a connected screen's turn, `touches` the touchscreens as
/// (id, name, already tied by GNOME).
pub fn plan_legacy(old: &[LegacyScreen], trans: &dyn Fn(&str) -> Option<u32>, touches: &[(String, String, bool)]) -> LegacyPlan {
    let mut p = LegacyPlan::default();
    for s in old {
        let cur = trans(&s.connector);
        if cur.is_some_and(|c| c != s.rotation) {
            p.turns.push((s.connector.clone(), s.rotation));
        }
        let name = norm(&s.touch);
        if name.is_empty() {
            continue;
        }
        let found = touches.iter().find(|(_, n, _)| {
            let n = norm(n);
            !n.is_empty() && (name.contains(&n) || n.contains(&name))
        });
        let Some((id, _, tied)) = found else {
            p.wait = true;
            continue;
        };
        if !p.replug.contains(id) {
            p.replug.push(id.clone());
        }
        // with its screen unplugged there is nothing to tie it to: GNOME picks, as for any new touchscreen
        if !tied && cur.is_some() && !p.ties.iter().any(|t| &t.0 == id) {
            p.ties.push((id.clone(), s.connector.clone()));
        }
    }
    p
}

/// Older SUIT versions turned the touch with a fixed udev calibration matrix and turned the screens again at
/// every login (~/.config/autostart/suit-rotation.desktop runs `suit display --apply-boot`, which now lands
/// here). Mutter adds its display mapping on top of such a matrix, so the matrix goes first: drop the rule
/// and replug the touchscreens so libinput forgets it, then tie them to their screens in GNOME. While GNOME
/// no longer turns a screen the saved way, the config and the login entry stay, and at login (`at_login`,
/// as the old SUIT did) the screen is turned back; GNOME asks to keep it. Returns false while something is left.
pub fn migrate_legacy(at_login: bool) -> bool {
    // SUIT_NO_HEAL=1: a test run next to an installed SUIT leaves its setup alone
    if std::env::var_os("SUIT_NO_HEAL").is_some() {
        return true;
    }
    let rule = legacy_rule();
    let files: Vec<PathBuf> = [legacy_config(), legacy_autostart()].into_iter().filter(|p| p.exists()).collect();
    if !rule && files.is_empty() {
        return true;
    }
    let Some(st) = get_current_mutter_state(15) else { return false };
    let old = legacy_screens(&read_json(legacy_config()).unwrap_or_default());
    let touches = get_touchscreens();
    let found: Vec<(String, String, bool)> = touches.iter().map(|t| (t.id.clone(), t.name.clone(), touch_output(&t.id).is_some())).collect();
    let trans = |c: &str| st.logical.iter().find(|lm| lm.monitors.iter().any(|m| m == c)).map(|lm| lm.trans);
    let plan = plan_legacy(&old, &trans, &found);
    // first, like the old login did (and before any touchscreen replug, so the display change is done)
    for (c, r) in plan.turns.iter().filter(|_| at_login) {
        log::info!("{} is no longer turned the way the old SUIT kept it at login: turning it back", c);
        if let Err(e) = rotate(c, *r, None) {
            log::warn!("Could not turn {} back: {}", c, e);
        }
    }
    if plan.wait && rule {
        log::info!("A touchscreen from the old SUIT touch setup is not connected: keeping that setup until it is");
        return false;
    }
    if rule {
        let ok = |a: &[&str]| run(a, Some(20)).ok();
        if !(ok(&["sudo", "-n", "rm", "-f", LEGACY_UDEV_RULE]) && ok(&["sudo", "-n", "udevadm", "control", "--reload-rules"])) {
            log::warn!("Could not remove {}, trying again later", LEGACY_UDEV_RULE);
            return false;
        }
        // the udev database drops the matrix now; libinput reads it only when a device appears
        ok(&["sudo", "-n", "udevadm", "trigger", "--action=change", "--subsystem-match=input"]);
        for t in touches.iter().filter(|t| plan.replug.contains(&t.id)) {
            replug_usb(t);
        }
    }
    for (id, c) in &plan.ties {
        if let Some(m) = st.monitors.iter().find(|m| &m.connector == c) {
            map_touchscreen(id, Some(m));
        }
    }
    if !plan.turns.is_empty() {
        log::info!("Keeping the old rotation config until GNOME keeps every screen turned the saved way");
        return false;
    }
    for p in files {
        let _ = std::fs::remove_file(&p);
    }
    log::info!("Moved the old SUIT touch rotation to GNOME's touchscreen mapping");
    true
}

pub fn open_display_settings() -> bool {
    spawn(&["gnome-control-center", "display"])
}
