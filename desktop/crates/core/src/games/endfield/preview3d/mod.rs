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
mod fit;
pub mod mesh;
pub mod scene;

use crate::{
    games::{definitions::ENDFIELD, settings},
    mods::{
        library::{PreviewMod, resolve_preview_mod},
        loaders,
    },
    prelude::*,
    task::CancelToken,
};
pub use conditions::Values;
pub use covers::CoverResult;
pub use scene::{Bounds, Controls, Mesh, Part, Scene, Shape, ShapeControl, Switch, Texture, View};

const LOADER: &str = "efmr";

/// A model the scripts of a Mod draw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub name: String,
    /// The levels of detail it has, most detailed first.
    pub lods: Vec<i32>,
}

/// A Mod opened for the preview. Dropping it closes the preview; stop a running [`load`](Self::load)
/// through its token.
pub struct Preview {
    root: PathBuf,
    models: Vec<catalog::Model>,
    declared: Values,
    fitting: fit::Sources,
}

impl Preview {
    /// Reads the scripts of a Mod folder. `root` is a path from [`catalog::real_path`].
    fn read(root: PathBuf, loader: Option<&Path>, cancel: &CancelToken) -> Result<Self> {
        let (models, declared, fitting) = catalog::catalog(&root, loader, cancel).map_err(readable)?;
        Ok(Self { root, models, declared, fitting })
    }

    /// The models, the most likely one first.
    pub fn models(&self) -> Vec<ModelInfo> {
        let info = |model: &catalog::Model| ModelInfo {
            name: model.name.clone(),
            lods: model.levels.keys().copied().collect(),
        };
        self.models.iter().map(info).collect()
    }

    /// Reads and decodes one level of a model, on several threads. What cannot be read is left out and
    /// named in [`Scene::warnings`].
    pub fn load(&self, model: usize, lod: i32, cancel: &CancelToken) -> Result<Scene> {
        self.load_with(model, lod, true, cancel)
    }

    /// Like [`load`](Self::load) at the default fit, without keeping interactive shape data.
    pub fn load_for_cover(&self, model: usize, cancel: &CancelToken) -> Result<Scene> {
        let lod = self.models.get(model).and_then(|model| model.levels.keys().next()).copied();
        self.load_with(model, lod.unwrap_or_default(), false, cancel)
    }

    fn load_with(&self, model: usize, lod: i32, with_shapes: bool, cancel: &CancelToken) -> Result<Scene> {
        let draws = self.models.get(model).and_then(|model| model.levels.get(&lod));
        let draws = draws.with_context(|| t!("mods.efmr3d.expired"))?;
        let mut scene = mesh::load(&self.root, draws, &self.fitting, with_shapes, cancel).map_err(readable)?;
        scene.declared = self.declared.clone();
        scene.isolated = model != 0;
        Ok(scene)
    }
}

/// The system's own messages about a file say nothing to the user.
fn readable(error: Error) -> Error {
    if is_canceled(&error) { error } else { Error::msg(mesh::describe(&error)) }
}

/// Opens a Mod of the current game, which has to be an EFMR Mod of Endfield.
pub fn open(character: &str, mod_name: &str, cancel: &CancelToken) -> Result<Preview> {
    let folder = resolve(character, mod_name)?.path;
    let library = loaders::loader_mods_root(ENDFIELD, LOADER);
    Preview::read(folder, library.parent(), cancel)
}

/// Finds an EFMR Mod. Its path is free of links and inside EFMR's Mods folder.
fn resolve(character: &str, mod_name: &str) -> Result<PreviewMod> {
    let wrong = || Error::msg(t!("mods.efmr3d.wrongMod"));
    if settings::active_game_id() != ENDFIELD {
        return Err(wrong());
    }
    let found = resolve_preview_mod(character, mod_name, ENDFIELD)?;
    let loader = match &found.companion {
        Some(route) => Some(route.loader_id.clone()),
        None => loaders::primary_fields(ENDFIELD).loader.map(|(id, _)| id),
    };
    if loader.as_deref() != Some(LOADER) {
        return Err(wrong());
    }
    let real = |path: &Path| catalog::real_path(path).map_err(|error| readable(error.into()));
    let (library, path) = (real(&loaders::loader_mods_root(ENDFIELD, LOADER))?, real(&found.path)?);
    if !paths::is_inside(&path, &library) || paths::same(&path, &library) {
        return Err(wrong());
    }
    Ok(PreviewMod { path, ..found })
}

#[cfg(test)]
mod tests;
