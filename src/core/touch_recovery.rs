//! Touch After Power Cuts. After a power cut some USB-C touch monitors come back with a picture but no touch:
//! the touch chip never shows up on USB until the cable is replugged. Seen on an HP EliteDesk 800 G3 DM with a
//! 16" USB-C touch monitor (2026-12): the touch USB port stayed "not attached" for the whole boot. Powering the
//! USB port off and on (that xHCI has no port power switches), turning the display off, the monitor's own power
//! command (DDC/CI) and a 10 s suspend did not bring it back. A normal power off and on did, and so did a power
//! off with the PC clock turning it back on.
//! So a small service checks at start-up, before the login screen: if the touchscreen is missing while its display
//! is attached, it powers the PC off and sets the clock to turn it on again 30 s later, at most once in a row.
//! On HP PCs it also turns off "USB Type-C Downstream Charging" in the BIOS (through the kernel's
//! firmware-attributes interface), so the USB-C ports are really unpowered while the PC is off. That is how it
//! was tested; on its own that setting does not help after a power cut.
use super::display::{get_touchscreens, touch_output};
use super::i18n::tr;
use super::util::{read_trim, run, sudo_write};
use std::path::{Path, PathBuf};

pub const SCRIPT: &str = "/usr/local/sbin/suit-touch-recovery";
pub const UNIT: &str = "/etc/systemd/system/suit-touch-recovery.service";
const UNIT_NAME: &str = "suit-touch-recovery.service";
/// Seconds the touchscreen gets to show up, and seconds until the clock turns the PC on again. Measured on the
/// HP: the touchscreen is there 2 s into the kernel, before this check starts (5 s); powering off took 3 s.
/// A wake-up that comes before the PC is off is lost, then the power button brings it back with touch.
const WAIT_S: u32 = 10;
const OFF_S: u32 = 30;

const UNIT_TEXT: &str = "# Written by SUIT Touch After Power Cuts\n\
[Unit]\nDescription=SUIT: bring touch back after a power cut\nBefore=display-manager.service\n\n\
[Service]\nType=oneshot\nExecStart=/bin/sh /usr/local/sbin/suit-touch-recovery\nTimeoutStartSec=90\n\n\
[Install]\nWantedBy=multi-user.target\n";

/// The start-up check for touchscreen `touch` ("vvvv:pppp") on display connector `connector` ("" when unknown).
pub fn script(touch: &str, connector: &str) -> String {
    format!(
        r#"#!/bin/sh
# Written by SUIT Touch After Power Cuts. After a power cut some USB-C touch monitors come back without touch until
# their power is cut once more. If the touchscreen does not show up at start-up while its display is attached,
# turn the PC off and let its clock turn it on again, at most once in a row.
TOUCH={touch}
CONNECTOR={connector}
MARK=/var/lib/suit-touch-recovery.tried

touch_present() {{
    for d in /sys/bus/usb/devices/*; do
        [ "$(cat "$d/idVendor" 2>/dev/null):$(cat "$d/idProduct" 2>/dev/null)" = "$TOUCH" ] && return 0
    done
    return 1
}}

# 0: attached, 1: not attached, 2: cannot tell yet (graphics driver not loaded) or connector unknown
display_state() {{
    [ -n "$CONNECTOR" ] || return 2
    for c in /sys/class/drm/card*-"$CONNECTOR"; do
        [ -e "$c/status" ] || continue
        for a in "$c"/drm_dp_aux*; do
            [ -e "$a" ] || continue
            # DisplayPort and USB-C: a real display answers on the AUX channel (the status can be forced on)
            [ "$(dd if="/dev/${{a##*/}}" bs=1 count=1 status=none 2>/dev/null | wc -c)" = 1 ] && return 0
            return 1
        done
        [ "$(cat "$c/status")" = connected ] && return 0
        return 1
    done
    return 2
}}

i=0
gone=0
while [ $i -lt {wait} ]; do
    touch_present && {{ rm -f "$MARK"; exit 0; }}
    # three answers in a row, so a read during link training does not count
    display_state
    if [ $? = 1 ]; then gone=$((gone + 1)); else gone=0; fi
    [ $gone -ge 3 ] && {{ echo "Display $CONNECTOR not attached: nothing to do"; exit 0; }}
    sleep 1
    i=$((i + 1))
done
# only when the display is surely there: with no touch monitor (e.g. a Wireless Screen PC) or an unknown
# connector it would power off every other start-up
display_state || {{ echo "Display ${{CONNECTOR:-unknown}} not seen attached: nothing to do"; exit 0; }}
if [ -e "$MARK" ]; then
    rm -f "$MARK"
    echo "Touchscreen $TOUCH still missing after one power off and on: leaving it"
    exit 0
fi
echo "Touchscreen $TOUCH missing while its display is attached: powering off, on again in {off} s"
: > "$MARK"
echo 0 > /sys/class/rtc/rtc0/wakealarm && echo +{off} > /sys/class/rtc/rtc0/wakealarm && systemctl --no-block poweroff
"#,
        touch = touch,
        connector = connector,
        wait = WAIT_S,
        off = OFF_S
    )
}

/// "vvvv:pppp" in hex, so it is safe in the script.
pub fn is_usb_id(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 9 && b[4] == b':' && b.iter().enumerate().all(|(i, c)| i == 4 || c.is_ascii_hexdigit())
}

