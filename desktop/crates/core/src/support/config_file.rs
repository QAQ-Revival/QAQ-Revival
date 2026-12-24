//! Reading, repairing and saving `config.json`.

use std::{
    ffi::OsStr,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use chrono::{SecondsFormat, Utc};
use serde_json::{Map, Value, json};

use super::{
    config::{Config, Fields},
    js, json_store,
    logger::{self, Area, Level},
    operation_log, paths,
};
use crate::{net::qaqm, runtime::managed_paths};

const NOT_SAME_DEVICE: i32 = 17;

fn beside(file: &Path, suffix: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// The command that means the key helper built into the manager. The Electron manager finds the
/// same text in the shared file and runs its own helper for it.
fn helper_command(arguments: &str) -> String {
    format!("\"{}\" {arguments}", paths::resources_dir().join("QaqrKeyHelper.exe").display())
}

fn defaults() -> Map<String, Value> {
    let Value::Object(fields) = json!({
        "language": "zh-CN",
        "modsPath": "",
        "gamePath": "",
        "loaderPath": "",
        "efmiPath": "",
        "xxmiPath": "",
        "serverUrl": qaqm::DEFAULT_SERVER_URL,
        "characterUsage": {},
        "pinnedMods": {},
        "characterSectionsByGame": {},
        "characterSkinCatalogIdentityByGame": {},
        "activeSkinId": null,
        "games": [],
        "activeGameId": null,
        "closeBehavior": "ask",
        "uiZoom": 1,
        "modMarketCardSize": 100,
        "modDownloadImageRatio": "4:3",
        "compatibilityMode": false,
        "compatibilityLevel": 0,
        "overlayAutoReloadEnabled": true,
        "overlayPresetAutoReloadEnabled": true,
        "overlayClickableHotkeysEnabled": true,
        "overlayHotkey": "Alt+F",
        "overlayWindowScale": 1,
        "persistBridgeEnabled": false,
        "persistBridgeTracking": {},
        "overlayAutoReloadCommand": helper_command("f10"),
        "overlayHotkeyCommandTemplate": helper_command("hotkey \"{hotkeyBase64}\""),
    }) else {
        unreachable!("an object literal")
    };
    fields
}

/// The saved fields over the defaults, which come first in the file.
fn over_defaults(mut saved: Map<String, Value>) -> Config {
    let server = qaqm::normalize_persisted_server_url(saved.get("serverUrl").and_then(Value::as_str).unwrap_or_default());
    if server.is_empty() {
        saved.shift_remove("serverUrl");
    } else {
        saved.insert("serverUrl".into(), server.into());
    }
    for name in ["overlayAutoReloadCommand", "overlayHotkeyCommandTemplate"] {
        if saved.get(name).and_then(Value::as_str).is_none_or(|command| command.trim().is_empty()) {
            saved.shift_remove(name);
        }
    }
    let mut fields = defaults();
    fields.extend(saved);
    Config(fields)
}

fn read(file: &Path) -> Option<Map<String, Value>> {
    if !file.exists() && !beside(file, ".copying").exists() {
        return None;
    }
    match json_store::read::<Value>(file) {
        Ok(Value::Object(fields)) => Some(fields),
        Ok(_) => None,
        Err(error) => {
            log::error!("{error:#}");
            None
        }
    }
}

/// The saved configuration over the defaults, or the backup when the file is damaged.
pub(super) fn load() -> Config {
    load_from(&super::config::file())
}

fn load_from(file: &Path) -> Config {
    if let Some(saved) = read(file) {
        return over_defaults(saved);
    }
    if file.exists() {
        let stamp = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true).replace([':', '.'], "-");
        let copy = beside(file, &format!(".corrupt-{stamp}"));
        match fs::copy(file, &copy) {
            Ok(_) => log::warn!("[Config] The damaged file was copied to {}", copy.display()),
            Err(error) => log::warn!("[Config] The damaged file could not be copied: {error}"),
        }
    }
    let backup = beside(file, ".bak");
    let Some(saved) = read(&backup) else { return Config(defaults()) };
    log::warn!("[Config] The file could not be read; its backup is used");
    let _ = fs::copy(&backup, file);
    over_defaults(saved)
}

pub(super) fn save(config: &mut Config) -> Result<()> {
    save_to(&super::config::file(), config)
}

fn save_to(file: &Path, config: &mut Config) -> Result<()> {
    let result = replace(file, config);
    if let Err(error) = &result {
        logger::event(Area::Settings, Level::Error, "config.json", format!("{error:#}"));
        let _ = fs::remove_file(beside(file, ".tmp"));
    }
    result.with_context(|| crate::t!("backend.ipc.settings.saveSettingsFailed"))
}

fn replace(file: &Path, config: &mut Config) -> Result<()> {
    let mappings = managed_paths::read_mappings(paths::data_root());
    managed_paths::remap_fields(&mut config.0, &mappings);
    let contents = js::stringify_pretty(&config.0);
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let temporary = beside(file, ".tmp");
    let mut output = fs::File::create(&temporary)?;
    output.write_all(contents.as_bytes())?;
    let _ = output.sync_all();
    drop(output);

    let previous = fs::read_to_string(file).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).map(|mut previous| {
        managed_paths::remap_managed_paths(&mut previous, &mappings);
        let _ = fs::write(beside(file, ".bak"), js::stringify_pretty(&previous));
        previous
    });
    match fs::rename(&temporary, file) {
        Err(error) if error.raw_os_error() == Some(NOT_SAME_DEVICE) => json_store::write_text(file, &contents)?,
        result => result?,
    }
    if let Some(previous) = previous {
        let changes = operation_log::configuration_diff(&previous, &Value::Object(config.0.clone()));
        if let Some(first) = changes.first() {
            logger::event(Area::Settings, Level::Info, &first.field, &changes);
        }
    }
    Ok(())
}

