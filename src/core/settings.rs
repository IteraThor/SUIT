//! SUIT's own preferences, kept in ~/.config/suit/settings.json (language, update check on start).
use serde_json::{Map, Value};
use std::path::PathBuf;

pub fn path() -> PathBuf {
    super::util::home().join(".config").join("suit").join("settings.json")
}

fn read() -> Map<String, Value> {
    match std::fs::read_to_string(path()) {
        Ok(s) => match serde_json::from_str::<Value>(&s) {
            Ok(Value::Object(m)) => m,
            _ => Default::default(),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Default::default(),
        Err(e) => {
            log::error!("Failed reading {}: {}", path().display(), e);
            Default::default()
        }
    }
}

pub fn get(key: &str) -> Option<Value> {
    read().remove(key)
}

pub fn get_bool(key: &str, default: bool) -> bool {
    get(key).and_then(|v| v.as_bool()).unwrap_or(default)
}

pub fn set(key: &str, value: Value) {
    let mut s = read();
    s.insert(key.into(), value);
    let p = path();
    if let Err(e) = super::util::write_file(&p, &serde_json::to_string_pretty(&s).unwrap()) {
        log::error!("Failed saving {} to {}: {}", key, p.display(), e);
    }
}
