//! SUIT for Fedora: Setup Utilities by IteraThor for Autodarts (Rust port).
//!
//! `suit` starts the GTK app; subcommands run the background parts that the app installs:
//!   suit camera-keeper [--interval 2] [--once]   keep saved camera settings applied (user service)
//!   suit kiosk-host                              Chrome native messaging host for the kiosk extension
//!   suit display                                 list displays and touchscreens (with the display each follows)
//!   suit display --tie VENDOR:PRODUCT CONNECTOR  tie a touchscreen to a display (auto: let GNOME pick)
//!   suit display --rotate CONNECTOR 0-3          turn a display (GNOME asks to keep it)
//!   suit display --primary CONNECTOR             make a display the primary one (GNOME asks to keep it)
//!   suit kiosk-screens                           list kiosk screens and scenes
//!   suit kiosk-screens start|stop                start every connected kiosk screen (login) / close them all
//!   suit kiosk-screens on|off CONNECTOR          make a display a kiosk screen, or a desktop screen again
//!   suit kiosk-screens scene NAME                show a scene on the kiosk screens
//!   suit kiosk-screens page CONNECTOR URL        set a kiosk screen's page in the scene shown now
//!   suit kiosk-screens main CONNECTOR            make a display the main screen (primary, never a kiosk)
//!   suit kiosk-screens mirror on|off             kiosk off, every screen mirrors the main one / back to the kiosk
//!   suit kiosk-screens signin                    log in once in a browser window; the kiosk screens get it
//!   suit kiosk-screens extensions                add browser extensions in that window; the kiosk screens get them
//!   suit wireless-screen --watch                 mirror or extend a plugged-in monitor onto the tablet screen
//!   suit wireless-screen --remove                undo the Wireless Screen setup (also --status, --help)
//!   suit autoglow                                list AutoGlow 2 and older copies (and the services that run them)
//!   suit autoglow install|update                 install or update AutoGlow 2 in ~/Autoglow-2, taking out older copies
//!   suit install-extensions                      pre-install the SUIT GNOME Shell extensions
//!   suit create-launcher                         write the desktop launchers
//!   suit exposure-lock                           remove a leftover suit-exposure-lock.service
mod core;
mod launcher;
mod ui;
#[cfg(test)]
mod tests;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let sub = args.first().map(|s| s.as_str()).unwrap_or("");
    let rest = if args.is_empty() { &[][..] } else { &args[1..] };
    match sub {
        "camera-keeper" => {
            core::logger::setup_console_logging();
            std::process::exit(core::hbvcal::daemon::main(rest));
        }
        "kiosk-host" => {
            core::logger::setup_logging(Some(&std::env::temp_dir().join("suit_kiosk_host.log")));
            std::process::exit(core::kiosk_host::main());
        }
        "display" => {
            core::logger::setup_logging(None);
            std::process::exit(display_cli(rest));
        }
        "kiosk-screens" => {
            core::logger::setup_logging(None);
            std::process::exit(kiosk_screens_cli(rest));
        }
        "wireless-screen" => {
            core::logger::setup_logging(None);
            std::process::exit(wireless_cli(rest));
        }
        "autoglow" => {
            core::logger::setup_console_logging();
            std::process::exit(autoglow_cli(rest));
        }
        "install-extensions" => {
            core::logger::setup_logging(None);
            let _ = core::desktop::install_suit_extensions();
        }
        "create-launcher" => {
            core::logger::setup_logging(None);
            std::process::exit(launcher::main());
        }
        "hbv-probe" => {
            core::logger::setup_console_logging();
            std::process::exit(core::hbvcal::probe::main(rest));
        }
        "exposure-lock" => {
            core::logger::setup_console_logging();
            core::hbvcal::service::exposure_lock_cleanup();
        }
        "--version" | "-V" => println!("suit {}", env!("CARGO_PKG_VERSION")),
        "--help" | "-h" => println!("{}", include_str!("main.rs").lines().skip(2).take_while(|l| l.starts_with("//!")).map(|l| l.trim_start_matches("//!")).collect::<Vec<_>>().join("\n")),
        _ => {
            core::logger::setup_logging(None);
            std::process::exit(ui::run_app(None));
        }
    }
}

fn autoglow_cli(args: &[String]) -> i32 {
    use core::autoglow as ag;
    let (ok, msg) = match args.first().map(String::as_str) {
        None => {
            let s = ag::get_status();
            match &s.install_dir {
                Some(d) => println!("AutoGlow 2 {} in {} (running: {})", s.version, d.display(), s.running),
                None => println!("AutoGlow 2 is not installed"),
            }
            for o in &s.old_installs {
                println!("Older copy: {} {} services={:?} active={} stays={}", o.path.display(), o.version, o.units, o.active, o.keep);
            }
            return 0;
        }
        Some("install") => ag::install(),
        Some("update") => ag::update(),
        _ => {
            eprintln!("usage: suit autoglow [install|update]");
            return 2;
        }
    };
    println!("{}", msg);
    i32::from(!ok)
}