pub(super) fn initialize() -> Result<Config> {
    let (profile, data) = (paths::profile_dir(), paths::data_root());
    fs::create_dir_all(profile).with_context(|| profile.display().to_string())?;
    if let Some(old) = profile.parent().map(|parent| parent.join("modmanager")) {
        migrate_v3(&old, profile);
    }
    let mut config = load();
    let mappings = managed_paths::read_mappings(data);
    if managed_paths::remap_fields(&mut config.0, &mappings) > 0 {
        save(&mut config)?;
    }
    for (file, error) in managed_paths::repair_runtime_files(profile, data, &mappings, None).errors {
        log::warn!("Runtime path migration deferred: {}: {error}", file.display());
    }
    let file = super::config::file();
    if config.number("persistBridgeSettingsVersion") != Some(1.) && file.exists() {
        let backup = beside(&file, ".before-per-game-persist.bak");
        if !backup.exists() {
            fs::copy(&file, backup)?;
        }
    }
    if config.text("clientId").is_empty() {
        config.set("clientId", uuid::Uuid::new_v4().to_string());
        save(&mut config)?;
    }
    Ok(config)
}

/// Takes over the profile of version 3, once.
fn migrate_v3(old: &Path, profile: &Path) {
    let (flag, config) = (profile.join(".v3-migrated"), profile.join("config.json"));
    if flag.exists() || !old.join("config.json").exists() {
        return;
    }
    let now = || Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let in_use = |fields: Map<String, Value>| fields.get("modsPath").and_then(Value::as_str).is_some_and(|path| !path.trim().is_empty());
    if json_store::read::<Map<String, Value>>(&config).is_ok_and(in_use) {
        let _ = fs::write(flag, now());
        return;
    }
    let copy_new = |from: &Path, to: &Path| -> io::Result<()> {
        if from.is_file() && !to.exists() { fs::copy(from, to).map(|_| ()) } else { Ok(()) }
    };
    let migrate = || -> io::Result<()> {
        fs::copy(old.join("config.json"), &config)?;
        for name in ["presets.json", "hotkeys.json", "skin-config.json", "mod-market-cache.json"] {
            copy_new(&old.join(name), &profile.join(name))?;
        }
        for name in ["images", "cloud-backgrounds"] {
            let Ok(entries) = fs::read_dir(old.join(name)) else { continue };
            fs::create_dir_all(profile.join(name))?;
            for entry in entries {
                let entry = entry?;
                copy_new(&entry.path(), &profile.join(OsStr::new(name)).join(entry.file_name()))?;
            }
        }
        Ok(())
    };
    let outcome = match migrate() {
        Ok(()) => now(),
        Err(error) => {
            log::error!("[Migration] {error}");
            format!("error: {error}")
        }
    };
    let _ = fs::write(flag, outcome);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_file_reads_back_with_unknown_fields_and_javascript_numbers() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("config.json");
        fs::write(&file, r#"{"future":{"a":[]},"uiZoom":1.25,"serverUrl":"http://129.211.14.231:3000","overlayAutoReloadCommand":"\"D:\\Old\\QaqrKeyHelper.exe\" f10"}"#).unwrap();
        let mut config = load_from(&file);
        assert_eq!(config.text("serverUrl"), "https://qaqm.top");
        assert_eq!(config.text("overlayAutoReloadCommand"), "\"D:\\Old\\QaqrKeyHelper.exe\" f10");
        assert!(config.text("overlayHotkeyCommandTemplate").ends_with("QaqrKeyHelper.exe\" hotkey \"{hotkeyBase64}\""));
        config.set("overlayWindowScale", 2.0);
        save_to(&file, &mut config).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("{\n  \"language\": \"zh-CN\",\n  \"modsPath\": \"\","), "{text}");
        assert!(text.contains("\n  \"overlayWindowScale\": 2,\n") && text.contains("\n  \"uiZoom\": 1.25,\n"), "{text}");
        assert!(text.ends_with("\n  \"future\": {\n    \"a\": []\n  }\n}"), "{text}");
        assert_eq!(load_from(&file), Config(serde_json::from_str(&text).unwrap()));
    }

    #[test]
    fn a_damaged_file_is_kept_and_its_backup_used() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("config.json");
        let mut config = load_from(&file);
        assert_eq!(config.text("closeBehavior"), "ask");
        for zoom in [0.8, 0.9] {
            config.set("uiZoom", zoom);
            save_to(&file, &mut config).unwrap();
        }
        fs::write(&file, "{\"uiZoom\":").unwrap();
        assert_eq!(load_from(&file).number("uiZoom"), Some(0.8));
        assert_eq!(load_from(&file).number("uiZoom"), Some(0.8), "the backup was put in place");
        let kept = fs::read_dir(folder.path()).unwrap().flatten().filter(|entry| entry.file_name().to_string_lossy().contains(".corrupt-"));
        assert_eq!(kept.count(), 1);
    }

    #[test]
    fn version_3_is_taken_over_once_and_never_over_a_profile_in_use() {
        let root = tempfile::tempdir().unwrap();
        let (old, profile) = (root.path().join("modmanager"), root.path().join("QAQ-Revival"));
        fs::create_dir_all(old.join("images")).unwrap();
        fs::create_dir_all(&profile).unwrap();
        fs::write(old.join("config.json"), r#"{"modsPath":"D:\\Mods"}"#).unwrap();
        fs::write(old.join("images/a.png"), "a").unwrap();
        migrate_v3(&old, &profile);
        assert_eq!(load_from(&profile.join("config.json")).text("modsPath"), "D:\\Mods");
        assert!(profile.join("images/a.png").exists());
        fs::write(old.join("config.json"), r#"{"modsPath":"E:\\Mods"}"#).unwrap();
        fs::remove_file(profile.join(".v3-migrated")).unwrap();
        migrate_v3(&old, &profile);
        assert_eq!(load_from(&profile.join("config.json")).text("modsPath"), "D:\\Mods");
    }
}
