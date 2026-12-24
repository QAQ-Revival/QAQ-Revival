//! Settings > Texture memory: scans the Mods of a game's loaders, compares the estimate with the
//! graphics card and runs backed-up conversions.
//!
//! A page names textures from the last scan. Only those the scan judged convertible, inside a
//! loader's Mod folder, are ever written.

use super::{
    gpu_memory::GpuMemory,
    optimize::{ConverterStatus, Restored, RunSummary},
    scan::{CharacterUse, ModUse, Problems, Scope, Steps, Texture, Totals},
};
use crate::prelude::*;

/// Sent for every file a conversion reaches.
pub static TEXTURES_PROGRESS: Topic<TextureProgress> = Topic::new();

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureProgress {
    pub game_id: String,
    pub run_id: String,
    pub done: usize,
    pub total: usize,
    /// The file being converted, nothing at the end.
    pub current: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct TextureReport {
    pub scope: Scope,
    pub duration_ms: u64,
    pub totals: Totals,
    pub problems: Problems,
    /// The characters and Mods that take the most.
    pub by_character: Vec<CharacterUse>,
    pub by_mod: Vec<ModUse>,
    /// The marked textures, convertible ones first.
    pub items: Vec<Texture>,
    /// How many more marked textures there are than `items` holds.
    pub truncated: usize,
    pub gpu: Option<GpuMemory>,
    pub converter: ConverterStatus,
    pub runs: Vec<RunSummary>,
}

pub fn scan(_game_id: &str, _scope: Scope) -> Result<TextureReport> {
    todo!()
}

/// Converts textures of the last scan. `steps` decides again what becomes of each.
pub fn optimize(_game_id: &str, _paths: &[PathBuf], _steps: Steps) -> Result<(RunSummary, Vec<RunSummary>)> {
    todo!()
}

/// Stops the conversion under way, which puts back what it changed. False when there is none.
pub fn cancel() -> bool {
    todo!()
}

/// Puts the originals of a run back. Returns the runs left.
pub fn restore(_game_id: &str, _run_id: &str) -> Result<(Restored, Vec<RunSummary>)> {
    todo!()
}

/// Deletes the originals of a run. Returns the runs left.
pub fn discard(_game_id: &str, _run_id: &str) -> Result<Vec<RunSummary>> {
    todo!()
}
