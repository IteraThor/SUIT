use super::util::{run, sudo_write};
use std::path::{Path, PathBuf};

pub const DEFAULT_GDM_CONFIG: &str = "/etc/gdm/custom.conf";
pub const PERFORMANCE_PROFILE: &str = "throughput-performance";

/// Intel GPUs rest at their lowest clock and speed up too late for a touch screen's short bursts of
/// work (a tap, an animation). Measured on a Celeron J4105: a floor at the top clock took 38 % off the
/// GPU time of typing on the SUIT Keyboard and 20-28 % off the app grid's. They still sleep when idle.
pub const GPU_CLOCK_RULE: &str = "/etc/udev/rules.d/90-suit-gpu-clock.rules";
const GPU_CLOCK_RULE_TEXT: &str = "# SUIT Power Profile: Intel GPUs work at their top clock (they still sleep when idle)\n\
ACTION==\"add\", SUBSYSTEM==\"drm\", KERNEL==\"card[0-9]*\", ATTR{gt_RP0_freq_mhz}==\"?*\", \
ATTR{gt_min_freq_mhz}=\"%s{gt_RP0_freq_mhz}\"\n";

#[derive(Debug, Clone, Default)]
pub struct Step1Status {
    pub profile_ok: bool,
    pub power_ok: bool,
    pub autologin_ok: bool,
}

pub fn set_screen_blanking(disable_blanking: bool) -> bool {
    set_power_and_sleep(disable_blanking)
}

/// The profile tuned last switched to (`tuned-adm active` says the same, but starts Python: 0.3 s on a slow PC).
pub fn is_performance_profile_active(profile: &str) -> bool {
    std::fs::read_to_string("/etc/tuned/active_profile").is_ok_and(|p| p.split_whitespace().any(|w| w == profile))
}

/// (lowest clock file, top clock) of each Intel GPU
fn intel_gpus() -> Vec<(PathBuf, u32)> {
    let Ok(dir) = std::fs::read_dir("/sys/class/drm") else { return Vec::new() };
    dir.flatten()
        .filter_map(|e| {
            let top = std::fs::read_to_string(e.path().join("gt_RP0_freq_mhz")).ok()?.trim().parse().ok()?;
            Some((e.path().join("gt_min_freq_mhz"), top))
        })
        .collect()
}

/// No Intel GPU, or each one works at its top clock now and after the next boot.
pub fn is_gpu_clock_floor_set() -> bool {
    let gpus = intel_gpus();
    gpus.is_empty()
        || (Path::new(GPU_CLOCK_RULE).exists()
            && gpus.iter().all(|(min, top)| {
                std::fs::read_to_string(min).is_ok_and(|v| v.trim().parse::<u32>().is_ok_and(|v| v >= *top))
            }))
}

pub fn set_gpu_clock_floor() -> bool {
    let gpus = intel_gpus();
    if gpus.is_empty() {
        return true;
    }
    if !sudo_write(GPU_CLOCK_RULE, GPU_CLOCK_RULE_TEXT) {
        log::error!("Failed writing {}", GPU_CLOCK_RULE);
        return false;
    }
    // now, not only from the next boot on
    let ok = gpus.iter().all(|(min, top)| sudo_write(&min.to_string_lossy(), &top.to_string()));
    log::info!("GPU clock floor at the top clock: ok={}", ok);
    ok
}

/// The Power Profile: tuned's performance profile and the GPU's clock floor.
pub fn apply_performance_profile() -> (bool, String) {
    let tuned = set_performance_profile(PERFORMANCE_PROFILE);
    let gpu = set_gpu_clock_floor();
    let ok = tuned && gpu;
    (ok, if ok { "Power profile set to performance." } else { "Failed to set power profile." }.into())
}

pub fn set_performance_profile(profile: &str) -> bool {
    let r = run(&["sudo", "-n", "tuned-adm", "profile", profile], Some(60));
    if r.ok() {
        log::info!("Set tuned-adm profile to {}", profile);
        true
    } else {
        log::error!("Failed setting tuned-adm profile to {}: {}", profile, r.stderr.trim());
        false
    }
}

fn gget(schema: &str, key: &str) -> String {
    run(&["gsettings", "get", schema, key], Some(5)).stdout
}

