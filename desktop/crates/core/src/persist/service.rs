//! Remembering the values of Mod variables for the games of this manager.

use crate::prelude::*;

#[derive(Clone, Debug)]
pub struct PrepareOptions {
    /// Mods that were just installed and have to be read.
    pub dirs: Vec<PathBuf>,
    /// Write the files the loader includes. Off while folders are about to be renamed.
    pub publish: bool,
}

impl Default for PrepareOptions {
    fn default() -> Self {
        Self { dirs: Vec::new(), publish: true }
    }
}

/// Saves what the game wrote since and gets the loader's files ready.
pub fn prepare(_game_id: &str, _options: PrepareOptions) -> Result<()> {
    todo!()
}