fn display_cli(args: &[String]) -> i32 {
    use core::display as d;
    let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    match a.as_slice() {
        [] => {
            let mons = d::get_current_mutter_state(1).map(|s| (s.monitors, s.logical)).unwrap_or_default();
            for lm in &mons.1 {
                for c in &lm.monitors {
                    println!("Display: {} rotation={} primary={}", c, lm.trans, lm.primary);
                }
            }
            for t in d::get_touchscreens() {
                let out = d::touch_output(&t.id);
                let tied = out.as_deref().map(|o| d::tied_monitor(o, &mons.0).map_or("(not connected)", |m| m.connector.as_str()));
                println!("Touchscreen: {} {} follows={}", t.id, t.name, tied.unwrap_or("automatic"));
            }
            0
        }
        // the login autostart of older SUIT versions
        ["--apply-boot"] => i32::from(!d::migrate_legacy(true)),
        ["--tie", id, target] => {
            let mons = d::get_current_mutter_state(1).map(|s| s.monitors).unwrap_or_default();
            let mon = mons.iter().find(|m| m.connector == *target);
            if mon.is_none() && *target != "auto" {
                eprintln!("No display {}", target);
                return 1;
            }
            i32::from(!d::map_touchscreen(id, mon))
        }
        ["--rotate", c, r] => match r.parse::<u32>() {
            Ok(r @ 0..=3) => match d::rotate(c, r, None) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            },
            _ => {
                eprintln!("Rotation is 0 (normal), 1 (right), 2 (inverted) or 3 (left)");
                2
            }
        },
        ["--primary", c] => match d::set_primary(c, None) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{}", e);
                1
            }
        },
        _ => {
            eprintln!("suit display [--tie VENDOR:PRODUCT CONNECTOR|auto] [--rotate CONNECTOR 0-3] [--primary CONNECTOR]");
            2
        }
    }
}

fn kiosk_screens_cli(args: &[String]) -> i32 {
    use core::kiosk_screens as ks;
    let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let cfg = ks::load();
    let id_on = |c: &str| cfg.screen_on(c).map(|s| s.id.clone());
    let fail = |e: String| {
        eprintln!("{}", e);
        1
    };
    match a.as_slice() {
        [] => {
            let run = ks::running();
            for s in &cfg.screens {
                let state = match (run.contains_key(&s.id), ks::host_connected(&s.id)) {
                    (true, true) => "running",
                    (true, false) => "running (no page switch extension, switching restarts it)",
                    _ => "not running",
                };
                println!("Screen: {} {} \"{}\" sound={} {} shows={}", s.connector, s.id, s.name, cfg.sound(&s.id), state, cfg.page(&s.id));
            }
            for sc in &cfg.scenes {
                println!("Scene: {}{}", sc.name, if sc.name == cfg.scene { " (current)" } else { "" });
                for (id, url) in &sc.pages {
                    println!("  {} -> {}", cfg.screen(id).map_or(id.as_str(), |s| s.connector.as_str()), url);
                }
            }
            if cfg.mirror.is_some() {
                println!("Mirroring: kiosk off, every screen shows the main screen");
            }
            0
        }
        ["start"] => {
            let n = ks::start();
            if n == 0 && !ks::guard_active() {
                eprintln!("Not started: GNOME Shell has not loaded kiosk-screens@suit yet (log out and in once)");
            }
            println!("Started {} kiosk screen(s)", n);
            if n > 0 {
                ks::update_addons();
            }
            0
        }
        ["stop"] => {
            ks::stop_all();
            0
        }
        [on @ ("on" | "off"), c] => match ks::set_kiosk(c, *on == "on") {
            Ok(ks::Outcome::Relogin) => {
                println!("Log out and in once to turn kiosk screens on.");
                0
            }
            Ok(_) => 0,
            Err(e) => fail(e),
        },
        ["scene", name] => ks::switch_scene(name).map_or_else(fail, |_| 0),
        ["page", c, url] => match id_on(c) {
            Some(id) => ks::set_scene_page(&ks::load().scene, &id, url).map_or_else(fail, |_| 0),
            None => fail(format!("{} is not a kiosk screen", c)),
        },
        ["main", c] => ks::set_main(c, None).map_or_else(fail, |_| 0),
        ["mirror", "on"] => ks::mirror_on().map_or_else(fail, |_| 0),
        ["mirror", "off"] => ks::mirror_off().map_or_else(fail, |_| 0),
        ["signin"] => {
            println!("Log in in the browser window, then close it.");
            ks::sign_in().map_or_else(fail, |_| 0)
        }
        ["extensions"] => {
            println!("Add extensions in the browser window, then close it.");
            ks::add_extensions().map_or_else(fail, |_| 0)
        }
        _ => {
            eprintln!("suit kiosk-screens [start|stop|on CONNECTOR|off CONNECTOR|scene NAME|page CONNECTOR URL|main CONNECTOR|mirror on|off|signin|extensions]");
            2
        }
    }
}