pub fn is_power_and_sleep_optimized() -> bool {
    let idle = gget("org.gnome.desktop.session", "idle-delay");
    if !(idle.contains("uint32 0") || idle.trim() == "0") {
        return false;
    }
    if !gget("org.gnome.settings-daemon.plugins.power", "idle-dim").to_lowercase().contains("false") {
        return false;
    }
    gget("org.gnome.settings-daemon.plugins.power", "sleep-inactive-ac-type")
        .to_lowercase()
        .contains("nothing")
}

pub fn set_power_and_sleep(disable_sleep: bool) -> bool {
    let p = "org.gnome.settings-daemon.plugins.power";
    let sets: Vec<(&str, &str, &str)> = if disable_sleep {
        vec![
            ("org.gnome.desktop.session", "idle-delay", "0"),
            (p, "idle-dim", "false"),
            (p, "sleep-inactive-ac-type", "'nothing'"),
            (p, "sleep-inactive-battery-type", "'nothing'"),
            (p, "power-button-action", "'interactive'"),
        ]
    } else {
        vec![
            ("org.gnome.desktop.session", "idle-delay", "900"),
            (p, "idle-dim", "true"),
            (p, "sleep-inactive-ac-type", "'suspend'"),
            (p, "sleep-inactive-battery-type", "'suspend'"),
        ]
    };
    for (s, k, v) in sets {
        let r = run(&["gsettings", "set", s, k, v], Some(10));
        if !r.ok() {
            log::error!("Failed configuring power and sleep settings: {} {} -> {}", s, k, r.stderr.trim());
            return false;
        }
    }
    if disable_sleep {
        run(&["sudo", "-n", "rm", "-f", "/etc/systemd/logind.conf.d/99-suit-power.conf"], Some(10));
    }
    log::info!("Configured power and sleep settings: disable_sleep={}", disable_sleep);
    true
}

pub fn generate_gdm_config(config_path: &Path, enabled: bool, user: &str) -> String {
    let content = std::fs::read_to_string(config_path).unwrap_or_else(|_| "[daemon]\n".into());
    let mut lines: Vec<String> = content
        .lines()
        .filter(|l| {
            let t = l.trim();
            !t.starts_with("AutomaticLoginEnable=") && !t.starts_with("AutomaticLogin=")
        })
        .map(String::from)
        .collect();
    let insert: Vec<String> = if enabled {
        vec!["AutomaticLoginEnable=True".into(), format!("AutomaticLogin={}", user)]
    } else {
        vec!["AutomaticLoginEnable=False".into()]
    };
    if let Some(idx) = lines.iter().position(|l| l.trim() == "[daemon]") {
        for (i, l) in insert.into_iter().enumerate() {
            lines.insert(idx + 1 + i, l);
        }
    } else {
        let mut new = vec!["[daemon]".to_string()];
        new.extend(insert);
        new.push(String::new());
        new.extend(lines);
        lines = new;
    }
    lines.join("\n") + "\n"
}

pub fn get_step1_status(user: &str) -> Step1Status {
    let profile_ok = is_performance_profile_active(PERFORMANCE_PROFILE) && is_gpu_clock_floor_set();
    let power_ok = is_power_and_sleep_optimized();
    let (enabled, active_user) = is_auto_login_enabled(None);
    let autologin_ok = enabled && (user.is_empty() || active_user == user);
    Step1Status {
        profile_ok,
        power_ok,
        autologin_ok,
    }
}

pub fn set_auto_login(enabled: bool, user: &str, config_path: Option<&Path>) -> bool {
    let target = config_path.unwrap_or(Path::new(DEFAULT_GDM_CONFIG));
    let content = generate_gdm_config(target, enabled, user);
    if super::util::sudo_write(&target.to_string_lossy(), &content) {
        log::info!("Updated GDM auto-login to enabled={} for user {}", enabled, user);
        true
    } else {
        log::error!("Failed configuring GDM auto-login");
        false
    }
}

pub fn is_auto_login_enabled(config_path: Option<&Path>) -> (bool, String) {
    let target = config_path.unwrap_or(Path::new(DEFAULT_GDM_CONFIG));
    let Ok(content) = std::fs::read_to_string(target) else { return (false, String::new()) };
    let en = regex::Regex::new(r"AutomaticLoginEnable\s*=\s*(True|true|1)").unwrap();
    let us = regex::Regex::new(r"AutomaticLogin\s*=\s*(\S+)").unwrap();
    let user = us.captures(&content).map(|c| c[1].trim().to_string()).unwrap_or_default();
    (en.is_match(&content), user)
}
