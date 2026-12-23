//! Chrome native messaging host for the SUIT Kiosk Controls extension (`suit kiosk-host`): power off, reboot,
//! exit kiosk and dartboard light control for the In-Page Controls; in a kiosk screen's browser, a port that
//! stays open and carries the page to show. Messages are 4-byte native-endian length + JSON on
//! stdin/stdout.
use super::kiosk_screens;
use super::light;
use super::util::run;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

const BROWSER_PATTERN: &str = "(chromium|chrome|firefox).*(--kiosk|play.autodarts.com)";

fn read_message() -> Option<Value> {
    let mut len = [0u8; 4];
    std::io::stdin().read_exact(&mut len).ok()?;
    let n = u32::from_ne_bytes(len) as usize;
    let mut buf = vec![0u8; n];
    std::io::stdin().read_exact(&mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
}

fn send_message(v: &Value) -> std::io::Result<()> {
    let b = v.to_string().into_bytes();
    let mut out = std::io::stdout().lock();
    out.write_all(&(b.len() as u32).to_ne_bytes())?;
    out.write_all(&b)?;
    out.flush()
}

fn run_cmd(cmd: &[&str]) -> (i32, String) {
    let r = run(cmd, Some(5));
    log::debug!("Ran {:?} -> exit {}, out={:?}, err={:?}", cmd, r.code, r.stdout, r.stderr);
    (r.code, r.stderr)
}

/// Close the kiosk browsers; the kiosk screens' browsers only with `screens_too`.
fn close_browsers(screens_too: bool) {
    for pid in run(&["pgrep", "-f", BROWSER_PATTERN], Some(5)).stdout.lines().filter_map(|l| l.trim().parse::<i32>().ok()) {
        if !screens_too && kiosk_screens::screen_of_cmdline(&kiosk_screens::cmdline(pid)).is_some() {
            continue;
        }
        unsafe {
            libc::kill(pid, libc::SIGTERM);
        }
    }
}

fn power(action: &str) -> Value {
    let cmds: [Vec<&str>; 3] = [
        vec!["systemctl", action, "-i", "--no-ask-password", "--no-block"],
        vec!["sudo", "-n", "/usr/bin/systemctl", action, "-i", "--no-ask-password", "--no-block"],
        vec!["loginctl", action, "-i", "--no-ask-password"],
    ];
    let mut last = String::new();
    for c in &cmds {
        let (code, err) = run_cmd(c);
        if code == 0 {
            // Terminate kiosk browser after signaling shutdown
            close_browsers(true);
            return json!({"status": "ok", "action": action});
        }
        last = if err.trim().is_empty() { format!("exit code {}", code) } else { err };
    }
    log::error!("All {} attempts failed. Last err: {}", action, last);
    let what = if action == "poweroff" { "Power off" } else { "Reboot" };
    json!({"status": "error", "error": format!("{} failed: {}", what, if last.is_empty() { "permission denied".into() } else { last })})
}

pub fn handle_action(action: &str) -> Value {
    log::info!("Handling action: {}", action);
    match action {
        "poweroff" | "reboot" => power(action),
        "exit_kiosk" => {
            // the main screen's kiosk is a kiosk screen browser: close the one that asked
            if let Some(id) = own_screen() {
                kiosk_screens::close_own(&id);
            }
            close_browsers(false);
            json!({"status": "ok", "action": "exit_kiosk"})
        }
        "ping" => json!({"status": "ok", "action": "ping", "message": "SUIT Kiosk Host ready"}),
        "get_light_status" => {
            let c = light::read_config();
            if !c.light_enabled {
                return json!({"status": "ok", "action": "get_light_status", "enabled": false, "is_on": false, "ip": c.light_ip});
            }
            let (reachable, on, msg) = light::query_status(Some(&c), 0.8);
            json!({"status": "ok", "action": "get_light_status", "enabled": true, "device_type": c.light_device_type,
                   "ip": c.light_ip, "reachable": reachable, "is_on": on, "message": msg})
        }
        "toggle_light" => {
            let (ok, on, msg) = light::toggle_light(None, 1.2);
            if ok {
                json!({"status": "ok", "action": "toggle_light", "is_on": on, "message": msg})
            } else {
                json!({"status": "error", "action": "toggle_light", "error": msg})
            }
        }
        a => json!({"status": "error", "error": format!("Unknown action: {}", a)}),
    }
}

/// The kiosk screens, for a browser's Send to Kiosk Screen: name, the page each shows, and whether that page
/// is the scene's or one sent.
fn list_screens() -> Value {
    let cfg = kiosk_screens::load();
    let run = kiosk_screens::running();
    let screens: Vec<Value> = cfg
        .screens
        .iter()
        .map(|s| {
            let page = cfg.page(&s.id);
            let scene_page = cfg.scene_page_of(&s.id);
            json!({"id": s.id, "name": s.name, "connector": s.connector, "page": page, "label": kiosk_screens::page_label(&page),
                   "sent": page != scene_page || cfg.sound(&s.id) != s.sound, "scene_label": kiosk_screens::page_label(&scene_page), "running": run.contains_key(&s.id), "sound": s.sound})
        })
        .collect();
    json!({"status": "ok", "action": "list_screens", "scene": cfg.scene, "mirror": cfg.mirror.is_some(), "screens": screens})
}

/// Actions that carry more than their name.
fn handle(action: &str, msg: &Value) -> Value {
    match action {
        "list_screens" => list_screens(),
        "send_to_screen" | "restore_screen" => {
            let id = msg["screen"].as_str().unwrap_or("");
            let url = msg["url"].as_str().filter(|u| u.starts_with("http://") || u.starts_with("https://"));
            if action == "send_to_screen" && url.is_none() {
                return json!({"status": "error", "error": "Only web pages (http, https) can be sent"});
            }
            let sent = action == "send_to_screen";
            match kiosk_screens::send_page(id, url.filter(|_| sent), msg["sound"].as_bool().filter(|_| sent)) {
                Ok(()) => json!({"status": "ok", "action": action, "screen": id}),
                Err(e) => json!({"status": "error", "action": action, "error": e}),
            }
        }
        "media" => media(msg),
        _ => handle_action(action),
    }
}

// ---- the player in the extension's popup ----
// The popup's browser and the kiosk screen's each run their own host: the popup's asks the other one through a socket,
// and that one passes it on to its extension, which controls the page.

fn socket_path(id: &str) -> std::path::PathBuf {
    kiosk_screens::runtime_dir().join(format!("{}.sock", id))
}

/// What a kiosk screen plays, after doing `command` with it (null when nothing plays there).
fn media(msg: &Value) -> Value {
    let id = msg["screen"].as_str().unwrap_or("");
    if kiosk_screens::load().screen(id).is_none() {
        return json!({"status": "error", "action": "media", "error": format!("{} is not a kiosk screen", id)});
    }
    match msg["command"].as_str() {
        Some("sound") => kiosk_screens::hear(id, msg["value"] == true),
        Some("volume") if msg["value"].as_f64().is_some_and(|v| v > 0.0) => kiosk_screens::hear(id, true),
        _ => {}
    }
    let media = ask_screen(id, msg).map(|mut r| r["media"].take());
    json!({"status": "ok", "action": "media", "screen": id, "media": media, "sound": kiosk_screens::load().sound(id)})
}

fn ask_screen(id: &str, msg: &Value) -> Option<Value> {
    let mut s = UnixStream::connect(socket_path(id)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(4))).ok()?;
    writeln!(s, "{}", msg).ok()?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

/// Questions passed on to the extension, waiting for its answer.
static ASKED: Mutex<BTreeMap<u64, mpsc::Sender<Value>>> = Mutex::new(BTreeMap::new());

fn answered(msg: Value) {
    if let Some(tx) = msg["ask"].as_u64().and_then(|n| ASKED.lock().unwrap().remove(&n)) {
        let _ = tx.send(msg);
    }
}

/// In a kiosk screen's host: take the popup's questions.
fn serve_media(id: &str) {
    let path = socket_path(id);
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => return log::warn!("Kiosk screen {}: no player in the extension: {}", id, e),
    };
    std::thread::spawn(move || {
        for (n, mut s) in (0u64..).zip(listener.incoming().flatten()) {
            std::thread::spawn(move || -> Option<()> {
                let mut line = String::new();
                BufReader::new(&s).read_line(&mut line).ok()?;
                let mut msg: Value = serde_json::from_str(&line).ok()?;
                msg["ask"] = n.into();
                let (tx, rx) = mpsc::channel();
                ASKED.lock().unwrap().insert(n, tx);
                let sent = send_message(&msg).is_ok();
                let reply = rx.recv_timeout(Duration::from_secs(if sent { 3 } else { 0 }));
                ASKED.lock().unwrap().remove(&n);
                writeln!(s, "{}", reply.unwrap_or(Value::Null)).ok()
            });
        }
    });
}

