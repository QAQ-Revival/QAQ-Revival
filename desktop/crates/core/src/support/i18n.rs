//! Translations. The texts live in the same JSON files the JavaScript manager used:
//! nested objects addressed as `file.section.key`, with `{{name}}` placeholders.

use serde_json::Value;
use std::{
    collections::HashMap,
    fmt::Display,
    sync::{LazyLock, RwLock},
};

use super::events::Topic;

pub const DEFAULT_LANGUAGE: &str = "zh-CN";

pub static LANGUAGE_CHANGED: Topic<String> = Topic::new();

type Texts = HashMap<String, String>;

macro_rules! locale {
    ($language:literal: $($file:literal),* $(,)?) => {
        [$(($file, include_str!(concat!("../../../../../app/src/shared/i18n/locales/", $language, "/", $file, ".json")))),*]
    };
}

fn load(files: &[(&str, &str)]) -> Texts {
    fn flatten(prefix: &str, value: &Value, texts: &mut Texts) {
        match value {
            Value::Object(entries) => {
                for (key, value) in entries {
                    let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
                    flatten(&path, value, texts);
                }
            }
            Value::String(text) if !text.is_empty() => {
                texts.insert(prefix.to_owned(), text.clone());
            }
            _ => {}
        }
    }
    let mut texts = Texts::new();
    for (name, source) in files {
        match serde_json::from_str(source) {
            Ok(value) => flatten(name, &value, &mut texts),
            Err(error) => log::error!("translation {name}: {error}"),
        }
    }
    texts
}

/// The Electron catalogues use the old desktop names. Only adapt their templates, never
/// substituted paths, Mod names, QAQ accounts or environment variables like QAQR_DEVKIT_PATH.
fn shared(files: &[(&str, &str)]) -> Texts {
    let mut texts = load(files);
    let names = regex::Regex::new(r"\b(?:QAQ-Revival|QAQR|QAQ)\b").expect("valid product names");
    for (key, text) in &mut texts {
        if text.contains("QAQ") && key != "backend.market.install.loginRequired" {
            *text = names.replace_all(text, crate::APP_NAME).into_owned();
        }
    }
    texts
}

fn texts(language: &str) -> &'static Texts {
    static CHINESE: LazyLock<Texts> = LazyLock::new(|| {
        let mut texts = shared(&locale!("zh-CN":
            "common", "capabilities", "navigation", "settings", "characters", "mods", "downloads",
            "market", "games", "native", "backend", "overlay", "gacha", "arknights"));
        // Settings span several shared catalogues. Keep the keys used by pages, search and the overlay in sync.
        texts.extend(load(&[
            ("desktop", include_str!("../../../../locales/zh-CN/desktop.json")),
            ("", include_str!("../../../../locales/zh-CN/settings.json")),
        ]));
        texts
    });
    static ENGLISH: LazyLock<Texts> = LazyLock::new(|| {
        shared(&locale!("en":
            "common", "capabilities", "navigation", "settings", "characters", "mods", "downloads",
            "market", "games", "native", "backend", "overlay", "gacha", "arknights"))
    });
    match language {
        "en" => &ENGLISH,
        _ => &CHINESE,
    }
}

static CURRENT: RwLock<&'static str> = RwLock::new(DEFAULT_LANGUAGE);

/// The languages offered in settings, each under its own name. English texts are incomplete and stay hidden, as before.
pub fn available() -> Vec<(&'static str, String)> {
    vec![(DEFAULT_LANGUAGE, "简体中文".to_owned())]
}

pub fn language() -> &'static str {
    *CURRENT.read().unwrap()
}

/// Selects a language, or the default one when it is not offered.
pub fn set_language(code: &str) {
    let code = available().iter().map(|item| item.0).find(|item| *item == code).unwrap_or(DEFAULT_LANGUAGE);
    *CURRENT.write().unwrap() = code;
    LANGUAGE_CHANGED.emit(code.to_owned());
}

fn text(key: &str) -> Option<&'static str> {
    let current = language();
    let found = texts(current).get(key);
    match (found, current) {
        (None, code) if code != DEFAULT_LANGUAGE => texts(DEFAULT_LANGUAGE).get(key),
        _ => found,
    }
    .map(String::as_str)
}

pub fn exists(key: &str) -> bool {
    text(key).is_some()
}

/// Looks a text up and fills its placeholders. An unknown key is returned as it is.
/// Code calls it through [`t!`](crate::t).
pub fn translate(key: &str, values: &[(&str, &dyn Display)]) -> String {
    let Some(text) = text(key) else {
        log::warn!("missing translation: {key}");
        return key.to_owned();
    };
    if values.is_empty() || !text.contains("{{") {
        return text.to_owned();
    }
    let mut output = String::with_capacity(text.len() + 32);
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        output.push_str(&rest[..start]);
        let Some(length) = rest[start..].find("}}") else { break };
        let name = rest[start + 2..start + length].trim();
        match values.iter().find(|value| value.0 == name) {
            Some((_, value)) => output.push_str(&value.to_string()),
            None => output.push_str(&rest[start..start + length + 2]),
        }
        rest = &rest[start + length + 2..];
    }
    output.push_str(rest);
    output
}

/// `t!("mods.import.done", count = 3)` is the counterpart of `t("mods.import.done", { count: 3 })`.
/// The key may be any expression that derefs to `str`.
#[macro_export]
macro_rules! t {
    ($key:expr $(,)?) => {
        $crate::support::i18n::translate(&$key, &[])
    };
    ($key:expr, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::support::i18n::translate(&$key, &[$((stringify!($name), &$value as &dyn ::std::fmt::Display)),+])
    };
}

#[cfg(test)]
mod tests {
    #[test]
    fn desktop_name_does_not_change_identifiers_or_user_text() {
        let detail = r"D:\QAQ-Revival\QAQR";
        let advice = crate::t!("backend.developer.access.developerKitMissingAdvice", detail = detail);
        assert!(advice.contains("QAQR_DEVKIT_PATH") && advice.contains(detail));
        assert!(crate::t!("backend.market.install.loginRequired").contains("QAQ 账号"));
        assert!(crate::t!("games.launch.efmrHint").contains(crate::APP_NAME));
        assert!(crate::t!("settings.updates.automaticLabel").contains(crate::APP_NAME));
    }

    #[test]
    fn texts_resolve_and_fill() {
        assert_eq!(crate::t!("common.actions.cancel"), "取消");
        assert_eq!(crate::t!("no.such.key"), "no.such.key");
        assert!(!crate::t!("backend.index.installationWritableAdvice", reason = "磁盘已满").contains("{{"));
    }
}
