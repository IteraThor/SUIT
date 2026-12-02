//! Performance Tweaks: three changes measured on a Dell Wyse 5070 (Celeron J4105, eMMC, touch screen) and an
//! HP EliteDesk 800 G5 Mini (i5-9500, NVMe), undone exactly (study: tools/wyse-perf/REPORT.md and
//! REPORT-elitedesk.md). Offered only on those PCs for now (`tested_pc`); not yet measured on AMD, laptops etc.
//! - Chromium gets the GNOME text scaling as its own scale, so its fullscreen window is exactly the screen size
//!   and is shown directly instead of composited (touch -> screen in Chromium -38 %, scrolling GPU load -46 %).
//! - A small service holds a 100 us CPU wake-up limit, so cores stay out of C6 and deeper (wake-up 342 -> 86 us,
//!   SUIT Keyboard shell CPU per key -25 %, eMMC reads faster). It works the same in every power mode.
//! - mq-deadline instead of BFQ for eMMC and SATA disks (eMMC sequential reads +55 %, Chromium cold start -12 %).
use super::i18n::{tr, trf};
use super::kiosk::CHROMIUM_CONF_PATH;
use super::util::{run, run_with_input, sudo_write};
use std::path::Path;

pub const CPU_UNIT: &str = "/etc/systemd/system/suit-cpu-latency.service";
const CPU_UNIT_NAME: &str = "suit-cpu-latency.service";
/// The same PM QoS request as tuned's force_latency=100, kept out of tuned on purpose: with a tuned post-loaded
/// profile, tuned-ppd misses `tuned-adm profile` switches (SUIT's Power Profile) and puts its old power mode back
/// at the next boot. /dev/cpu_dma_latency reads text as hex: "64" is 100 us. Stopping the service lifts the limit.
const CPU_UNIT_TEXT: &str = "# Written by SUIT Performance Tweaks: keep CPU cores out of deep sleep (C6 and deeper).\n\
# C1/C1E (wake-up <= 10 us) stay allowed. The limit holds while this service runs.\n\
[Unit]\nDescription=SUIT: no deep CPU sleep states (faster touch response)\n\n\
[Service]\nExecStart=/bin/sh -c 'exec 3>/dev/cpu_dma_latency && printf 64 >&3 && exec sleep infinity'\n\n\
[Install]\nWantedBy=multi-user.target\n";

pub const IO_RULE: &str = "/etc/udev/rules.d/61-suit-io-scheduler.rules";
/// Same devices as Fedora's 60-block-scheduler.rules (which sets BFQ, on "add" only), so undo restores its choice.
const IO_RULE_TEXT: &str = "# Written by SUIT Performance Tweaks: mq-deadline instead of BFQ for eMMC and SATA disks\n\
ACTION==\"add|change\", SUBSYSTEM==\"block\", ENV{DEVTYPE}==\"disk\", \
KERNEL==\"mmcblk*[0-9]|msblk*[0-9]|mspblk*[0-9]|sd*[!0-9]|sr*\", ATTR{queue/scheduler}=\"mq-deadline\"\n";

pub const CHROMIUM_MARKER_START: &str = "# >>> SUIT Performance Tweaks >>>";
pub const CHROMIUM_MARKER_END: &str = "# <<< SUIT Performance Tweaks <<<";
/// Fedora's /usr/bin/chromium-browser sources chromium.conf at every start, so this follows the touch scaling.
const CHROMIUM_BLOCK_BODY: &str = "# GNOME text scaling (SUIT touch scaling) becomes Chromium's UI scale, and Chromium rounds its fullscreen\n\
# window up by a pixel (1921x1201 on 1920x1200), so GNOME composites every frame. The same scale given here\n\
# makes the window exactly the screen size: same look, shown directly.\n\
_suit_scale=$(gsettings get org.gnome.desktop.interface text-scaling-factor 2>/dev/null)\n\
case \"$_suit_scale\" in ''|1|1.0) ;; *) CHROMIUM_FLAGS+=\" --force-device-scale-factor=$_suit_scale\" ;; esac\n\
unset _suit_scale\n";

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub chromium: bool,
    pub cpu: bool,
    pub io: bool,
    /// Some part of SUIT's is on (parts that do not apply on this PC do not count)
    pub some: bool,
    /// A running Chromium started before the window size fix
    pub restart_browser: bool,
    /// The tested PC model this is, if it is one (the switch is offered only there, or once something is on)
    pub tested_pc: Option<&'static str>,
}

