//! The wish history page: consent, the saved records and fetching new ones.

use std::sync::Arc;

use super::gacha::{Snapshot, Summary};
use crate::prelude::*;

/// The pool being asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GachaProgress {
    pub id: u32,
    pub current: usize,
    pub total: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GachaProgressChanged {
    pub busy: bool,
    pub progress: Option<GachaProgress>,
}

/// Sent while records are fetched, and once more when that ended.
pub static GACHA_PROGRESS: Topic<GachaProgressChanged> = Topic::new();

/// What the page shows. Only `authorized` is set before the user agreed.
#[derive(Clone, Debug, Default)]
pub struct GachaState {
    pub authorized: bool,
    pub busy: bool,
    pub progress: Option<GachaProgress>,
    pub url: String,
    /// The log the address came from.
    pub source_path: Option<PathBuf>,
    pub snapshot: Option<Arc<Snapshot>>,
    pub summary: Option<Arc<Summary>>,
    pub warning: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GachaExport {
    Url,
    Json,
    Report,
}

pub fn state() -> GachaState {
    todo!()
}

pub fn authorize(_accepted: bool) -> Result<GachaState> {
    todo!()
}

pub fn revoke() {
    todo!()
}

pub fn extract() -> Result<GachaState> {
    todo!()
}

pub fn choose_folder() -> Result<Option<GachaState>> {
    todo!()
}

pub fn choose_log() -> Result<Option<GachaState>> {
    todo!()
}

pub fn fetch(_url: &str) -> Result<GachaState> {
    todo!()
}

pub fn cancel() {
    todo!()
}

pub fn import() -> Result<Option<GachaState>> {
    todo!()
}

pub fn address(_url: &str) -> Result<String> {
    todo!()
}

pub fn export(_format: GachaExport, _url: &str) -> Result<Option<PathBuf>> {
    todo!()
}
