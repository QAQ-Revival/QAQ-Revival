//! What the interface remembers, the renderer's `localStorage`.
//!
//! Keys and values keep the names and the text form they had there, so a preference reads the
//! same in both managers. The first start copies them out of Chromium's storage.

use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock, PoisonError},
};

use serde::{Serialize, de::DeserializeOwned};

use super::{json_store, paths};

type Entries = BTreeMap<String, String>;

fn file() -> std::path::PathBuf {
    paths::profile_dir().join("interface.json")
}

fn entries() -> &'static Mutex<Entries> {
    static ENTRIES: OnceLock<Mutex<Entries>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let entries = if file().exists() {
            json_store::read(&file()).unwrap_or_default()
        } else {
            let entries = super::chromium_storage::read_local_storage().unwrap_or_else(|error| {
                log::warn!("interface preferences were not migrated: {error:#}");
                Entries::new()
            });
            save(&entries);
            entries
        };
        Mutex::new(entries)
    })
}

fn save(entries: &Entries) {
    if let Err(error) = json_store::write(&file(), entries) {
        log::error!("interface preferences were not saved: {error:#}");
    }
}

pub fn get(key: &str) -> Option<String> {
    entries().lock().unwrap_or_else(PoisonError::into_inner).get(key).cloned()
}

pub fn set(key: &str, value: impl Into<String>) {
    let value = value.into();
    let mut entries = entries().lock().unwrap_or_else(PoisonError::into_inner);
    if entries.get(key) != Some(&value) {
        entries.insert(key.to_owned(), value);
        save(&entries);
    }
}

pub fn remove(key: &str) {
    let mut entries = entries().lock().unwrap_or_else(PoisonError::into_inner);
    if entries.remove(key).is_some() {
        save(&entries);
    }
}

pub fn keys() -> Vec<String> {
    entries().lock().unwrap_or_else(PoisonError::into_inner).keys().cloned().collect()
}

/// `localStorage` booleans are the texts `true` and `false`.
pub fn flag(key: &str, default: bool) -> bool {
    match get(key).as_deref() {
        Some("true") => true,
        Some("false") => false,
        _ => default,
    }
}

pub fn set_flag(key: &str, value: bool) {
    set(key, value.to_string());
}

/// Reads a value stored with `JSON.stringify`.
pub fn json<T: DeserializeOwned>(key: &str) -> Option<T> {
    serde_json::from_str(&get(key)?).ok()
}

pub fn set_json(key: &str, value: &impl Serialize) {
    match serde_json::to_string(value) {
        Ok(text) => set(key, text),
        Err(error) => log::error!("preference {key}: {error}"),
    }
}
