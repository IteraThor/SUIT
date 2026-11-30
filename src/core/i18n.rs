//! UI language. Source strings are English; `tr()` looks them up in the German table.
//!
//! The choice is kept in ~/.config/suit/settings.json. English is the default.
use std::sync::LazyLock;
use std::collections::HashMap;
use std::sync::RwLock;

pub const LANGUAGES: [&str; 2] = ["en", "de"];
pub const DEFAULT_LANGUAGE: &str = "en";

static DE: LazyLock<HashMap<String, String>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../data/i18n_de.json")).unwrap_or_default());

static LANGUAGE: RwLock<Option<String>> = RwLock::new(None);

pub fn get_language() -> String {
    if let Some(l) = LANGUAGE.read().unwrap().clone() {
        return l;
    }
    let lang = super::settings::get("language")
        .as_ref()
        .and_then(|v| v.as_str())
        .filter(|l| LANGUAGES.contains(l))
        .unwrap_or(DEFAULT_LANGUAGE)
        .to_string();
    *LANGUAGE.write().unwrap() = Some(lang.clone());
    lang
}

pub fn set_language(lang: &str) -> anyhow::Result<()> {
    if !LANGUAGES.contains(&lang) {
        anyhow::bail!("Unsupported language: {}", lang);
    }
    *LANGUAGE.write().unwrap() = Some(lang.to_string());
    super::settings::set("language", lang.into());
    Ok(())
}

/// Translate an English UI string into the active language (unknown strings stay English).
pub fn tr(text: &str) -> String {
    if text.is_empty() || get_language() == "en" {
        return text.to_string();
    }
    DE.get(text).cloned().unwrap_or_else(|| text.to_string())
}

/// `tr()` followed by named `{field}` substitution.
pub fn trf(text: &str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
    super::util::fmt(&tr(text), args)
}
