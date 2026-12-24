//! Endfield's HDR: Windows Auto HDR, RenoDX on EFMI's DX11 runtime, or the HDR10 output of EFMR. They
//! exclude each other.

use crate::prelude::*;

/// What starts the game and loads the Mods.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launcher {
    Efmi,
    Efmr,
    /// The game alone, or beside loaders that are neither.
    Other,
}

/// Called before a launch: fails when RenoDX is chosen and this launch could not run it.
pub fn prepare_launch(_launcher: Launcher) -> Result<()> {
    todo!()
}

/// What a launch with EFMI loads ahead of the runtime: ReShade has to be there before the game makes
/// its device.
pub fn libraries() -> Vec<PathBuf> {
    todo!()
}

/// What to say about the chosen HDR output when a launch goes without it: RenoDX loads only with EFMI,
/// EFMR's own HDR only when EFMR starts the game.
pub fn skipped(_launcher: Launcher) -> Option<String> {
    todo!()
}
