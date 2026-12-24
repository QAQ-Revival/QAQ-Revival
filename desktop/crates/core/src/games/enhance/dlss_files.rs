//! What a game's own folder says about DLSS, and the DLSS 5 model a user supplies.

use crate::prelude::*;

/// NVIDIA's DLSS libraries below a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DlssFiles {
    pub upscaling: Option<PathBuf>,
    pub ray_reconstruction: Option<PathBuf>,
    pub frame_generation: Option<PathBuf>,
    pub neural_rendering: Option<PathBuf>,
}

pub fn find_dlss(_root: &Path) -> DlssFiles {
    todo!()
}