impl Status {
    pub fn all(&self) -> bool {
        self.chromium && self.cpu && self.io
    }
}

fn chromium_block_present() -> bool {
    std::fs::read_to_string(CHROMIUM_CONF_PATH).is_ok_and(|c| c.contains(CHROMIUM_MARKER_START))
}

/// The PC models the tweaks were measured on, by DMI product name. EliteDesk 800 (all Intel) only: the 705 is AMD.
pub fn tested_pc(product_name: &str) -> Option<&'static str> {
    if product_name.contains("Wyse 5070") {
        Some("Wyse 5070")
    } else if product_name.contains("EliteDesk 800") {
        Some("EliteDesk")
    } else {
        None
    }
}

/// Each part is done, or does not apply here (no Chromium package).
pub fn get_status() -> Status {
    let cpu = Path::new(CPU_UNIT).exists();
    let io = Path::new(IO_RULE).exists();
    Status {
        chromium: !Path::new(CHROMIUM_CONF_PATH).exists() || chromium_block_present(),
        cpu,
        io,
        some: chromium_block_present() || cpu || io,
        restart_browser: chromium_block_present() && browser_needs_restart(),
        tested_pc: tested_pc(&std::fs::read_to_string("/sys/class/dmi/id/product_name").unwrap_or_default()),
    }
}

/// `content` without the lines from `start` to `end` (markers included).
pub fn strip_marked(content: &str, start: &str, end: &str) -> String {
    let mut out = Vec::new();
    let mut skip = false;
    for l in content.lines() {
        if l.contains(start) {
            skip = true;
            continue;
        }
        if skip {
            if l.contains(end) {
                skip = false;
            }
            continue;
        }
        out.push(l);
    }
    out.join("\n").trim_end().to_string() + "\n"
}

/// The devices Fedora's 60-block-scheduler.rules gives BFQ: mmcblk*[0-9] msblk*[0-9] mspblk*[0-9] sd*[!0-9] sr*
pub fn is_bfq_default_disk(name: &str) -> bool {
    let ends_digit = name.chars().last().is_some_and(|c| c.is_ascii_digit());
    (["mmcblk", "msblk", "mspblk"].iter().any(|p| name.starts_with(p)) && ends_digit)
        || (name.starts_with("sd") && name.len() > 2 && !ends_digit)
        || name.starts_with("sr")
}

/// A running Chromium (the browser process, not its helpers) without the scale flag while scaling is on.
fn browser_needs_restart() -> bool {
    let scale = run(&["gsettings", "get", "org.gnome.desktop.interface", "text-scaling-factor"], Some(5)).stdout;
    !matches!(scale.trim(), "" | "1" | "1.0") && chromium_running(false)
}

/// A Chromium browser process runs with (`scaled`) or without the scale flag.
fn chromium_running(scaled: bool) -> bool {
    let Ok(dir) = std::fs::read_dir("/proc") else { return false };
    dir.flatten().any(|e| std::fs::read(e.path().join("cmdline")).is_ok_and(|c| chromium_scale_flag(&c) == Some(scaled)))
}

/// For /proc/PID/cmdline of a Chromium browser process (not a helper): whether it has --force-device-scale-factor.
/// Chromium rewrites its command line into one space-separated string, so this splits on spaces as well as NULs.
pub fn chromium_scale_flag(cmdline: &[u8]) -> Option<bool> {
    let cmd = String::from_utf8_lossy(cmdline).replace('\0', " ");
    let mut args = cmd.split_whitespace();
    if !args.next().is_some_and(|a| a.ends_with("/chromium-browser/chromium-browser")) {
        return None;
    }
    let args: Vec<&str> = args.collect();
    if args.iter().any(|a| a.starts_with("--type=")) {
        return None;
    }
    Some(args.iter().any(|a| a.starts_with("--force-device-scale-factor")))
}

