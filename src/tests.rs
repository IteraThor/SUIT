//! Unit tests for the pure helpers ported from Python.
use crate::core::{autodarts, desktop, performance, power, util, wireless_screen as ws};
use crate::core::hbvcal::{autocal, models, oneclick, profiles, settings::{self, Settings}, tune};

#[test]
fn fmt_named_and_specs() {
    assert_eq!(util::fmt("{a} of {b}", &[("a", &1), ("b", &"x")]), "1 of x");
    assert_eq!(util::fmt("{seconds:.1f} s", &[("seconds", &"3.2")]), "3.2 s");
    assert_eq!(util::fmt("{missing}", &[]), "{missing}");
}

#[test]
fn big_input_does_not_block() {
    // `cat` echoes its input like `tee` does: 1 MB is far more than a pipe buffer
    let big = "x".repeat(1 << 20);
    let r = util::run_with_input(&["cat"], &big, Some(10));
    assert!(r.ok() && !r.timed_out);
    assert_eq!(r.stdout.len(), big.len());
}

#[test]
fn strv_roundtrip() {
    let v = util::parse_strv("['a.desktop', 'b.desktop']").unwrap();
    assert_eq!(v, vec!["a.desktop", "b.desktop"]);
    assert_eq!(util::parse_strv("@as []").unwrap(), Vec::<String>::new());
    assert_eq!(util::fmt_strv(&v), "['a.desktop', 'b.desktop']");
    assert!(util::parse_strv("uint32 0").is_none());
}

#[test]
fn analog_gain_codes() {
    assert_eq!(autocal::analog_code(1.0), 0x00);
    assert_eq!(autocal::analog_code(2.0), 0x10);
    assert_eq!(autocal::analog_code(4.0), 0x30);
    assert!((autocal::analog_gain(0x10) - 2.0).abs() < 1e-9);
    assert!((autocal::analog_gain(0x38) - 6.0).abs() < 1e-9);
}

#[test]
fn q_levels() {
    let l = models::OV2710.build("07/28/26").unwrap().q_levels;
    assert_eq!(settings::q_above(l, 5, 1), 6);
    assert_eq!(settings::q_above(l, 8, 2), 16);
    assert_eq!(settings::q_above(l, 22, 1), 22);
    let o = models::OV9732.build("02/26/25").unwrap().q_levels;
    assert_eq!(settings::q_above(o, 8, 1), 9);
    assert_eq!(settings::q_above(o, 20, 2), 20);
    assert!(oneclick::strong_compression(l, 16) && !oneclick::strong_compression(l, 11));
    assert!(oneclick::strong_compression(o, 16) && !oneclick::strong_compression(o, 14));
    assert_eq!(settings::q_class(1280), "mid");
    assert_eq!(settings::q_class(1920), "large");
    assert_eq!(settings::q_class(1440), "large");
    assert_eq!(settings::q_class(640), "small");
}

#[test]
fn settings_json_roundtrip() {
    let mut s = Settings::default();
    s.uvc.insert("gain".into(), 53);
    s.mjpeg_q = Some(8);
    s.sensor.insert(0x350B, 0);
    let j = s.to_json();
    assert_eq!(j["sensor"]["0x350B"], 0);
    assert_eq!(Settings::from_json(&j), s);
    assert_eq!(s.label(), "gain=53 Q=8 s350B=0x00");
}

#[test]
fn camera_models() {
    assert_eq!(models::by_usb_id("0bdc:2710").map(|m| m.key), Some("ov2710"));
    assert_eq!(models::by_usb_id("0bdc:8088").map(|m| m.key), Some("ov9732"));
    assert!(models::by_usb_id("046d:0825").is_none());
    // IMX179: standard mode (no verified build), line time per sensor mode, UVC gain 1x at 40
    assert_eq!(models::by_usb_id("1e45:8025").map(|m| m.key), Some("imx179"));
    assert!(!models::IMX179.hidden_capable());
    assert!((models::IMX179.exposure_unit(1080) * 1e6 - 17.92).abs() < 0.01);
    assert!((models::IMX179.exposure_unit(720) * 1e6 - 21.56).abs() < 0.01);
    assert_eq!(models::OV9732.exposure_unit(720), 6.25e-6);
    let b = models::OV2710.build("07/28/26").unwrap();
    assert_eq!(b.q_slots.iter().find(|(c, _, _)| *c == settings::q_class(1280)).map(|(_, a, s)| (*a, *s)), Some((0xC095, 22)));
    assert_eq!(models::OV2710.build("02/15/25").unwrap().frame_limit(720), Some(215.0));
    assert_eq!(models::OV2710.build("02/15/25").unwrap().frame_limit(600), Some(215.0));
    assert_eq!(b.frame_limit(720), None);
    let o = models::OV9732.build("02/26/25").unwrap();
    assert!(o.q_slots.iter().all(|(_, a, s)| *a == 0xD104 && *s == 0x14) && o.lock_flag.is_none());
    assert_eq!((o.q_committed, o.q_range.0, *o.q_levels.last().unwrap()), (Some(0xD102), 4, 0x14));
    assert_eq!(o.frame_limit(480), Some(175.0));
    assert!(models::OV9732.build("01/01/24").is_none());
    // F2655HD: Q byte per width class, 30 fps exposure limit, only its verified firmware
    assert_eq!(models::by_usb_id("0bdc:0011").map(|m| m.key), Some("f2655hd"));
    let f = models::F2655HD.build("12/21/26").unwrap();
    let slot = |w| f.q_slots.iter().find(|(c, _, _)| *c == settings::q_class(w)).map(|(_, a, s)| (*a, *s));
    assert_eq!((slot(1920), slot(1280), slot(640)), (Some((0xD6ED, 36)), Some((0xD8FC, 30)), Some((0xD793, 20))));
    assert!(models::F2655HD.build("11/21/26").is_none());
    assert_eq!(models::F2655HD.exp_units(0.98 / 30.0), 2206);
    assert_eq!(models::OV9732.exp_units(0.01), 1600);
    assert_eq!(models::OV2710.exp_units(0.01), 200);
}

#[test]
fn profile_made_for_other_camera() {
    let new = serde_json::json!({"usb_id": "0bdc:2710", "serial": "HB20250300001"});
    assert!(!profiles::saved_for_other(&new, Some("0bdc:2710"), Some("x")));
    assert!(profiles::saved_for_other(&new, Some("0bdc:8088"), Some("HB20250300001")));
    // older profiles have only the serial (shared by every camera of an HBV model)
    let old = serde_json::json!({"serial": "HB20250300001"});
    assert!(profiles::saved_for_other(&old, Some("0bdc:8088"), Some("HB202400001")));
    assert!(!profiles::saved_for_other(&old, Some("0bdc:2710"), Some("HB20250300001")));
    assert!(!profiles::saved_for_other(&serde_json::json!({}), Some("0bdc:8088"), Some("HB202400001")));
    assert!(profiles::preset_entry_fits(&serde_json::json!({"uvc": {}}), None, None));
}

#[test]
fn resolution_choices() {
    let c = [(1280, 720), (848, 480), (800, 600), (640, 480)];
    assert_eq!(oneclick::default_size(&c, (800, 600)), Some((800, 600)));
    assert_eq!(oneclick::default_size(&c, (1280, 960)), Some((1280, 720)));
    assert_eq!(oneclick::default_size(&[], (1280, 960)), None);
    assert_eq!(oneclick::next_lower(&c, (1280, 720)), Some((848, 480)));
    assert_eq!(oneclick::next_lower(&c, (640, 480)), None);
    assert_eq!(oneclick::size_label((1280, 720)), "1280x720");
}

#[test]
fn port_keys() {
    assert_eq!(profiles::port_key("/dev/v4l/by-path/pci-0000:00:14.0-usb-0:1:1.0-video-index0"), "pci-0000:00:14.0-usb-0:1:1.0");
    assert_eq!(autocal::port_no("/dev/v4l/by-path/pci-0000:00:14.0-usb-0:2:1.0-video-index0"), "2");
}

#[test]
fn toml_sections() {
    let c = "[cam]\nwidth = 1\n\n[motion]\nx = 2\n";
    let r = autodarts::replace_section(c, "cam", "[cam]\nwidth = 9", false);
    assert!(r.contains("[cam]\nwidth = 9\n\n[motion]\nx = 2"), "{}", r);
    let r = autodarts::replace_section("a = 1", "auth", "[auth]\nk = 1", true);
    assert!(r.starts_with("[auth]\nk = 1\n\na = 1"));
    let r = autodarts::replace_section("[x]\n", "upstream", "[upstream]\nk = 1", false);
    assert!(r.ends_with("[upstream]\nk = 1\n"));
}