const WIRELESS_HELP: &str = "suit wireless-screen OPTION (same functions as the Wireless Screen page; never restarts the PC)
  --status                  status, preflight and checklist as JSON
  --setup W H [HZ]          Start step: virtual screen on a free port (size fitted to it), watcher service
  --install                 install and configure Sunshine
  --apply W H [HZ]          new tablet size on the port set up
  --pair PIN [NAME]         send the PIN Moonlight shows
  --check [--fix]           checklist; --fix repairs every red item it can
  --layout mirror|virtual|extend   arrange the screens now (temporary)
  --client                  size the last tablet asked for and whether one streams now
  --hide-cursor on|off      hide the cursor while streaming
  --remove                  undo everything (safe to run twice)
  --watch                   monitor watcher (the service runs it)
  --resume                  open SUIT on the Wireless Screen page
  --screenshots DIR         render the wizard screens to PNG files (fake data, changes nothing)";

/// `suit wireless-screen ...`: the Wireless Screen page without a GUI. Exit 0 ok, 1 failed, 2 usage.
fn wireless_cli(rest: &[String]) -> i32 {
    use core::wireless_screen as ws;
    let arg = |i: usize| rest.get(i).map(|s| s.as_str()).unwrap_or("");
    let num = |i: usize| arg(i).parse::<u32>().ok();
    let say = |t: &str| println!("{}", t);
    let done = |(ok, msg): (bool, String)| {
        println!("{}", msg);
        if ok { 0 } else { 1 }
    };
    let size = || match (num(1), num(2)) {
        (Some(w), Some(h)) if ws::parse_resolution(&format!("{}x{}", w, h)).is_some() => Some((w, h, num(3).unwrap_or(60))),
        _ => None,
    };
    match arg(0) {
        "--watch" => {
            ws::watch();
            0
        }
        "--resume" => {
            // one-shot after the setup restart: open SUIT on the Wireless Screen page
            ws::remove_resume_autostart();
            ui::run_app(Some(|w| {
                w.open_wireless_screen_page();
                // the kiosk browser autostarts later and would cover the wizard
                w.keep_in_front(90);
            }))
        }
        "--screenshots" if !arg(1).is_empty() => ui::screenshots(std::path::PathBuf::from(arg(1))),
        "--status" => {
            println!("{}", serde_json::to_string_pretty(&ws::report()).unwrap_or_default());
            0
        }
        "--setup" => match size() {
            Some((w, h, hz)) => done(ws::setup(w, h, hz, &say)),
            None => {
                eprintln!("{}", WIRELESS_HELP);
                2
            }
        },
        "--apply" => match size() {
            Some((w, h, hz)) => done(ws::apply_size(w, h, hz, &say)),
            None => {
                eprintln!("{}", WIRELESS_HELP);
                2
            }
        },
        "--install" => done(ws::install_sunshine(&say)),
        "--pair" if !arg(1).is_empty() => done(ws::pair(arg(1), arg(2))),
        "--check" => {
            let fix = arg(1) == "--fix";
            let mut checks = ws::checklist(&ws::status());
            if fix {
                for c in checks.iter().filter(|c| !c.ok) {
                    let (ok, msg) = ws::fix(c.id, &say);
                    println!("fix {}: {} {}", c.id, if ok { "ok" } else { "FAILED" }, msg);
                }
                checks = ws::checklist(&ws::status());
            }
            for c in &checks {
                println!("{:4} {:8} {}", if c.ok { "ok" } else { "FAIL" }, c.id, c.detail);
            }
            if checks.iter().all(|c| c.ok) { 0 } else { 1 }
        }
        "--layout" => {
            let cfg = ws::load_config();
            let ok = match arg(1) {
                "mirror" => ws::apply_layout_as(&cfg, ws::Layout::Mirror),
                "extend" => ws::apply_layout_as(&cfg, ws::Layout::Extend),
                "virtual" => ws::apply_layout_as(&cfg, ws::Layout::TabletOnly),
                _ => {
                    eprintln!("{}", WIRELESS_HELP);
                    return 2;
                }
            };
            println!("{}", if ok { "layout applied" } else { "layout not applied (virtual screen off?)" });
            if ok { 0 } else { 1 }
        }
        "--client" => {
            let s = ws::status();
            match s.client_mode {
                Some((w, h, hz)) => println!("requested: {}x{}@{}", w, h, hz),
                None => println!("requested: unknown"),
            }
            println!("session: {}", if s.streaming { "active" } else { "none" });
            match s.tablet_offer() {
                Some((w, h)) => println!("offer: {}x{}", w, h),
                None => println!("offer: none"),
            }
            0
        }
        "--hide-cursor" if matches!(arg(1), "on" | "off") => done(ws::set_hide_cursor(arg(1) == "on")),
        "--remove" => done(ws::remove_everything()),
        "--help" | "-h" => {
            println!("{}", WIRELESS_HELP);
            0
        }
        _ => {
            eprintln!("{}", WIRELESS_HELP);
            2
        }
    }
}