fn set_chromium(enable: bool) -> bool {
    let Ok(content) = std::fs::read_to_string(CHROMIUM_CONF_PATH) else {
        // No Chromium package: nothing reads the file. Creating it would hide the package's own defaults later.
        return true;
    };
    let present = content.contains(CHROMIUM_MARKER_START);
    if enable == present {
        return true;
    }
    let ok = if enable {
        let block = format!("\n{}\n{}{}\n", CHROMIUM_MARKER_START, CHROMIUM_BLOCK_BODY, CHROMIUM_MARKER_END);
        run_with_input(&["sudo", "-n", "tee", "-a", CHROMIUM_CONF_PATH], &block, Some(10)).ok()
    } else {
        sudo_write(CHROMIUM_CONF_PATH, &strip_marked(&content, CHROMIUM_MARKER_START, CHROMIUM_MARKER_END))
    };
    log::info!("Chromium exact window size {}: ok={}", if enable { "on" } else { "off" }, ok);
    ok
}

fn set_cpu(enable: bool) -> bool {
    let systemctl = |args: &[&str]| run(&[&["sudo", "-n", "systemctl"], args].concat(), Some(30)).ok();
    let ok = if enable {
        sudo_write(CPU_UNIT, CPU_UNIT_TEXT)
            && systemctl(&["daemon-reload"])
            && systemctl(&["enable", CPU_UNIT_NAME])
            && systemctl(&["restart", CPU_UNIT_NAME])
    } else {
        !Path::new(CPU_UNIT).exists()
            || (systemctl(&["disable", "--now", CPU_UNIT_NAME])
                && run(&["sudo", "-n", "rm", "-f", CPU_UNIT], Some(10)).ok()
                && systemctl(&["daemon-reload"]))
    };
    log::info!("No deep CPU sleep {}: ok={}", if enable { "on" } else { "off" }, ok);
    ok
}

fn set_io(enable: bool) -> bool {
    let rule = if enable {
        sudo_write(IO_RULE, IO_RULE_TEXT)
    } else {
        run(&["sudo", "-n", "rm", "-f", IO_RULE], Some(10)).ok()
    };
    run(&["sudo", "-n", "udevadm", "control", "--reload"], Some(20));
    // now, not only from the next boot on
    let sched = if enable { "mq-deadline" } else { "bfq" };
    let mut live = true;
    for e in std::fs::read_dir("/sys/block").into_iter().flatten().flatten() {
        let p = e.path().join("queue/scheduler");
        let name = e.file_name().to_string_lossy().to_string();
        let Ok(cur) = std::fs::read_to_string(&p) else { continue };
        if is_bfq_default_disk(&name) && cur.split_whitespace().any(|s| s.trim_matches(['[', ']']) == sched) && !cur.contains(&format!("[{}]", sched)) {
            live &= sudo_write(&p.to_string_lossy(), sched);
        }
    }
    log::info!("mq-deadline I/O scheduler {}: rule ok={} live ok={}", if enable { "on" } else { "off" }, rule, live);
    rule && live
}

/// All three on or off. Returns a message for a toast.
pub fn set_performance_tweaks(enable: bool) -> (bool, String) {
    let mut failed = Vec::new();
    if !set_chromium(enable) {
        failed.push(tr("browser window size"));
    }
    if !set_cpu(enable) {
        failed.push(tr("CPU wake-up"));
    }
    if !set_io(enable) {
        failed.push(tr("disk scheduler"));
    }
    if !failed.is_empty() {
        return (false, trf("Some performance tweaks failed: {list}.", &[("list", &failed.join(", "))]));
    }
    // only where the change reaches Chromium: a browser started before it keeps its old window size
    let restart = Path::new(CHROMIUM_CONF_PATH).exists() && if enable { browser_needs_restart() } else { chromium_running(true) };
    let msg = match (enable, restart) {
        (true, true) => "Performance tweaks on. Restart the browser once for the exact window size.",
        (true, false) => "Performance tweaks on.",
        (false, true) => "Performance tweaks off. Restart the browser once to undo the window size.",
        (false, false) => "Performance tweaks off.",
    };
    (true, tr(msg))
}
