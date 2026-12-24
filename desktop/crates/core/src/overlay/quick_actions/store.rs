//! The list of Mods a pause switched off, `overlay-quick-restore.json`.

use std::{collections::BTreeMap, fs, io::{ErrorKind, Write}, path::PathBuf};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

/// A Mod a pause switched off.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PausedMod {
    pub character_name: String,
    pub mod_name: String,
    /// Known only in games with several primary loaders.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Entry {
    pub since: String,
    /// Missing in lists of older versions, which cannot be restored before the player names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_loader: Option<String>,
    pub mods: Vec<PausedMod>,
    /// A restore at the start of the manager left these.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub interrupted: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct GameRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all: Option<Entry>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub characters: BTreeMap<String, Entry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot<'a> {
    All,
    Character(&'a str),
}

impl GameRecord {
    pub fn entry(&self, slot: Slot) -> Option<&Entry> {
        match slot {
            Slot::All => self.all.as_ref(),
            Slot::Character(name) => self.characters.get(name),
        }
    }
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.all.iter().chain(self.characters.values())
    }
}

const FILE_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Snapshots {
    version: u32,
    games: BTreeMap<String, GameRecord>,
}

/// The Mods each pause switched off, by game. The file exists only while something is paused.
pub(super) struct Store {
    file: PathBuf,
}

impl Store {
    pub fn new(file: PathBuf) -> Self {
        Self { file }
    }

    fn read(&self) -> Result<Snapshots> {
        let bytes = match fs::read(&self.file) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(Snapshots { version: FILE_VERSION, games: BTreeMap::new() });
            }
            bytes => bytes?,
        };
        let data: Snapshots = serde_json::from_slice(&bytes).with_context(|| self.file.display().to_string())?;
        ensure!(data.version == FILE_VERSION, "Unsupported quick restore file: {}", self.file.display());
        Ok(data)
    }

    pub fn games(&self) -> Result<BTreeMap<String, GameRecord>> {
        Ok(self.read()?.games)
    }

    pub fn game(&self, game_id: &str) -> Result<GameRecord> {
        Ok(self.read()?.games.remove(game_id).unwrap_or_default())
    }

    /// `None` removes the entry.
    pub fn set(&self, game_id: &str, slot: Slot, entry: Option<Entry>) -> Result<()> {
        let mut data = self.read()?;
        let record = data.games.entry(game_id.to_owned()).or_default();
        match (slot, entry) {
            (Slot::All, entry) => record.all = entry,
            (Slot::Character(name), Some(entry)) => {
                record.characters.insert(name.to_owned(), entry);
            }
            (Slot::Character(name), None) => {
                record.characters.remove(name);
            }
        }
        data.games.retain(|_, record| *record != GameRecord::default());
        self.write(&data)
    }

    /// The list has to be on the disk before the first Mod is switched off.
    fn write(&self, data: &Snapshots) -> Result<()> {
        if data.games.is_empty() {
            return match fs::remove_file(&self.file) {
                Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
                _ => Ok(()),
            };
        }
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        let temporary = self.file.with_extension(format!("json.{}.tmp", uuid::Uuid::new_v4()));
        let result = (|| -> Result<()> {
            let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temporary)?;
            file.write_all(serde_json::to_string_pretty(data)?.as_bytes())?;
            file.sync_all()?;
            drop(file);
            Ok(fs::rename(&temporary, &self.file)?)
        })();
        let _ = fs::remove_file(&temporary);
        result
    }
}