/// The kiosk screen whose browser started this host: the nearest ancestor with a kiosk screen profile.
fn own_screen() -> Option<String> {
    let mut pid = std::os::unix::process::parent_id() as i32;
    for _ in 0..4 {
        if let Some(id) = kiosk_screens::screen_of_cmdline(&kiosk_screens::cmdline(pid)) {
            return Some(id);
        }
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", pid)).ok()?;
        // pid (comm) state ppid ...: comm may hold spaces, so count from the last ')'
        pid = stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()?;
    }
    None
}

/// Tell the screen's extension whether it is heard, and its page whenever the kiosk screens config asks for another one.
fn watch_screen(id: String) {
    std::thread::spawn(move || {
        let path = kiosk_screens::config_path();
        let mut stamp = None;
        let mut sound = None;
        loop {
            let now = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if now != stamp {
                stamp = now;
                let cfg = kiosk_screens::load();
                let want = cfg.page(&id);
                if cfg.screen(&id).is_some() {
                    if sound != Some(cfg.sound(&id)) {
                        sound = Some(cfg.sound(&id));
                        if send_message(&json!({"action": "sound", "on": sound})).is_err() {
                            return;
                        }
                    }
                    if kiosk_screens::shown_page(&id).as_deref() != Some(want.as_str()) {
                        log::info!("Kiosk screen {}: showing {}", id, want);
                        if send_message(&json!({"action": "navigate", "url": kiosk_screens::browser_url(&want)})).is_err() {
                            return;
                        }
                        kiosk_screens::set_shown_page(&id, &want);
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    });
}

/// What a kiosk screen's extension needs to know first: its screen, and the page it shows.
fn screen_hello(id: &str) -> Value {
    json!({"status": "ok", "action": "screen_hello", "screen": id, "controls": kiosk_screens::shows_controls(id), "page": kiosk_screens::load().page(id)})
}

pub fn main() -> i32 {
    log::info!("SUIT Kiosk Host started (PID {})", std::process::id());
    let mut marker = None;
    while let Some(msg) = read_message() {
        let action = msg["action"].as_str().unwrap_or("");
        if action == "media_reply" {
            answered(msg);
            continue;
        }
        let reply = if action == "screen_hello" {
            match own_screen() {
                Some(id) if marker.is_none() => {
                    let m = kiosk_screens::runtime_dir().join(format!("{}.host", id));
                    let _ = super::util::write_file(&m, &std::process::id().to_string());
                    marker = Some(m);
                    watch_screen(id.clone());
                    serve_media(&id);
                    screen_hello(&id)
                }
                Some(id) => screen_hello(&id),
                None => json!({"status": "error", "error": "not a kiosk screen browser"}),
            }
        } else {
            handle(action, &msg)
        };
        if send_message(&reply).is_err() {
            break;
        }
    }
    if let Some(m) = marker {
        let _ = std::fs::remove_file(m);
    }
    log::info!("SUIT Kiosk Host exiting (PID {})", std::process::id());
    0
}