/// A DRM connector name ("DP-3", "HDMI-A-1"), so it is safe in the script.
pub fn is_connector(s: &str) -> bool {
    !s.is_empty() && s.len() < 32 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

/// Touchscreens GNOME has settings for, connected or not ("vvvv:pppp").
fn known_touchscreens() -> Vec<String> {
    let out = run(&["dconf", "list", "/org/gnome/desktop/peripherals/touchscreens/"], Some(5)).stdout;
    out.lines().map(|l| l.trim_end_matches('/').to_string()).filter(|l| is_usb_id(l)).collect()
}

/// The touchscreen to watch and its display connector: a connected one first, else one GNOME knows.
fn pick() -> Option<(String, String)> {
    let id = get_touchscreens().into_iter().map(|t| t.id).find(|i| is_usb_id(i)).or_else(|| known_touchscreens().into_iter().next())?;
    let conn = touch_output(&id).and_then(|o| o.get(3).cloned()).filter(|c| is_connector(c)).unwrap_or_default();
    Some((id, conn))
}

/// None: no touchscreen known here and the service is not set up, so the switch is hidden. Otherwise whether it is on.
pub fn get_status() -> Option<bool> {
    let on = Path::new(UNIT).exists();
    (on || !get_touchscreens().is_empty() || !known_touchscreens().is_empty()).then_some(on)
}

/// Set up or remove the start-up check. Returns a message for a toast.
pub fn set_enabled(enable: bool) -> (bool, String) {
    let systemctl = |args: &[&str]| run(&[&["sudo", "-n", "systemctl"], args].concat(), Some(30)).ok();
    let ok = if enable {
        let Some((id, conn)) = pick() else { return (false, tr("No touchscreen found.")) };
        log::info!("Touch after power cuts: watching {} on {:?}", id, conn);
        // only enabled for the next start-ups: started now it could power the PC off right away
        sudo_write(SCRIPT, &script(&id, &conn)) && sudo_write(UNIT, UNIT_TEXT) && systemctl(&["daemon-reload"]) && systemctl(&["enable", UNIT_NAME])
    } else {
        !Path::new(UNIT).exists()
            || (systemctl(&["disable", UNIT_NAME])
                && run(&["sudo", "-n", "rm", "-f", UNIT, SCRIPT, "/var/lib/suit-touch-recovery.tried"], Some(10)).ok()
                && systemctl(&["daemon-reload"]))
    };
    // best effort: with a BIOS password it stays as it is
    let bios = set_usbc_charging_while_off(!enable);
    log::info!("Touch after power cuts {}: ok={} bios={:?}", if enable { "on" } else { "off" }, ok, bios);
    if !ok {
        return (false, tr("Could not set up touch after power cuts."));
    }
    (true, tr(if enable { "Touch after power cuts on." } else { "Touch after power cuts off." }))
}

/// Rewrite an installed check with the current script, keeping its touchscreen and connector. Scripts from
/// before 2026-12-13 powered off every other start-up when the connector was unknown and touch was missing.
pub fn refresh_installed() {
    let Ok(old) = std::fs::read_to_string(SCRIPT) else { return };
    let val = |k: &str| old.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").to_string();
    let (id, conn) = (val("TOUCH="), val("CONNECTOR="));
    if !is_usb_id(&id) || !(conn.is_empty() || is_connector(&conn)) {
        return;
    }
    let new = script(&id, &conn);
    if new != old {
        log::info!("Touch after power cuts: updating the start-up check ({} on {:?}): {}", id, conn, sudo_write(SCRIPT, &new));
    }
}

/// One-line state for the switch.
pub fn summarize(on: bool) -> String {
    tr(if on { "On. If touch is missing at start-up, the PC turns off and on once by itself." } else { "Off. Touch can stop working after a power cut." })
}

/// A BIOS setting that keeps USB-C ports powered while the PC is off.
/// HP: "Front USB Type-C Downstream Charging", "Rear USB Type-C Downstream Charging".
pub fn is_usbc_charging_setting(name: &str) -> bool {
    name.contains("USB Type-C Downstream Charging")
}

/// Those settings' attribute folders, on every firmware-attributes driver (HP: hp-bioscfg).
fn usbc_charging_settings() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for drv in std::fs::read_dir("/sys/class/firmware-attributes").into_iter().flatten().flatten() {
        for a in std::fs::read_dir(drv.path().join("attributes")).into_iter().flatten().flatten() {
            if is_usbc_charging_setting(&a.file_name().to_string_lossy()) && a.path().join("current_value").exists() {
                out.push(a.path());
            }
        }
    }
    out
}

/// USB-C power while the PC is off, on or off, where the BIOS lets the running system change it.
/// None: no such setting here. Applies from the next start.
fn set_usbc_charging_while_off(on: bool) -> Option<bool> {
    let s = usbc_charging_settings();
    if s.is_empty() {
        return None;
    }
    let want = if on { "Enable" } else { "Disable" };
    let mut ok = true;
    for a in &s {
        if read_trim(a.join("current_value")).as_deref() == Some(want) {
            continue;
        }
        let allowed = read_trim(a.join("possible_values")).is_some_and(|v| v.split(';').any(|p| p.trim() == want));
        let done = allowed && sudo_write(&a.join("current_value").to_string_lossy(), want);
        log::info!("BIOS {:?} -> {}: ok={}", a.file_name().unwrap_or_default(), want, done);
        ok &= done;
    }
    Some(ok)
}
