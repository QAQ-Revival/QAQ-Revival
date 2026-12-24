//! The 3D preview of an EFMR Mod: which models its scripts draw, and their meshes and textures ready for
//! a Direct3D 11 renderer. Bindings are read as declarations only; no command list or shader is run.
//!
//! ```ignore
//! let preview = preview3d::open("角色", "Mod", &cancel)?;        // reads the scripts
//! let scene = preview.load(0, preview.models()[0].lods[0], &cancel)?; // reads and decodes one model
//! let controls = scene.controls();
//! let shown = scene.parts().filter(|part| part.enabled(&controls.defaults) == Some(true));
//! ```

pub mod catalog;
pub mod conditions;
pub mod covers;
pub mod mesh;
pub mod scene;

use crate::prelude::*;
use crate::task::CancelToken;
pub use conditions::Values;
pub use scene::{Bounds, Controls, Mesh, Part, Scene, Shape, Switch, Texture, View};

/// A model the scripts of a Mod draw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub name: String,
    /// The levels of detail it has, most detailed first.
    pub lods: Vec<u32>,
}

/// A Mod opened for the preview. Dropping it closes the preview; stop a running [`load`](Self::load)
/// through its token.
pub struct Preview {
    root: PathBuf,
    models: Vec<catalog::Model>,
}

/// Opens a Mod of the current game, which has to be an EFMR Mod of Endfield.
pub fn open(_character: &str, _mod_name: &str, _cancel: &CancelToken) -> Result<Preview> {
    todo!()
}
