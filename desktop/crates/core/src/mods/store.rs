//! `data\Manager\mods.sqlite`: what the manager keeps about each Mod outside its folder.
//!
//! Rows belong to an *owner*, the Mod's folder without `DISABLED_` (see [`owner`]), so switching a
//! Mod changes nothing here. The Electron manager reads and writes the same file.
//!
//! Every thread may call these functions. Calls made inside [`transaction`] on the same thread
//! belong to it, whichever module makes them.

use rusqlite::Connection;

use crate::prelude::*;

/// A value of the `preferences` table. Numbers are stored as SQLite reals.
#[derive(Clone, Debug, PartialEq)]
pub enum StoreValue {
    /// Setting this removes the field.
    Null,
    Text(String),
    Number(f64),
    Bytes(Vec<u8>),
}

/// The folder of the database, `data\Manager`.
pub fn directory() -> PathBuf {
    paths::data_root().join("Manager")
}

/// Runs statements on the shared database. Prefer the typed functions below.
pub fn with<R>(_action: impl FnOnce(&Connection) -> Result<R>) -> Result<R> {
    todo!()
}

/// All or nothing. Inside another transaction of this thread it is part of that one.
pub fn transaction<R>(_action: impl FnOnce() -> Result<R>) -> Result<R> {
    todo!()
}

/// Closes the idle connections, so that the folder can be moved. The next call opens it again.
pub fn close() {
    todo!()
}

/// `data/...` for a folder below the data root and the full path for any other, in lower case
/// with forward slashes.
pub fn location(_dir: &Path) -> String {
    todo!()
}

/// The key a Mod folder's rows are kept under: its [`location`] without the `DISABLED_` prefix.
pub fn owner(_dir: &Path) -> String {
    todo!()
}

pub fn get(_owner: &str, _field: &str) -> Result<Option<StoreValue>> {
    todo!()
}

/// The field when it holds text.
pub fn text(_owner: &str, _field: &str) -> Result<Option<String>> {
    todo!()
}

/// The field parsed as JSON. Nothing when it is missing or of another shape.
pub fn json<T: serde::de::DeserializeOwned>(_owner: &str, _field: &str) -> Option<T> {
    todo!()
}

/// Sets a field; [`StoreValue::Null`] or a `None` removes it.
pub fn set(_owner: &str, _field: &str, _value: impl Into<StoreValue>) -> Result<()> {
    todo!()
}

pub fn set_json(_owner: &str, _field: &str, _value: &impl Serialize) -> Result<()> {
    todo!()
}

/// Lets the rows follow a folder that moved within one Mod library. Between libraries use
/// [`relocate_mod`](crate::persist::relocate::relocate_mod).
pub fn move_owner(_from: &Path, _to: &Path) -> Result<()> {
    todo!()
}

/// The SHA-256 of the bytes in lower-case hexadecimal.
pub fn digest(_bytes: &[u8]) -> String {
    todo!()
}

/// Keeps a file's bytes under `owner` and `name`, once per content, and returns their hash.
pub fn archive(_owner: &str, _name: &str, _bytes: &[u8]) -> Result<String> {
    todo!()
}

pub fn save_bytes(_bytes: &[u8]) -> Result<String> {
    todo!()
}

/// The bytes [`save_bytes`] or [`archive`] returned this hash for, checked against it.
pub fn load_bytes(_hash: &str) -> Result<Vec<u8>> {
    todo!()
}

impl From<&str> for StoreValue {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for StoreValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<f64> for StoreValue {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<i32> for StoreValue {
    fn from(value: i32) -> Self {
        Self::Number(value.into())
    }
}

impl From<Vec<u8>> for StoreValue {
    fn from(value: Vec<u8>) -> Self {
        Self::Bytes(value)
    }
}

impl From<&[u8]> for StoreValue {
    fn from(value: &[u8]) -> Self {
        Self::Bytes(value.to_vec())
    }
}

impl<T: Into<StoreValue>> From<Option<T>> for StoreValue {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Null, Into::into)
    }
}

impl StoreValue {
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }
    pub fn as_number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            _ => None,
        }
    }
    pub fn into_bytes(self) -> Option<Vec<u8>> {
        match self {
            Self::Bytes(bytes) => Some(bytes),
            _ => None,
        }
    }
}
