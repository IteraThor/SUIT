//! RPM Fusion's full VA-API video drivers. Fedora's own drivers leave out H.264 and HEVC, so Chromium decodes
//! those on the CPU (Wyse 5070: 1080p60 H.264 at 34 % CPU and 5 % dropped frames; with RPM Fusion's driver 6 % and
//! under 0.5 %, tools/wyse-perf/REPORT.md item 11).
use super::i18n::trf;
use super::util::{has_cmd, run};

/// (Fedora's package, RPM Fusion's replacement) for a PCI GPU vendor ID. Intel's driver is in rpmfusion-nonfree,
/// AMD's in rpmfusion-free. Other GPUs (NVIDIA, VMs) have nothing to swap.
pub fn driver_swap_for_vendor(vendor: &str) -> Option<(&'static str, &'static str)> {
    match vendor.trim() {
        "0x8086" => Some(("libva-intel-media-driver", "intel-media-driver")),
        "0x1002" => Some(("mesa-va-drivers", "mesa-va-drivers-freeworld")),
        _ => None,
    }
}

/// The swaps this PC's GPUs need (empty on non-Fedora systems).
fn needed_swaps() -> Vec<(&'static str, &'static str)> {
    if !has_cmd("dnf") {
        return Vec::new();
    }
    let mut v = Vec::new();
    for e in std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        // cardN only, not its connectors (card1-HDMI-A-1)
        if !name.strip_prefix("card").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
            continue;
        }
        let vendor = std::fs::read_to_string(e.path().join("device/vendor")).unwrap_or_default();
        if let Some(s) = driver_swap_for_vendor(&vendor) {
            if !v.contains(&s) {
                v.push(s);
            }
        }
    }
    v
}

fn rpm_installed(pkg: &str) -> bool {
    run(&["rpm", "-q", pkg], Some(10)).code == 0
}

/// (needed on this PC, installed). Not needed counts as done.
pub fn get_status() -> (bool, bool) {
    let swaps = needed_swaps();
    (!swaps.is_empty(), swaps.iter().all(|(_, f)| rpm_installed(f)))
}

pub fn install_video_drivers() -> (bool, String) {
    let swaps = needed_swaps();
    if swaps.is_empty() {
        return (true, "No video driver needed for this graphics chip.".into());
    }
    let fail = |r: super::util::Output| {
        log::error!("Failed installing video drivers: {}", r.stderr);
        (false, trf("Failed installing video drivers: {error}", &[("error", &r.stderr.trim())]))
    };
    if !rpm_installed("rpmfusion-free-release") || !rpm_installed("rpmfusion-nonfree-release") {
        let ver = run(&["rpm", "-E", "%fedora"], Some(10)).stdout.trim().to_string();
        let url = |kind: &str| format!("https://mirrors.rpmfusion.org/{kind}/fedora/rpmfusion-{kind}-release-{ver}.noarch.rpm");
        let (free, nonfree) = (url("free"), url("nonfree"));
        let r = run(&["sudo", "-n", "dnf", "install", "-y", &free, &nonfree], None);
        if !r.ok() {
            return fail(r);
        }
    }
    for (fedora, fusion) in swaps {
        if rpm_installed(fusion) {
            continue;
        }
        let r = if rpm_installed(fedora) {
            run(&["sudo", "-n", "dnf", "swap", "-y", fedora, fusion, "--allowerasing"], None)
        } else {
            run(&["sudo", "-n", "dnf", "install", "-y", fusion], None)
        };
        if !r.ok() {
            return fail(r);
        }
        log::info!("Video drivers: {} replaced by {}", fedora, fusion);
    }
    (true, "Video drivers installed. Restart Chromium to use them.".into())
}