#[test]
fn gdm_config() {
    let dir = std::env::temp_dir().join(format!("suit-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("custom.conf");
    std::fs::write(&p, "[daemon]\nAutomaticLoginEnable=False\nWaylandEnable=true\n").unwrap();
    let out = power::generate_gdm_config(&p, true, "pi");
    assert_eq!(out, "[daemon]\nAutomaticLoginEnable=True\nAutomaticLogin=pi\nWaylandEnable=true\n");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn camera_device_path() {
    assert_eq!(autodarts::parse_cam_device("3"), "/dev/video3");
}

#[test]
fn german_table_loads() {
    // read-only: set_language would write the user's real ~/.config/suit/settings.json
    let de: std::collections::HashMap<String, String> = serde_json::from_str(include_str!("../data/i18n_de.json")).unwrap();
    assert_eq!(de["Later"], "Später");
    assert!(de.len() > 1000);
}

fn block_sum(b: &[u8]) -> u8 {
    b.iter().fold(0u8, |a, x| a.wrapping_add(*x))
}

#[test]
fn edid_matches_spike_timing() {
    let e = ws::build_edid(1920, 1200, 60);
    assert_eq!(&e[0..8], &[0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0]);
    assert_eq!(block_sum(&e[..128]), 0);
    assert_eq!(block_sum(&e[128..]), 0);
    assert_eq!(e[126], 1);
    // CVT-RB 1920x1200@59.95, byte for byte the timing that worked on the test PC
    assert_eq!(&e[54..66], &[0x28, 0x3c, 0x80, 0xa0, 0x70, 0xb0, 0x23, 0x40, 0x30, 0x20, 0x36, 0x00]);
    assert_eq!(e[71], 0x1a);
    assert_eq!(&e[38..42], &[0xd1, 0xc0, 0x81, 0xc0]);
    // VDB, HDMI VSDB (max TMDS 300 MHz), VCDB; DTDs would start at byte 18
    assert_eq!(&e[128..146], &[0x02, 0x03, 0x12, 0x80, 0x42, 16, 4, 0x67, 0x03, 0x0c, 0x00, 0x10, 0x00, 0x00, 60, 0xe2, 0x00, 0x4a]);
    assert!(e[146..255].iter().all(|b| *b == 0));
    assert_eq!(&e[95..106], b"SUIT Screen");
}

#[test]
fn edid_other_sizes() {
    for (w, h, r) in [(2048u32, 1536u32, 60u32), (2560, 1600, 120), (2360, 1640, 60)] {
        let e = ws::build_edid(w, h, r);
        assert_eq!(block_sum(&e[..128]), 0);
        assert_eq!(block_sum(&e[128..]), 0);
        let d = &e[54..72];
        assert_eq!(d[2] as u32 | ((d[4] as u32 >> 4) << 8), w);
        assert_eq!(d[5] as u32 | ((d[7] as u32 >> 4) << 8), h);
        let clock_mhz = (d[0] as u32 | (d[1] as u32) << 8) as f64 / 100.0;
        let total = ((w + 160) * (h + (d[6] as u32 | ((d[7] as u32 & 0xf) << 8)))) as f64;
        assert!((clock_mhz * 1e6 / total - r as f64).abs() < 0.5, "{}x{}@{} -> {} MHz", w, h, r, clock_mhz);
    }
}

#[test]
fn edid_cmdline_parse() {
    let spike = "BOOT_IMAGE=(hd0,gpt2)/vmlinuz ro rhgb quiet drm.edid_firmware=HDMI-A-3:edid/virtual-hdmi3.bin video=HDMI-A-3:e";
    assert_eq!(ws::parse_edid_arg(spike), Some(("HDMI-A-3".into(), "edid/virtual-hdmi3.bin".into())));
    assert_eq!(ws::parse_edid_arg("ro drm.edid_firmware=DP-2:edid/a.bin,HDMI-A-1:edid/b.bin"), Some(("DP-2".into(), "edid/a.bin".into())));
    assert_eq!(ws::parse_edid_arg("ro rhgb quiet"), None);
}

#[test]
fn connector_suggestion() {
    let c = |n: &str, on: bool| ws::Connector { name: n.into(), connected: on };
    let pc = ["DP-1", "DP-2", "DP-3", "HDMI-A-1", "HDMI-A-2", "HDMI-A-3"].map(|n| c(n, n == "HDMI-A-2"));
    assert_eq!(ws::suggest_connector(&pc, &[]).as_deref(), Some("HDMI-A-3"));
    assert_eq!(ws::suggest_connector(&pc, &["HDMI-A-3".into()]).as_deref(), Some("HDMI-A-1"));
    let dp = [c("eDP-1", true), c("DP-1", false), c("DP-2", false)];
    assert_eq!(ws::suggest_connector(&dp, &[]).as_deref(), Some("DP-2"));
    assert_eq!(ws::suggest_connector(&[c("eDP-1", false), c("HDMI-A-1", true)], &[]), None);
}

#[test]
fn blank_cursor_bytes() {
    let c = ws::blank_xcursor();
    assert_eq!(c.len(), 68);
    assert_eq!(&c[0..4], b"Xcur");
    let w = |i: usize| u32::from_le_bytes(c[i..i + 4].try_into().unwrap());
    assert_eq!((w(4), w(8), w(12)), (16, 0x10000, 1));
    assert_eq!((w(16), w(20), w(24)), (0xfffd0002, 24, 28));
    assert_eq!((w(28), w(32), w(36), w(40)), (36, 0xfffd0002, 24, 1));
    assert_eq!((w(44), w(48)), (1, 1));
    assert_eq!((w(52), w(56), w(60), w(64)), (0, 0, 0, 0)); // hotspot, delay and the one pixel, fully transparent
}

#[test]
fn cursor_prep_in_apps_json() {
    let mut apps = serde_json::json!({"apps": [{"name": "Desktop", "image-path": "desktop.png", "prep-cmd": [{"do": "a", "undo": "b"}]}, {"name": "Steam"}]});
    let cmd = Some(("sh /h/.config/suit/wireless-cursor.sh hide", "sh /h/.config/suit/wireless-cursor.sh show"));
    ws::set_cursor_prep(&mut apps, cmd);
    ws::set_cursor_prep(&mut apps, cmd);
    let prep = apps["apps"][0]["prep-cmd"].as_array().unwrap();
    assert_eq!(prep.len(), 2);
    assert_eq!(prep[0]["do"], "a");
    assert_eq!(prep[1]["undo"], "sh /h/.config/suit/wireless-cursor.sh show");
    ws::set_cursor_prep(&mut apps, None);
    assert_eq!(apps["apps"][0]["prep-cmd"].as_array().unwrap().len(), 1);
    assert_eq!(apps["apps"][1], serde_json::json!({"name": "Steam"}));
    let mut fresh = serde_json::json!({});
    ws::set_cursor_prep(&mut fresh, cmd);
    assert_eq!(fresh["apps"][0]["name"], "Desktop");
    ws::set_cursor_prep(&mut fresh, None);
    assert!(fresh["apps"][0].get("prep-cmd").is_none());
}

#[test]
fn resolution_text() {
    assert_eq!(ws::parse_resolution("1920x1200"), Some((1920, 1200)));
    assert_eq!(ws::parse_resolution(" 2360 X 1640 "), Some((2360, 1640)));
    assert_eq!(ws::parse_resolution("2048×1536"), Some((2048, 1536)));
    assert_eq!(ws::parse_resolution("320x240"), None);
    assert_eq!(ws::parse_resolution("1920"), None);
    assert_eq!(ws::parse_resolution("axb"), None);
}

#[test]
fn friendly_pc_name() {
    use crate::core::wireless_screen::friendly_name;
    assert_eq!(friendly_name("board2"), "board2");
    assert_eq!(friendly_name("dartpc.fritz.box"), "dartpc");
    assert_eq!(friendly_name("p200300Cd7f0EcCA8Af1c699b77Fbc2A6.dip0.t-ipconnect.de"), "SUIT");
}

#[test]
fn forced_connector_wins() {
    let c = |n: &str, on: bool| ws::Connector { name: n.into(), connected: on };
    // test PC: hand-made virtual screen on HDMI-A-3 (connected), real monitors use HDMI-A-2
    let pc = ["DP-1", "HDMI-A-1", "HDMI-A-2", "HDMI-A-3"].map(|n| c(n, n == "HDMI-A-3"));
    let spike = "ro rhgb quiet drm.edid_firmware=HDMI-A-3:edid/virtual-hdmi3.bin video=HDMI-A-3:e";
    assert_eq!(ws::choose_connector(spike, &pc, &[]).as_deref(), Some("HDMI-A-3"));
    assert_eq!(ws::choose_connector("ro video=DP-1:1920x1200@60e", &pc, &[]).as_deref(), Some("DP-1"));
    assert_eq!(ws::choose_connector("ro drm.edid_firmware=DP-1:edid/x.bin", &pc, &[]).as_deref(), Some("DP-1"));
    // not forcing a port: the normal suggestion (connected HDMI-A-3 skipped)
    assert_eq!(ws::choose_connector("ro rhgb quiet video=efifb:off", &pc, &[]).as_deref(), Some("HDMI-A-2"));
    assert_eq!(ws::choose_connector("ro", &pc, &["HDMI-A-2".into()]).as_deref(), Some("HDMI-A-1"));
}

#[test]
fn hdmi_size_fit() {
    let clock_mhz = |w: u32, h: u32, r: u32| {
        let d = &ws::build_edid(w, h, r)[54..72];
        (d[0] as u32 | (d[1] as u32) << 8) as f64 / 100.0
    };
    assert_eq!(ws::fit_size(2160, 1620, 60, true), (2160, 1620)); // 231.75 MHz fits
    assert_eq!(ws::fit_size(2732, 2048, 60, false), (2732, 2048)); // DP: no limit
    for (w, h, r) in [(2732u32, 2048u32, 60u32), (2560, 1600, 60), (1920, 1200, 120), (2360, 1640, 60)] {
        let (fw, fh) = ws::fit_size(w, h, r, true);
        assert!(clock_mhz(fw, fh, r) <= 297.0, "{}x{}@{} -> {}x{}", w, h, r, fw, fh);
        assert!(clock_mhz(fw + 8, (fw + 8) * h / w, r) > 297.0 || fw == w, "{}x{} is not the largest", fw, fh);
        assert!(fw % 8 == 0 && fh % 2 == 0);
        assert!(((fw * h) as f64 / w as f64 - fh as f64).abs() <= 1.0, "aspect {}x{} vs {}x{}", fw, fh, w, h);
    }
    assert_eq!(ws::size_on_port(2732, 2048, 60, "DP-1"), (2732, 2048));
}

#[test]
fn size_change_needs_restart() {
    let old = ws::build_edid(1920, 1200, 60);
    let new = ws::build_edid(2160, 1620, 60);
    assert!(!ws::edid_outdated(&old, &old));
    assert!(ws::edid_outdated(&old, &new));
    assert!(!ws::edid_outdated(&[], &new)); // not running yet: the plain "set up, not active" case
    let s = |active, edid_changed| ws::Status { configured: Some("HDMI-A-2".into()), active, edid_changed, ..Default::default() };
    assert!(s(false, false).reboot_pending());
    assert!(s(true, true).reboot_pending());
    assert!(!s(true, false).reboot_pending());
    assert!(!ws::Status { active: true, edid_changed: true, ..Default::default() }.reboot_pending());
}

#[test]
fn sunshine_conf_merge() {
    let old = "# Written by SUIT Wireless Screen\ncapture = kms\nsunshine_name = old\nencoder = software\nmax_bitrate = 1\n";
    let set = ws::sunshine_settings("autodarts", "192.168.2.110", false);
    let new = ws::merge_conf(old, &set);
    assert!(new.contains("encoder = software"), "user lines stay");
    assert!(new.contains("sunshine_name = autodarts") && !new.contains("sunshine_name = old"));
    assert!(new.contains("max_bitrate = 15000") && !new.contains("max_bitrate = 1\n"));
    for k in ["capture = kms", "sw_tune = zerolatency", "upnp = disabled", "origin_web_ui_allowed = pc", "csrf_allowed_origins = https://192.168.2.110:47990"] {
        assert!(new.contains(k), "{}", k);
    }
    assert_eq!(new.matches("# Written by SUIT").count(), 1);
    // idempotent
    assert_eq!(ws::merge_conf(&new, &set), new);
    assert_eq!(ws::bitrate(true), 35000);
}

#[test]
fn pairing_and_log_parsing() {
    let v: serde_json::Value = serde_json::from_str(r#"{"pairings":[{"id":"a1","name":"Old","address":"x"},{"id":"b2","name":" iPad ","address":"y"}]}"#).unwrap();
    assert_eq!(ws::pending_pairing(&v), Some(("b2".into(), "iPad".into())));
    assert_eq!(ws::pending_pairing(&serde_json::json!({"pairings": []})), None);
    assert_eq!(ws::pending_pairing(&serde_json::Value::Null), None);
    use ws::PairOutcome::*;
    assert_eq!(ws::pair_outcome(Some(true), true), Paired);
    assert_eq!(ws::pair_outcome(Some(true), false), TimedOut);
    assert_eq!(ws::pair_outcome(Some(false), false), WrongPin);
    assert_eq!(ws::pair_outcome(None, false), NoAnswer);

    let log = "[2026-11-18 20:00:00]: Debug: mode -- 2160x1620x60\n[..]: Info: CLIENT CONNECTED\n[..]: Info: CLIENT DISCONNECTED\n";
    assert!(!ws::streaming(log));
    assert!(ws::streaming(&format!("{}[..]: Info: CLIENT CONNECTED\n", log)));
    assert!(!ws::streaming(""));
    assert_eq!(ws::client_mode(log), Some((2160, 1620, 60)));
    assert_eq!(ws::client_mode("GET /launch?uniqueid=0&mode=2388x1668x120&additionalStates=1"), Some((2388, 1668, 120)));
    assert_eq!(ws::client_mode("mode -- 0x0x0"), None);
    assert_eq!(ws::default_dev("default via 192.168.2.1 dev wlp2s0 proto dhcp metric 600\n"), Some("wlp2s0".into()));
    assert_eq!(ws::default_dev(""), None);
}

#[test]
fn rescue_entry_and_watcher_unit() {
    let info = "index=0\nkernel=\"/boot/vmlinuz-6.17.1-300.fc45.x86_64\"\nargs=\"ro rhgb drm.edid_firmware=HDMI-A-3:edid/suit-virtual.bin video=HDMI-A-3:e\"\nindex=1\nkernel=\"/boot/vmlinuz-0-rescue-abc\"\nargs=\"ro rhgb drm.edid_firmware=HDMI-A-3:edid/suit-virtual.bin video=HDMI-A-3:e\"\n";
    assert_eq!(ws::rescue_kernels(info), vec!["/boot/vmlinuz-0-rescue-abc".to_string()]);
    assert!(ws::rescue_kernels("index=0\nkernel=\"/boot/vmlinuz-6\"\n").is_empty());
    let u = ws::watcher_unit("/home/a/suit", "/home/a/SUIT");
    assert!(u.contains("ExecStart=/home/a/suit wireless-screen --watch"));
    assert!(u.contains("Restart=on-failure") && u.contains("WantedBy=graphical-session.target"));
}

#[test]
fn layout_and_offers() {
    use crate::core::display::LogicalMonitor;
    let lm = |m: &[&str]| LogicalMonitor { x: 0, y: 0, scale: 1.0, trans: 0, primary: true, monitors: m.iter().map(|s| s.to_string()).collect() };
    assert_eq!(ws::layout_of(&[lm(&["HDMI-A-1", "HDMI-A-3"])], "HDMI-A-3"), Some(ws::Layout::Mirror));
    assert_eq!(ws::layout_of(&[lm(&["HDMI-A-3"])], "HDMI-A-3"), Some(ws::Layout::TabletOnly));
    assert_eq!(ws::layout_of(&[lm(&["HDMI-A-1"]), lm(&["HDMI-A-3"])], "HDMI-A-3"), Some(ws::Layout::Extend));
    assert_eq!(ws::layout_of(&[lm(&["HDMI-A-1"])], "HDMI-A-3"), None);

    let cfg = ws::Config { connector: "HDMI-A-3".into(), ..ws::Config::default() };
    let mut s = ws::Status { config: cfg, port: Some("HDMI-A-3".into()), online: Some(true), ..ws::Status::default() };
    assert_eq!(s.preflight_error(), None);
    s.online = Some(false);
    assert!(s.preflight_error().is_some());
    s.online = Some(true);
    s.port = None;
    assert!(s.preflight_error().is_some(), "no free port");
    // the tablet asks for its own size: offered as it fits the HDMI port, not when it is the size already
    s.client_mode = Some((2732, 2048, 60));
    assert_eq!(s.tablet_offer(), Some(ws::fit_size(2732, 2048, 60, true)));
    s.client_mode = Some((1920, 1200, 60));
    assert_eq!(s.tablet_offer(), None);
    for (_, w, h) in ws::PRESETS {
        let (fw, fh) = ws::fit_size(w, h, 60, true);
        assert!((fw, fh) == (w, h) || (fw < w && fh < h && fw % 8 == 0 && fh % 2 == 0), "{}x{}", w, h);
    }
}

#[test]
fn mutter_connector_names() {
    use crate::core::wireless_screen::mutter_name;
    assert_eq!(mutter_name("HDMI-A-2"), "HDMI-2");
    assert_eq!(mutter_name("DVI-D-1"), "DVI-1");
    assert_eq!(mutter_name("DP-3"), "DP-3");
    assert_eq!(mutter_name("eDP-1"), "eDP-1");
}

#[test]
fn greeter_layout_puts_real_monitor_first() {
    use crate::core::display::{Mode, PhysMonitor};
    use crate::core::wireless_screen::{greeter_layout, Config};
    let mode = Mode { id: "m".into(), w: 1920, h: 1200, rate: 59.95, preferred: true };
    let mon = PhysMonitor { connector: "HDMI-3".into(), vendor: "RTK".into(), product: "ANMITE".into(), serial: "0x1".into(), display_name: String::new(), current: Some(mode.clone()), modes: vec![mode] };
    let cfg = Config { width: 2160, height: 1620, connector: "HDMI-A-2".into(), ..Config::default() };
    let x = greeter_layout(&cfg, &[&mon]).unwrap();
    assert!(x.find("<connector>HDMI-3").unwrap() < x.find("<connector>HDMI-2").unwrap());
    assert_eq!(x.matches("<primary>yes</primary>").count(), 1);
    assert!(x.contains("<x>1920</x>") && x.contains("<rate>59.959</rate>"), "{}", x);
    assert!(greeter_layout(&cfg, &[]).is_none());
}

fn test_monitor(c: &str, product: &str, w: i32, h: i32) -> crate::core::display::PhysMonitor {
    let mode = crate::core::display::Mode { id: format!("{}x{}", w, h), w, h, rate: 60.0, preferred: true };
    crate::core::display::PhysMonitor { connector: c.into(), vendor: "V".into(), product: product.into(), serial: "1".into(), display_name: String::new(), current: Some(mode.clone()), modes: vec![mode] }
}

#[test]
fn rotation_keeps_layout_connected() {
    use crate::core::display::{rotated_layout, LogicalConfig, LogicalMonitor, MutterState};
    let lm = |c: &str, x, y, trans| LogicalMonitor { x, y, scale: 1.0, trans, primary: c == "A", monitors: vec![c.into()] };
    let pos = |l: Vec<LogicalConfig>| l.iter().map(|l| (l.0, l.1, l.3)).collect::<Vec<_>>();
    // A 1920x1080 left of B 1280x800
    let st = MutterState { serial: 1, monitors: vec![test_monitor("A", "A", 1920, 1080), test_monitor("B", "B", 1280, 800)], logical: vec![lm("A", 0, 0, 0), lm("B", 1920, 0, 0)], logical_layout: true };
    assert_eq!(pos(rotated_layout(&st, "A", 1).unwrap()), vec![(0, 0, 1), (1080, 0, 0)]);
    assert_eq!(pos(rotated_layout(&st, "B", 3).unwrap()), vec![(0, 0, 0), (1920, 0, 3)]);
    assert_eq!(pos(rotated_layout(&st, "A", 2).unwrap()), vec![(0, 0, 2), (1920, 0, 0)]);
    // back from portrait
    let st2 = MutterState { logical: vec![lm("A", 0, 0, 1), lm("B", 1080, 0, 0)], ..st.clone() };
    assert_eq!(pos(rotated_layout(&st2, "A", 0).unwrap()), vec![(0, 0, 0), (1920, 0, 0)]);
    // stacked, A at scale 2 (960x540 logical) above B
    let st3 = MutterState { logical: vec![LogicalMonitor { scale: 2.0, ..lm("A", 0, 0, 0) }, lm("B", 0, 540, 0)], ..st.clone() };
    assert_eq!(pos(rotated_layout(&st3, "A", 3).unwrap()), vec![(0, 0, 3), (0, 960, 0)]);
    // physical layout mode ignores the scale
    let st4 = MutterState { logical_layout: false, logical: vec![LogicalMonitor { scale: 2.0, ..lm("A", 0, 0, 0) }, lm("B", 0, 1080, 0)], ..st.clone() };
    assert_eq!(pos(rotated_layout(&st4, "A", 3).unwrap()), vec![(0, 0, 3), (0, 1920, 0)]);
    assert!(rotated_layout(&st, "C", 1).is_none());
}

#[test]
fn keep_dialog_pointer_stays_on_the_users_screen() {
    use crate::core::display::{pointer_spot, primary_layout, rotated_layout, LogicalMonitor, MutterState};
    let lm = |c: &str, x, y| LogicalMonitor { x, y, scale: 1.0, trans: 0, primary: c == "A", monitors: vec![c.into()] };
    // A 1920x1080 left of B 1280x800
    let st = MutterState { serial: 1, monitors: vec![test_monitor("A", "A", 1920, 1080), test_monitor("B", "B", 1280, 800)], logical: vec![lm("A", 0, 0), lm("B", 1920, 0)], logical_layout: true };
    let turned = rotated_layout(&st, "A", 1).unwrap();
    // the turned screen keeps its corner: the middle of its part in both turns
    assert_eq!(pointer_spot(&st, "A", &turned), Some((540.0, 540.0)));
    // B moves left to 1080: a spot on B both now (1920..3200) and after (1080..2360)
    assert_eq!(pointer_spot(&st, "B", &turned), Some((220.0, 400.0)));
    // nothing moves: the middle
    assert_eq!(pointer_spot(&st, "B", &primary_layout(&st, "B").unwrap()), Some((640.0, 400.0)));
    // a scale 2 screen takes its own pixels
    let st2 = MutterState { logical: vec![LogicalMonitor { scale: 2.0, ..lm("A", 0, 0) }, lm("B", 0, 540)], ..st.clone() };
    assert_eq!(pointer_spot(&st2, "A", &rotated_layout(&st2, "A", 3).unwrap()), Some((540.0, 540.0)));
    assert_eq!(pointer_spot(&st, "C", &turned), None);
}

#[test]
fn touchscreen_follows_its_display() {
    use crate::core::display::{output_of, tied_monitor};
    let mons = vec![test_monitor("DP-1", "ANMITE", 1920, 1200), test_monitor("HDMI-1", "Other", 1920, 1080)];
    let out = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(output_of(&mons[0]), out(&["V", "ANMITE", "1", "DP-1"]));
    assert_eq!(tied_monitor(&out(&["V", "Other", "1"]), &mons).unwrap().connector, "HDMI-1");
    // the connector does not matter for a single match (the display moved to another port) ...
    assert_eq!(tied_monitor(&out(&["V", "ANMITE", "1", "DP-9"]), &mons).unwrap().connector, "DP-1");
    assert!(tied_monitor(&out(&["V", "Gone", "1"]), &mons).is_none());
    // ... it tells two identical displays apart
    let twins = vec![test_monitor("DP-1", "Same", 1920, 1080), test_monitor("DP-2", "Same", 1920, 1080)];
    assert_eq!(tied_monitor(&out(&["V", "Same", "1", "DP-2"]), &twins).unwrap().connector, "DP-2");
    assert_eq!(tied_monitor(&out(&["V", "Same", "1"]), &twins).unwrap().connector, "DP-1");
}


#[test]
fn kiosk_screen_ids_and_pages() {
    use crate::core::kiosk_screens::{normalize_url, page_label, screen_id, slug};
    assert_eq!(slug("HKC OVERSEAS LIMITED 27\""), "hkc-overseas-limited-27");
    assert_eq!(screen_id(&test_monitor("HDMI-2", "27E3", 1920, 1080)), "v-27e3-1");
    let mut named = test_monitor("HDMI-2", "E2711F", 1920, 1080);
    named.display_name = "HKC OVERSEAS LIMITED 27\"".into();
    assert_eq!(crate::core::kiosk_screens::short_name(&named), "HKC 27\"");
    named.display_name = "Shenzhen Co., Ltd. 16\"".into();
    assert_eq!(crate::core::kiosk_screens::short_name(&named), "Shenzhen 16\"");
    named.display_name = String::new();
    assert_eq!(crate::core::kiosk_screens::short_name(&named), "E2711F");
    // without a serial, the port tells twins apart
    let mut m = test_monitor("DP-1", "TV", 1920, 1080);
    m.serial = "0x00000000".into();
    assert_eq!(screen_id(&m), "v-tv-dp-1");
    assert_eq!(normalize_url("play.autodarts.com"), "https://play.autodarts.com");
    assert_eq!(normalize_url("autoglow.local:8080"), "http://autoglow.local:8080");
    assert_eq!(normalize_url("192.168.2.5/board"), "http://192.168.2.5/board");
    assert_eq!(normalize_url("  "), crate::core::kiosk_screens::DEFAULT_URL);
    assert_eq!(normalize_url("https://x.org/a"), "https://x.org/a");
    assert_eq!(page_label("https://play.autodarts.com/boards/1"), "Play Autodarts");
    let follow = crate::core::kiosk_screens::board_follow_url(" 11179e9c-be45-4c61-957e-b5f11ee70a5f ").unwrap();
    assert_eq!(follow, "https://play.autodarts.com/boards/11179e9c-be45-4c61-957e-b5f11ee70a5f/follow");
    assert_eq!(page_label(&follow), "AD Follow Board");
    assert!(crate::core::kiosk_screens::board_follow_url("").is_none());
    assert!(crate::core::kiosk_screens::board_follow_url("x/../y").is_none());
    assert_eq!(page_label("http://autoglow.local:8080/"), "AutoGlow");
    assert_eq!(page_label("http://localhost:8080/"), "AutoGlow");
    assert_eq!(page_label(crate::core::kiosk_screens::AUTOGLOW_STUDIO_URL), "AG Studio");
    assert_eq!(page_label(crate::core::kiosk_screens::AUTOGLOW_DASHBOARD_URL), "AG Dashboard");
    assert_eq!(page_label(crate::core::kiosk_screens::AUTOGLOW_CLUB_URL), "AG Club Stats");
    assert_eq!(page_label(crate::core::kiosk_screens::AUTOGLOW_CLUB_FOLLOW_URL), "AG Club Stats + Board");
    let tv = crate::core::kiosk_screens::board_follow_tv_url("11179e9c-be45-4c61-957e-b5f11ee70a5f").unwrap();
    assert_eq!(tv, "https://play.autodarts.com/boards/11179e9c-be45-4c61-957e-b5f11ee70a5f/follow?agtv=1");
    assert_eq!(page_label(&tv), "AD Follow Board (TV)");
    assert_eq!(page_label("https://www.youtube.com/watch?v=1"), "youtube.com");
}

#[test]
fn kiosk_screen_of_browser_command_line() {
    use crate::core::kiosk_screens::screen_of_cmdline;
    // Chromium rewrites its process title: one string, arguments separated by spaces
    let main = "/usr/lib64/chromium-browser/chromium-browser --kiosk --user-data-dir=/home/u/.local/share/suit/kiosk-screens/v-tv-1 --mute-audio https://play.autodarts.com/";
    assert_eq!(screen_of_cmdline(main).as_deref(), Some("v-tv-1"));
    // NUL-separated as read from /proc, joined by `cmdline()` into spaces
    assert_eq!(screen_of_cmdline(&main.replace(' ', "\0").replace('\0', " ")).as_deref(), Some("v-tv-1"));
    assert_eq!(screen_of_cmdline("chromium --user-data-dir=/home/u/.local/share/suit/kiosk-screens/v-tv-1/ --kiosk").as_deref(), Some("v-tv-1"));
    // the touchscreen's own kiosk and other browsers are no kiosk screens
    assert_eq!(screen_of_cmdline("chromium --kiosk https://play.autodarts.com/"), None);
    assert_eq!(screen_of_cmdline("chromium --user-data-dir=/home/u/.config/chromium --load-extension=/x/suit/kiosk-screens/v-tv-1"), None);
    // the sign-in browser is an ordinary window
    assert_eq!(screen_of_cmdline("chromium --no-first-run --user-data-dir=/home/u/.local/share/suit/kiosk-signin --new-window https://play.autodarts.com/"), None);
}

#[test]
fn kiosk_scenes() {
    use crate::core::kiosk_screens::{Config, Screen, DEFAULT_URL, FIRST_SCENE};
    let scr = |id: &str, c: &str| Screen { id: id.into(), connector: c.into(), ..Default::default() };
    let mut cfg = Config::default();
    // the first kiosk screen starts the scene "Autodarts"
    cfg.add_screen(scr("tv1", "HDMI-1"));
    assert_eq!(cfg.scene, FIRST_SCENE);
    assert_eq!(cfg.page("tv1"), DEFAULT_URL);
    // a new scene starts as a copy of the one shown now, and is not shown yet
    assert!(cfg.add_scene("Match"));
    assert!(!cfg.add_scene("Match") && !cfg.add_scene("  "));
    assert_eq!(cfg.scene, FIRST_SCENE);
    assert_eq!(cfg.scenes[1].pages.get("tv1").map(|s| s.as_str()), Some(DEFAULT_URL));
    // a later screen shows Autodarts in every scene
    cfg.add_screen(scr("tv2", "HDMI-2"));
    assert!(cfg.scenes.iter().all(|s| s.pages.get("tv2").map(|s| s.as_str()) == Some(DEFAULT_URL)));
    // editing a scene not shown only stores it; editing the shown one switches the screen now
    assert!(!cfg.set_scene_page("Match", "tv2", "stream.example.com"));
    assert_eq!(cfg.page("tv2"), DEFAULT_URL);
    assert_eq!(cfg.recent[0], "https://stream.example.com");
    assert!(cfg.set_scene_page(FIRST_SCENE, "tv1", "autoglow.local:8080"));
    assert_eq!(cfg.page("tv1"), "http://autoglow.local:8080");
    assert!(!cfg.set_scene_page(FIRST_SCENE, "tv1", "http://autoglow.local:8080"));
    assert!(!cfg.set_scene_page(FIRST_SCENE, "nope", "x.com"));
    // switching changes only the screens whose page differs
    assert_eq!(cfg.switch_scene("Match").unwrap(), vec!["tv1".to_string(), "tv2".to_string()]);
    assert_eq!(cfg.page("tv2"), "https://stream.example.com");
    assert!(cfg.switch_scene("Nope").is_none());
    assert!(cfg.rename_scene("Match", "Game"));
    assert_eq!(cfg.scene, "Game");
    assert!(!cfg.rename_scene("Game", FIRST_SCENE));
    // deleting the shown scene shows the first one left; the last scene stays
    assert_eq!(cfg.delete_scene("Game").unwrap(), vec!["tv1".to_string(), "tv2".to_string()]);
    assert_eq!(cfg.scene, FIRST_SCENE);
    assert!(cfg.delete_scene(FIRST_SCENE).is_none());
    // a screen back to desktop leaves the scenes, which stay for the others
    cfg.remove_screen("tv2");
    assert!(cfg.scenes.iter().all(|s| !s.pages.contains_key("tv2")));
    assert!(cfg.current.get("tv2").is_none());
    cfg.remove_screen("tv1");
    cfg.add_screen(scr("tv3", "HDMI-3"));
    assert_eq!(cfg.scenes.len(), 1);
    assert_eq!(cfg.scene, FIRST_SCENE);
    assert_eq!(cfg.page("tv3"), DEFAULT_URL);
    // a page sent from a browser shows outside the scenes, until the next scene switch
    assert!(cfg.show_page("tv3", "https://www.youtube.com/watch?v=abc", None));
    assert_eq!(cfg.page("tv3"), "https://www.youtube.com/watch?v=abc");
    assert_eq!(cfg.scene_page_of("tv3"), DEFAULT_URL);
    assert!(!cfg.show_page("tv3", "https://www.youtube.com/watch?v=abc", None));
    assert!(!cfg.show_page("nope", "x.com", None));
    assert_eq!(cfg.switch_scene(FIRST_SCENE).unwrap(), vec!["tv3".to_string()]);
    assert_eq!(cfg.page("tv3"), DEFAULT_URL);
    // with or without sound, whatever the screen is set to, also until the next scene switch
    assert!(cfg.show_page("tv3", "https://www.youtube.com/watch?v=abc", Some(true)));
    assert!(cfg.sound("tv3"));
    assert!(cfg.show_page("tv3", "https://www.youtube.com/watch?v=abc", Some(false)));
    assert!(!cfg.sound("tv3"));
    assert!(cfg.show_page("tv3", DEFAULT_URL, Some(true)));
    assert_eq!(cfg.switch_scene(FIRST_SCENE).unwrap(), vec!["tv3".to_string()]);
    assert!(!cfg.sound("tv3"));
    assert!(cfg.show_page("tv3", DEFAULT_URL, Some(true)));
    assert!(cfg.set_scene_page(FIRST_SCENE, "tv3", DEFAULT_URL));
    assert!(!cfg.sound("tv3"));
    // only its video, from where it was in the browser; kept in scenes and suggestions it starts from the beginning
    let video = "https://www.youtube.com/watch?v=abc#suit-video=754,3600";
    assert!(cfg.show_page("tv3", video, None));
    assert_eq!(cfg.page("tv3"), video);
    assert_eq!(cfg.recent[0], "https://www.youtube.com/watch?v=abc#suit-video");
    assert!(cfg.add_scene("Video"));
    assert_eq!(cfg.scenes[1].pages.get("tv3").map(|s| s.as_str()), Some("https://www.youtube.com/watch?v=abc#suit-video"));
}

#[test]
fn kiosk_video_pages() {
    use crate::core::kiosk_screens::{browser_url, normalize_url, page_label, split_video};
    let yt = "https://www.youtube.com/watch?v=1&t=50s#suit-video";
    assert_eq!(browser_url(&format!("{}=754,3600", yt)), "https://www.youtube.com/watch?v=1&t=754s#suit-video=754,3600");
    assert_eq!(browser_url(yt), yt);
    assert_eq!(browser_url("https://x.com/a#suit-video=5,60"), "https://x.com/a#suit-video=5,60");
    assert_eq!(split_video("https://x.com/a#t=1#suit-video=5,60"), ("https://x.com/a#t=1", true));
    assert_eq!(split_video("https://x.com/a#t=1"), ("https://x.com/a#t=1", false));
    assert_eq!(normalize_url("https://x.com/a#suit-video"), "https://x.com/a#suit-video");
    assert_eq!(page_label("https://www.youtube.com/watch?v=1#suit-video=5,60"), "youtube.com (video)");
}

#[test]
fn kiosk_addon_release() {
    use crate::core::adblock::chromium_build;
    let mut r = serde_json::json!({"tag_name": "2026.1223.54", "assets": [
        {"name": "uBOLite_2026.1223.54.edge.zip", "digest": "sha256:aa", "browser_download_url": "https://x/edge.zip"},
        {"name": "uBOLite_2026.1223.54.chromium.zip", "digest": "sha256:bb", "browser_download_url": "https://x/chromium.zip"},
    ]});
    let build = |version: &str| Some((version.into(), "https://x/chromium.zip".into(), "bb".into()));
    assert_eq!(chromium_build(&r, ".chromium.zip"), build("2026.1223.54"));
    assert_eq!(chromium_build(&r, ".firefox.zip"), None);
    r["tag_name"] = "v1.1.9".into();
    assert_eq!(chromium_build(&r, ".chromium.zip"), build("1.1.9"));
    // the version names a folder
    for tag in ["../x", "v", ""] {
        r["tag_name"] = tag.into();
        assert_eq!(chromium_build(&r, ".chromium.zip"), None);
    }
}

#[test]
fn kiosk_login_copies_once_without_caches() {
    use crate::core::kiosk_screens::copy_login;
    let root = std::env::temp_dir().join(format!("suit-login-test-{}", std::process::id()));
    let (from, to) = (root.join("signin"), root.join("screen"));
    let _ = std::fs::remove_dir_all(&root);
    // nothing signed in yet: nothing copied
    assert!(!copy_login(&from, &to));
    // the service workers stay behind: their registrations would come without the scripts
    for (p, text) in [("Default/Cookies", "c"), ("Default/Local Storage/leveldb/000003.log", "ls"), ("Default/Cache/Cache_Data/x", "big"), ("Default/Service Worker/Database/CURRENT", "sw"), ("Local State", "{}")] {
        let f = from.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, text).unwrap();
    }
    std::fs::create_dir_all(to.join("Default")).unwrap();
    std::fs::write(to.join("Default/Cookies"), "old").unwrap();
    std::fs::write(to.join("Default/stale"), "x").unwrap();
    assert!(copy_login(&from, &to));
    assert_eq!(std::fs::read_to_string(to.join("Default/Cookies")).unwrap(), "c");
    assert!(to.join("Default/Local Storage/leveldb/000003.log").exists() && to.join("Local State").exists());
    assert!(!to.join("Default/Cache").exists() && !to.join("Default/Service Worker").exists());
    assert!(!to.join("Default/stale").exists());
    // once per sign-in
    assert!(!copy_login(&from, &to));
    // an extension added in the sign-in browser reaches the screens too
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::create_dir_all(from.join("Default/Extensions/abc")).unwrap();
    assert!(copy_login(&from, &to));
    assert!(to.join("Default/Extensions/abc").exists());
    assert!(!copy_login(&from, &to));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn kiosk_screens_follow_their_display_and_primary_is_main() {
    use crate::core::display::{LogicalMonitor, MutterState};
    use crate::core::kiosk_screens::{pick_master, screen_id, Config, Screen};
    let tv = test_monitor("HDMI-1", "TV", 1920, 1080);
    let mut cfg = Config::default();
    cfg.add_screen(Screen { id: screen_id(&tv), connector: "HDMI-1".into(), ..Default::default() });
    // the TV moved to another port
    let moved = test_monitor("DP-2", "TV", 1920, 1080);
    assert!(cfg.resolve(&[test_monitor("DP-1", "Touch", 1280, 800), moved]));
    assert_eq!(cfg.screens[0].connector, "DP-2");
    assert!(!cfg.resolve(&[test_monitor("DP-2", "TV", 1920, 1080)]));
    let lm = |c: &str, x, primary| LogicalMonitor { x, y: 0, scale: 1.0, trans: 0, primary, monitors: vec![c.into()] };
    let st = MutterState { serial: 1, monitors: vec![], logical: vec![lm("DP-1", 0, false), lm("DP-2", 1280, true)], logical_layout: true };
    // the primary display is the main screen, even with the touchscreen tied to another one
    assert_eq!(pick_master(&st, &["DP-1".into()]).as_deref(), Some("DP-2"));
    let none = MutterState { logical: vec![lm("DP-1", 0, false), lm("DP-2", 1280, false)], ..st.clone() };
    assert_eq!(pick_master(&none, &["DP-2".into()]).as_deref(), Some("DP-2"));
    assert_eq!(pick_master(&none, &[]).as_deref(), Some("DP-1"));
    assert_eq!(pick_master(&st, &["HDMI-9".into()]).as_deref(), Some("DP-2"));
    assert_eq!(pick_master(&st, &[]).as_deref(), Some("DP-2"));
}

#[test]
fn kiosk_mirror_uses_a_shared_size_and_goes_back() {
    use crate::core::display::{LogicalMonitor, Mode, MutterState, PhysMonitor};
    use crate::core::kiosk_screens::{is_mirrored, mirror_layout, restore_layout, saved_layout};
    let mode = |w: i32, h: i32, rate: f64, cur: bool| Mode { id: format!("{}x{}@{:.3}", w, h, rate), w, h, rate, preferred: cur };
    let mon = |c: &str, modes: Vec<Mode>| PhysMonitor { connector: c.into(), vendor: "V".into(), product: c.into(), serial: String::new(), display_name: String::new(), current: modes.iter().find(|m| m.preferred).cloned(), modes };
    // .211: a 16:10 touchscreen and a TV without 1920x1200
    let touch = mon("DP-2", vec![mode(1920, 1200, 59.95, true), mode(1920, 1080, 60.0, false), mode(1680, 1050, 60.0, false)]);
    let tv = mon("HDMI-1", vec![mode(1920, 1080, 50.0, false), mode(1920, 1080, 60.0, true), mode(1680, 1050, 60.0, false)]);
    let lm = |c: &str, x, primary| LogicalMonitor { x, y: 0, scale: 1.0, trans: 0, primary, monitors: vec![c.into()] };
    let st = MutterState { serial: 3, monitors: vec![tv.clone(), touch.clone()], logical: vec![lm("DP-2", 0, true), lm("HDMI-1", 1920, false)], logical_layout: true };
    assert!(!is_mirrored(&st));
    let m = mirror_layout(&st, "DP-2").unwrap();
    assert_eq!(m.len(), 1);
    let (x, y, scale, _, primary, phys) = &m[0];
    assert_eq!((*x, *y, *scale, *primary), (0, 0, 1.0, true));
    // the main screen first, both at the largest shared size, the TV keeps its 60 Hz mode
    let ids: Vec<(&str, &str)> = phys.iter().map(|(c, id, _)| (c.as_str(), id.as_str())).collect();
    assert_eq!(ids, vec![("DP-2", "1920x1080@60.000"), ("HDMI-1", "1920x1080@60.000")]);
    // a shared size the main screen has now keeps its scale and turn
    let turned = MutterState { logical: vec![LogicalMonitor { scale: 1.25, trans: 1, ..lm("DP-2", 0, true) }, lm("HDMI-1", 1200, false)], monitors: vec![touch.clone(), mon("HDMI-1", vec![mode(1920, 1200, 60.0, true)])], ..st.clone() };
    let m = mirror_layout(&turned, "DP-2").unwrap();
    assert_eq!((m[0].2, m[0].3), (1.25, 1));
    // nothing to mirror, no shared size
    let alone = MutterState { logical: vec![lm("DP-2", 0, true)], ..st.clone() };
    assert!(mirror_layout(&alone, "DP-2").is_err());
    let odd = MutterState { monitors: vec![touch.clone(), mon("HDMI-1", vec![mode(3840, 2160, 60.0, true)])], ..st.clone() };
    assert!(mirror_layout(&odd, "DP-2").is_err());

    // back: the saved layout as it was
    let saved = saved_layout(&st);
    let back = restore_layout(&saved, &st);
    let back: Vec<(i32, bool, &str, &str)> = back.iter().map(|l| (l.0, l.4, l.5[0].0.as_str(), l.5[0].1.as_str())).collect();
    assert_eq!(back, vec![(0, true, "DP-2", "1920x1200@59.950"), (1920, false, "HDMI-1", "1920x1080@60.000")]);
    // the touchscreen unplugged meanwhile: the TV alone, moved to 0,0 and primary
    let only_tv = MutterState { monitors: vec![tv], ..st.clone() };
    let back = restore_layout(&saved, &only_tv);
    assert_eq!(back.len(), 1);
    assert_eq!((back[0].0, back[0].4, back[0].5[0].0.as_str()), (0, true, "HDMI-1"));
}

#[test]
fn extension_install_copies_subfolders() {
    // The keyboard extension keeps its icons in a subfolder
    let base = std::env::temp_dir().join(format!("suit-ext-install-{}", std::process::id()));
    let (src, dest) = (base.join("src"), base.join("dest"));
    std::fs::create_dir_all(src.join("icons")).unwrap();
    std::fs::write(src.join("extension.js"), "x").unwrap();
    std::fs::write(src.join("icons/a-symbolic.svg"), "<svg/>").unwrap();
    assert!(desktop::install_extension_files(&src, &dest));
    assert_eq!(std::fs::read_to_string(dest.join("icons/a-symbolic.svg")).unwrap(), "<svg/>");
    assert!(!desktop::install_extension_files(&src, &dest), "nothing changed the second time");
    std::fs::write(src.join("icons/a-symbolic.svg"), "<svg></svg>").unwrap();
    assert!(desktop::install_extension_files(&src, &dest));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn typing_booster_stays_only_as_an_input_source_of_its_own() {
    assert!(!desktop::typing_booster_is_input_source("[('xkb', 'de')]"));
    assert!(!desktop::typing_booster_is_input_source("@a(ss) []"));
    assert!(desktop::typing_booster_is_input_source("[('xkb', 'de'), ('ibus', 'typing-booster')]"));
}

#[test]
fn kiosk_screens_extension_placement() {
    // the position fallback for windows move_to_monitor() did not move (tools/kiosk-screens-test/unit.js)
    let dir = desktop::kiosk_screens_source_dir();
    assert!(dir.join("placement.js").is_file());
    let unit = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/kiosk-screens-test/unit.js");
    match std::process::Command::new("gjs").arg("-m").arg(&unit).output() {
        Ok(out) => assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)),
        Err(e) => eprintln!("gjs not available, placement tests skipped: {e}"),
    }
}

#[test]
fn bundled_keyboard_extension_is_complete() {
    let dir = desktop::osk_source_dir();
    for f in ["metadata.json", "extension.js", "keyboard.js", "model.js", "emitter.js", "settings.js", "swipe.js", "glide.js", "pc.js", "snippets.js", "stylesheet.css"] {
        assert!(dir.join(f).is_file(), "missing {f}");
    }
    let meta: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("metadata.json")).unwrap()).unwrap();
    assert_eq!(meta["uuid"], desktop::OSK_UUID);
    // every icon the keyboard asks for is bundled
    let js: String = ["keyboard.js", "pc.js", "snippets.js"].iter().map(|f| std::fs::read_to_string(dir.join(f)).unwrap()).collect();
    for name in regex::Regex::new(r"'(osk-[a-z-]+)'").unwrap().captures_iter(&js) {
        assert!(dir.join("icons").join(format!("{}-symbolic.svg", &name[1])).is_file(), "missing icon {}", &name[1]);
    }
}

#[test]
fn keyboard_settings_normalize() {
    use serde_json::json;
    let d = desktop::osk_defaults();
    assert_eq!(desktop::normalize_osk_settings(&serde_json::Value::Null), d);
    assert_eq!(desktop::normalize_osk_settings(&json!([1, 2])), d);
    let n = desktop::normalize_osk_settings(&json!({
        "height": 999, "float_width": 10.4, "number_row": "yes", "key_style": "round", "long_press": "long",
        "layouts": ["de", "xx"], "monitor": "DP-3", "glide": false, "unknown": 1
    }));
    assert_eq!(n["height"], 150);
    assert_eq!(n["float_width"], 60);
    let sizes = desktop::normalize_osk_settings(&json!({"dock_width": 130, "float_height": 20, "minimal": true}));
    assert_eq!(sizes["dock_width"], 100, "docked keys only get narrower");
    assert_eq!(sizes["float_height"], 60);
    assert_eq!(sizes["minimal"], true);
    assert_eq!(n["number_row"], false, "a bad value is the default");
    assert_eq!(n["key_style"], "tiles");
    assert_eq!(n["long_press"], "long");
    assert_eq!(n["layouts"], json!(["de"]));
    assert_eq!(n["monitor"], "DP-3");
    assert_eq!(n["glide"], false);
    assert!(n.get("unknown").is_none());
    assert_eq!(desktop::normalize_osk_settings(&json!({"layouts": ["xx"]}))["layouts"], json!(["en", "de"]));
    // the same names and defaults as the keyboard's own settings.js
    let js = std::fs::read_to_string(desktop::osk_source_dir().join("settings.js")).unwrap();
    for (k, v) in d.as_object().unwrap() {
        let js_value = match v {
            serde_json::Value::String(s) => format!("'{s}'"),
            serde_json::Value::Array(a) => format!("[{}]", a.iter().map(|x| format!("'{}'", x.as_str().unwrap())).collect::<Vec<_>>().join(", ")),
            other => other.to_string(),
        };
        assert!(js.contains(&format!("    {k}: {js_value},")), "settings.js default of {k} is not {js_value}");
    }
}

#[test]
fn keyboard_snippets_normalize() {
    use serde_json::json;
    let n = |v: serde_json::Value| desktop::normalize_osk_settings(&json!({ "snippets": v }))["snippets"].clone();
    assert_eq!(desktop::osk_defaults()["snippets"], json!([]));
    assert_eq!(n(json!("x")), json!([]));
    assert_eq!(
        n(json!([{"text": "ls -la", "enter": true}, {"name": "x"}, {"text": "  "}, 5, {"name": " Wi-Fi\n", "text": "nmcli\tdev\r\n", "enter": "yes"}])),
        json!([{"name": "", "text": "ls -la", "enter": true}, {"name": "Wi-Fi", "text": "nmclidev", "enter": false}])
    );
    let long = "é".repeat(2000);
    let one = n(json!([{ "name": long, "text": long }]));
    assert_eq!(one[0]["name"].as_str().unwrap().chars().count(), desktop::OSK_SNIPPET_NAME_MAX);
    assert_eq!(one[0]["text"].as_str().unwrap().chars().count(), desktop::OSK_SNIPPET_TEXT_MAX);
    let many: Vec<_> = (0..60).map(|i| json!({ "text": format!("t{i}") })).collect();
    assert_eq!(n(json!(many)).as_array().unwrap().len(), desktop::OSK_SNIPPETS_MAX);
    // the same limits as the keyboard's snippets.js
    let js = std::fs::read_to_string(desktop::osk_source_dir().join("snippets.js")).unwrap();
    for (name, v) in [("MAX_SNIPPETS", desktop::OSK_SNIPPETS_MAX), ("MAX_NAME", desktop::OSK_SNIPPET_NAME_MAX), ("MAX_TEXT", desktop::OSK_SNIPPET_TEXT_MAX)] {
        assert!(js.contains(&format!("export const {name} = {v};")), "snippets.js {name} is not {v}");
    }
}

#[test]
fn keyboard_summary_line() {
    use crate::ui::keyboard_view::summarize_suit_keyboard;
    let d = desktop::osk_defaults();
    assert!(summarize_suit_keyboard(false, false, &d).starts_with("Off"));
    assert!(summarize_suit_keyboard(true, true, &d).contains("Log out"));
    assert!(summarize_suit_keyboard(true, false, &d).contains("swipe up"));
    let mut no_swipe = d.clone();
    no_swipe["edge_swipe"] = serde_json::json!(false);
    assert!(!summarize_suit_keyboard(true, false, &no_swipe).contains("swipe up"));
}

// ---- moving the old SUIT touch matrix setup to GNOME's touchscreen mapping ----

fn legacy(json: &str) -> Vec<crate::core::display::LegacyScreen> {
    crate::core::display::legacy_screens(&serde_json::from_str(json).unwrap())
}

fn touch(id: &str, name: &str, tied: bool) -> (String, String, bool) {
    (id.into(), name.into(), tied)
}

#[test]
fn legacy_rotation_config_reads_every_old_format() {
    let s = legacy(r#"{"DP-3": {"rotation": 1, "touch_device": "ILITEK ILITEK-TP"}, "HDMI-1": {"rotation": "left", "touch_device": "None"}, "DP-1": {"rotation": "2"}}"#);
    let get = |c: &str| s.iter().find(|x| x.connector == c).unwrap().clone();
    assert_eq!((get("DP-3").rotation, get("DP-3").touch.as_str()), (1, "ILITEK ILITEK-TP"));
    assert_eq!((get("HDMI-1").rotation, get("HDMI-1").touch.as_str()), (3, ""));
    assert_eq!((get("DP-1").rotation, get("DP-1").touch.as_str()), (2, ""));
    assert!(legacy("null").is_empty());
}

#[test]
fn legacy_touch_setup_moves_to_gnome_when_all_is_connected() {
    use crate::core::display::plan_legacy;
    let old = legacy(r#"{"DP-3": {"rotation": 1, "touch_device": "ILITEK_ILITEK-TP"}}"#);
    let p = plan_legacy(&old, &|c| (c == "DP-3").then_some(1), &[touch("222a:0001", "ILITEK ILITEK-TP", false)]);
    assert_eq!(p.ties, vec![("222a:0001".to_string(), "DP-3".to_string())]);
    assert_eq!(p.replug, vec!["222a:0001".to_string()]);
    assert!(p.turns.is_empty() && !p.wait);
    // already tied in GNOME: keep that tie, still replug to drop the matrix
    let p = plan_legacy(&old, &|c| (c == "DP-3").then_some(1), &[touch("222a:0001", "ILITEK ILITEK-TP", true)]);
    assert!(p.ties.is_empty() && p.replug.len() == 1);
}

#[test]
fn legacy_touch_setup_waits_for_an_unplugged_touchscreen() {
    use crate::core::display::plan_legacy;
    let old = legacy(r#"{"DP-3": {"rotation": 1, "touch_device": "ILITEK ILITEK-TP"}}"#);
    let p = plan_legacy(&old, &|_| Some(1), &[touch("0eef:0001", "eGalax Inc. Touch", false)]);
    assert!(p.wait && p.ties.is_empty() && p.replug.is_empty());
}

#[test]
fn legacy_touch_setup_turns_back_a_screen_gnome_lost() {
    use crate::core::display::plan_legacy;
    let old = legacy(r#"{"DP-3": {"rotation": 3, "touch_device": "None"}}"#);
    let p = plan_legacy(&old, &|c| (c == "DP-3").then_some(0), &[]);
    assert_eq!(p.turns, vec![("DP-3".to_string(), 3)]);
    // its screen unplugged: nothing to turn, and the touchscreen is not tied to a screen that is not there
    let old = legacy(r#"{"DP-3": {"rotation": 3, "touch_device": "ILITEK ILITEK-TP"}}"#);
    let p = plan_legacy(&old, &|_| None, &[touch("222a:0001", "ILITEK ILITEK-TP", false)]);
    assert!(p.turns.is_empty() && p.ties.is_empty() && !p.wait);
    assert_eq!(p.replug.len(), 1);
}

#[test]
fn autoglow_units_found_by_what_they_run() {
    use crate::core::autoglow::unit_autoglow_folder as folder;
    let home = std::env::temp_dir().join(format!("suit-agunits-{}", std::process::id()));
    let dev = home.join("autoglow-dev");
    std::fs::create_dir_all(dev.join("web")).unwrap();
    std::fs::write(dev.join("autoglow"), "").unwrap();
    let f = |t: &str| folder(t, &home);
    assert_eq!(f("[Service]\nWorkingDirectory=%h/autoglow-dev\nExecStart=%h/autoglow-dev/autoglow\n"), Some(dev.clone()));
    assert_eq!(f("[Service]\nExecStart=/bin/bash -c \"cd ~/autoglow-dev && ./autoglow\"\n"), Some(dev.clone()));
    assert_eq!(f("[Service]\nWorkingDirectory=-~/autoglow-dev\nExecStart=/usr/bin/env python3 -m foo\n"), Some(dev.clone()));
    // AutoGlow 1 / an old Python copy whose folder is gone
    assert_eq!(f("[Service]\nExecStart=/usr/bin/python3 /opt/AutoGlow/server.py\n"), Some(std::path::PathBuf::from("/opt/AutoGlow")));
    // The kiosk browser showing AutoGlow is not an AutoGlow
    assert_eq!(f("[Service]\nExecStart=/usr/bin/chromium --app=http://localhost:8080 --user-data-dir=%h/.config/autoglow\n"), None);
    assert_eq!(f("[Service]\nWorkingDirectory=%h\nExecStart=/usr/bin/python3 %h/tools/server.py\n"), None);
    assert_eq!(f("[Unit]\nExecStart=%h/autoglow-dev/autoglow\n[Service]\nExecStart=/bin/true\n"), None);
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn old_autoglow_copies_expire_after_30_days() {
    use crate::core::autoglow::old_copy_expired as expired;
    let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 29).unwrap();
    assert!(!expired("autoglow-dev-2026-11-29", today));
    assert!(!expired("autoglow-2026-10-30", today));
    assert!(expired("autoglow-2026-10-29", today));
    assert!(expired("autoglow-dev-2026-01-02-3", today));
    assert!(!expired("something-else", today));
}

#[test]
fn autoglow_folder_still_used_by_a_service() {
    use crate::core::autoglow::unit_mentions;
    let home = std::path::Path::new("/home/u");
    let dev = home.join("autoglow-dev");
    assert!(unit_mentions("ExecStart=/usr/bin/chromium --load-extension=%h/autoglow-dev/chrome_extension x", &dev, home));
    assert!(unit_mentions("WorkingDirectory=~/autoglow-dev\n", &dev, home));
    assert!(!unit_mentions("ExecStart=%h/autoglow-dev2/autoglow\n", &dev, home));
    assert!(!unit_mentions("ExecStart=/usr/bin/chromium --user-data-dir=%h/.autoglow-browser\n", &dev, home));
}

#[test]
fn autoglow_bridges_in_browser_prefs() {
    use crate::core::autoglow::{bridges_in_prefs, remove_policy};
    let tmp = std::env::temp_dir().join(format!("suit-bridge-test-{}", std::process::id()));
    let unpacked = tmp.join("Autoglow-2/chrome_extension");
    std::fs::create_dir_all(&unpacked).unwrap();
    std::fs::write(unpacked.join("manifest.json"), r#"{"name": "AutoGlow Bridge for Autodarts", "version": "1.16.0"}"#).unwrap();
    let packed = tmp.join("profile/Extensions/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb/1.15.0_0");
    std::fs::create_dir_all(&packed).unwrap();
    std::fs::write(packed.join("manifest.json"), r#"{"name": "AutoGlow Bridge for Autodarts", "version": "1.15.0"}"#).unwrap();
    let prefs = serde_json::json!({"extensions": {"settings": {
        // policy install that keeps its manifest in the preferences
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa": {"location": 7, "path": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/1.16.0_0", "manifest": {"name": "AutoGlow Bridge for Autodarts", "version": "1.16.0"}},
        // older install without the manifest: read below <profile>/Extensions
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb": {"location": 7, "path": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb/1.15.0_0"},
        // "Load unpacked": an absolute path
        "cccccccccccccccccccccccccccccccc": {"location": 4, "path": unpacked.to_string_lossy()},
        "dddddddddddddddddddddddddddddddd": {"location": 4, "path": "/nonexistent"},
        "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee": {"location": 1, "manifest": {"name": "Other", "version": "1"}},
        "not-an-id": {"manifest": {"name": "AutoGlow Bridge", "version": "9"}}
    }}});
    let mut found = bridges_in_prefs(&prefs, &tmp.join("profile"));
    found.sort();
    let _ = std::fs::remove_dir_all(&tmp);
    let ids: Vec<&str> = found.iter().map(|(i, _)| i.as_str()).collect();
    assert_eq!(ids, ["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "cccccccccccccccccccccccccccccccc"]);
    assert_eq!(found[1].1, "1.15.0");
    assert!(bridges_in_prefs(&serde_json::json!({}), &tmp).is_empty());

    let p: serde_json::Value = serde_json::from_str(&remove_policy(&["bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into()])).unwrap();
    assert_eq!(p["ExtensionSettings"]["bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"]["installation_mode"], "removed");
}

#[test]
fn performance_chromium_block_strips_cleanly() {
    let (s, e) = (performance::CHROMIUM_MARKER_START, performance::CHROMIUM_MARKER_END);
    let conf = format!("CHROMIUM_FLAGS=\"--enable-x\"\n\n# >>> SUIT Autodarts In-Page Controls >>>\nCHROMIUM_FLAGS+=\" --load-extension=/a\"\n# <<< SUIT Autodarts In-Page Controls <<<\n\n{s}\n_suit_scale=1.2\nunset _suit_scale\n{e}\n");
    let out = performance::strip_marked(&conf, s, e);
    assert_eq!(out, "CHROMIUM_FLAGS=\"--enable-x\"\n\n# >>> SUIT Autodarts In-Page Controls >>>\nCHROMIUM_FLAGS+=\" --load-extension=/a\"\n# <<< SUIT Autodarts In-Page Controls <<<\n");
    // nothing to strip: unchanged apart from the final newline
    assert_eq!(performance::strip_marked("A=1\n", s, e), "A=1\n");
}

#[test]
fn chromium_lock_block_drops_only_stale_locks() {
    use crate::core::kiosk::LOCK_BLOCK_BODY;
    use std::os::unix::fs::symlink;
    let home = std::env::temp_dir().join(format!("suit-lock-test-{}", std::process::id()));
    let prof = home.join(".config/chromium");
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&prof).unwrap();
    // stands in for a running Chromium: /proc/PID/exe of it ends in chromium-browser/chromium-browser
    let fake = home.join("chromium-browser/chromium-browser");
    std::fs::create_dir_all(fake.parent().unwrap()).unwrap();
    std::fs::copy("/usr/bin/sleep", &fake).unwrap();
    // another test thread forking right after the copy can briefly hold it open for writing (ETXTBSY)
    let mut browser = (0..50)
        .find_map(|_| match std::process::Command::new(&fake).arg("30").spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(std::time::Duration::from_millis(20));
                None
            }
            r => Some(r.unwrap()),
        })
        .expect("fake chromium stayed busy");
    // the lock as Chromium leaves it, then the block as the wrapper sources it; true when the lock is still there
    let run = |owner: String| {
        for f in ["SingletonLock", "SingletonCookie", "SingletonSocket"] {
            let _ = std::fs::remove_file(prof.join(f));
        }
        symlink(owner, prof.join("SingletonLock")).unwrap();
        symlink("1234", prof.join("SingletonCookie")).unwrap();
        symlink("/tmp/.org.chromium.Chromium.x/SingletonSocket", prof.join("SingletonSocket")).unwrap();
        let ok = std::process::Command::new("bash").args(["-c", LOCK_BLOCK_BODY]).env("HOME", &home).env_remove("XDG_CONFIG_HOME").status().unwrap().success();
        assert!(ok);
        let kept = prof.join("SingletonLock").symlink_metadata().is_ok();
        assert_eq!(kept, prof.join("SingletonSocket").symlink_metadata().is_ok());
        kept
    };
    // a power cut under the other network name: the browser is gone
    assert!(!run("fedora.fritz.box-999999999".into()));
    // after a reboot the PID belongs to some other program
    assert!(!run(format!("my-pc-{}", std::process::id())));
    // the browser runs (under either name): it keeps its lock
    assert!(run(format!("fedora.fritz.box-{}", browser.id())));
    assert!(run(format!("fedora-{}", browser.id())));
    let _ = browser.kill();
    let _ = browser.wait();
    // no lock at all: nothing to do, and the block must not fail
    let _ = std::fs::remove_file(prof.join("SingletonLock"));
    assert!(std::process::Command::new("bash").args(["-c", LOCK_BLOCK_BODY]).env("HOME", &home).status().unwrap().success());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn performance_reads_chromium_scale_flag() {
    let b = "/usr/lib64/chromium-browser/chromium-browser";
    let flag = |c: String| performance::chromium_scale_flag(c.as_bytes());
    // as Chromium shows itself in /proc: one space-separated string
    assert_eq!(flag(format!("{b} --enable-features=X --no-first-run https://play.autodarts.com/\0")), Some(false));
    assert_eq!(flag(format!("{b} --force-device-scale-factor=1.2 --kiosk\0")), Some(true));
    assert_eq!(flag(format!("{b}\0--force-device-scale-factor=1.2\0")), Some(true));
    assert_eq!(flag(format!("{b} --type=renderer --force-device-scale-factor=1.2\0")), None);
    assert_eq!(flag("/usr/bin/chromium-browser-helper\0".into()), None);
    assert_eq!(flag(String::new()), None);
}

#[test]
fn performance_io_devices_match_fedora_rule() {
    // KERNEL=="mmcblk*[0-9]|msblk*[0-9]|mspblk*[0-9]|sd*[!0-9]|sr*" in 60-block-scheduler.rules
    for d in ["mmcblk0", "mmcblk0boot0", "sda", "sdb", "sr0", "msblk1", "mspblk0"] {
        assert!(performance::is_bfq_default_disk(d), "{d}");
    }
    for d in ["nvme0n1", "zram0", "loop0", "sda1", "mmcblk", "dm-0", "sd"] {
        assert!(!performance::is_bfq_default_disk(d), "{d}");
    }
}

#[test]
fn usbc_charging_settings_found_by_name() {
    use crate::core::touch_recovery::is_usbc_charging_setting;
    assert!(is_usbc_charging_setting("Rear USB Type-C Downstream Charging"));
    assert!(is_usbc_charging_setting("Front USB Type-C Downstream Charging"));
    for n in ["USB Legacy Port Charging", "USB Type-C Controller Firmware Update", "S5 Maximum Power Savings"] {
        assert!(!is_usbc_charging_setting(n), "{n}");
    }
}

#[test]
fn touch_recovery_script_is_valid_shell() {
    use crate::core::touch_recovery::{is_connector, is_usb_id, script};
    assert!(is_usb_id("27c0:0859") && !is_usb_id("27c0:085") && !is_usb_id("27c0;0859") && !is_usb_id("$(x):0859"));
    assert!(is_connector("DP-3") && is_connector("HDMI-A-1") && !is_connector("") && !is_connector("DP 3") && !is_connector("a;b"));
    for (id, conn) in [("27c0:0859", "DP-3"), ("27c0:0859", "")] {
        let s = script(id, conn);
        assert!(s.contains(&format!("TOUCH={id}\n")) && s.contains(&format!("CONNECTOR={conn}\n")));
        let out = std::process::Command::new("sh").args(["-n", "-c", &s]).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
}

/// Runs the start-up check against a fake /sys; the power off is only printed.
#[test]
fn touch_recovery_powers_off_only_with_the_display_attached() {
    use crate::core::touch_recovery::script;
    let dir = std::env::temp_dir().join(format!("suit-touch-recovery-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for d in ["sys/bus/usb/devices", "sys/class/rtc/rtc0", "sys/class/drm/card1-DP-3", "var/lib"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::write(dir.join("sys/class/drm/card1-DP-3/status"), "connected\n").unwrap();
    let root = dir.to_string_lossy().to_string();
    let powers_off = |conn: &str| {
        let s = script("27c0:0859", conn)
            .replace("/sys/", &format!("{root}/sys/"))
            .replace("/var/lib/", &format!("{root}/var/lib/"))
            .replace("sleep 1", ":")
            .replace("systemctl --no-block poweroff", "echo POWEROFF");
        assert!(!s.contains("systemctl"));
        let out = std::process::Command::new("sh").args(["-c", &s]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).contains("POWEROFF")
    };
    // connector unknown, or no such display: never, at no start-up
    for conn in ["", "DP-9"] {
        assert!(!powers_off(conn) && !powers_off(conn), "{conn:?}");
    }
    // touch missing with its display attached: once, not twice in a row
    assert!(powers_off("DP-3"));
    assert!(!powers_off("DP-3"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn performance_offered_on_tested_pcs_only() {
    assert_eq!(performance::tested_pc("Wyse 5070 Thin Client\n"), Some("Wyse 5070"));
    assert_eq!(performance::tested_pc("HP EliteDesk 800 G5 Desktop Mini\n"), Some("EliteDesk"));
    assert_eq!(performance::tested_pc("HP EliteDesk 800 G3 SFF"), Some("EliteDesk"));
    for p in ["HP EliteDesk 705 G4 DM 65W", "OptiPlex 7070", ""] {
        assert_eq!(performance::tested_pc(p), None, "{p}");
    }
}

#[test]
fn video_drivers_swap_per_gpu_vendor() {
    use crate::core::video_drivers::driver_swap_for_vendor;
    assert_eq!(driver_swap_for_vendor("0x8086\n"), Some(("libva-intel-media-driver", "intel-media-driver")));
    assert_eq!(driver_swap_for_vendor("0x1002"), Some(("mesa-va-drivers", "mesa-va-drivers-freeworld")));
    assert_eq!(driver_swap_for_vendor("0x10de"), None);
}

#[test]
fn autoglow_firewall_ports() {
    use crate::core::autoglow::port_listed;
    assert!(port_listed("8080/tcp 47984/tcp", 8080));
    // Fedora Workstation's zone opens a range
    assert!(port_listed("1025-65535/udp 1025-65535/tcp", 8080));
    assert!(!port_listed("1025-65535/tcp", 80));
    assert!(!port_listed("8080/udp", 8080));
    assert!(!port_listed("", 8080));
}

/// The real check on this PC, read-only: cargo test screen_setup_here -- --ignored --nocapture
#[test]
#[ignore]
fn screen_setup_here() {
    println!("{:?}", crate::core::autoglow::screen_setup("0.74.0"));
}

/// A dartboard seen at an angle, drawn field by field (BGR); `rings`: colours of the two kinds of double and treble.
fn drawn_board(w: i32, h: i32, rings: [[f64; 3]; 2]) -> opencv::core::Mat {
    use opencv::core::{Mat, Point, Scalar, Vector, CV_8UC3};
    let mut m = Mat::new_rows_cols_with_default(h, w, CV_8UC3, Scalar::new(60., 80., 100., 0.)).unwrap();
    let r = w as f64 * 0.33;
    let mut wedge = |r0: f64, r1: f64, i: i32, c: [f64; 3]| {
        let at = |r: f64, a: f64| Point::new((w as f64 / 2.0 + r * a.cos()) as i32, (h as f64 / 2.0 + 0.7 * r * a.sin()) as i32);
        let a = |k: i32| (i * 18 + k * 3) as f64 * std::f64::consts::PI / 180.0;
        let p: Vector<Point> = (0..=6).map(|k| at(r1, a(k))).chain((0..=6).rev().map(|k| at(r0, a(k)))).collect();
        opencv::imgproc::fill_convex_poly_def(&mut m, &p, Scalar::new(c[0], c[1], c[2], 0.)).unwrap();
        p
    };
    for i in 0..20 {
        let field = if i % 2 == 0 { [25., 25., 25.] } else { [215., 220., 222.] };
        let ring = rings[(i % 2) as usize];
        wedge(0.0, r, i, field);
        wedge(0.94 * r, r, i, ring);
        wedge(0.57 * r, 0.63 * r, i, ring);
    }
    m
}

#[test]
fn board_fields_found_by_color() {
    let (red, green) = ([40., 40., 210.], [70., 140., 20.]);
    for (w, h) in [(640, 480), (1280, 960), (1920, 1080)] {
        let m = drawn_board(w, h, [red, green]);
        let f = tune::find_fields(&m).unwrap().expect("board");
        let l = tune::look(&[m.clone(), m], &f, 255.0).unwrap();
        assert!((l.white - 220.0).abs() < 4.0 && (l.black - 25.0).abs() < 2.0, "{}x{}: {:?}", w, h, l);
        assert!((l.mid.unwrap() - 94.0).abs() < 4.0 && l.clip == 0.0 && l.crush == 0.0, "{:?}", l);
        assert!((l.rgb[2] - 215.0).abs() < 2.0 && (l.rgb[0] - 222.0).abs() < 2.0, "{:?}", l);
    }
    // no red and green rings: not taken for a board
    assert!(tune::find_fields(&drawn_board(1280, 960, [[200., 90., 20.], [200., 90., 20.]])).unwrap().is_none());
}

#[test]
fn tuned_picture_has_to_beat_auto() {
    let auto = tune::Look { white: 225.0, black: 63.0, rgb: [225.0, 226.0, 222.0], noise: 1.6, ..Default::default() };
    let good = tune::Look { white: 226.0, black: 26.0, rgb: [226.0, 226.0, 223.0], noise: 1.5, ..Default::default() };
    assert!(tune::worse_than(&good, &auto).is_empty());
    // the flat, grey picture of the first F2655HD version
    let flat = tune::Look { white: 197.0, black: 64.0, ..good.clone() };
    assert_eq!(tune::worse_than(&flat, &auto), ["less contrast"]);
    let blown = tune::Look { clip: 30.0, ..good.clone() };
    assert_eq!(tune::worse_than(&blown, &auto), ["clipped white"]);
    let yellow = tune::Look { rgb: [226.0, 226.0, 190.0], ..good };
    assert_eq!(tune::worse_than(&yellow, &auto), ["tinted white"]);
}

#[test]
fn white_balance_gains() {
    let w = models::F2655HD.wb.as_ref().unwrap();
    let s = w.settings(0x17E, 0x23E);
    assert_eq!(s.values().copied().collect::<Vec<_>>(), [0x7E, 1, 0, 1, 0x3E, 2, 255, 255, 255, 0x80]);
    assert_eq!(s.keys().next_back(), Some(&0x8279)); // the register that starts it is written last
    // too blue and slightly too little red: both move the right way, by about the measured error
    let aim = tune::white_aim([224.0, 225.0, 219.0]);
    assert!(aim[0] == 1.0 && (aim[1] - 0.986).abs() < 0.001, "{:?}", aim);
    let (r, b) = tune::next_gains((379, 580), [218.0, 219.0, 225.0], aim);
    assert!(r > 379 && r < 384 && b < 565 && b > 550, "{} {}", r, b);
    // cream sisal stays cream: only a little of the camera's own colour is corrected
    let cream = tune::white_aim([225.0, 210.0, 170.0]);
    assert!((cream[0] - 1.011).abs() < 0.01 && (cream[1] - 0.87).abs() < 0.01, "{:?}", cream);
}

#[test]
fn optimizer_review_compares_with_auto() {
    use serde_json::json;
    let cam = |found: bool| json!({"mjpeg_q": 20, "resolution": "1280x960", "white_short": false, "picture": {"board_found": found, "own_look": [],
        "auto": {"white": 224.0, "black": 64.0, "noise": 2.0}, "tuned": {"white": 226.0, "black": 26.0, "noise": 1.8}}});
    let note = |r| crate::ui::camera_optimizer_view::CameraOptimizerPage::review_note(&oneclick::JobView { name: "optimize".into(), result: r, ..Default::default() });
    let n = note(json!({"a": cam(true), "b": cam(true)}));
    assert!(n.ends_with("contrast +25 %, picture noise -10 %."), "{}", n);
    assert!(note(json!({"a": cam(true), "b": cam(false)})).contains("not recognized"));
    // a result without a comparison (nothing measured) has no such line
    assert!(!note(json!({"a": {"mjpeg_q": 20, "resolution": "1280x960"}})).contains('%'));
}
