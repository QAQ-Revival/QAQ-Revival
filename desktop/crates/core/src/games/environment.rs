//! The folder of the 3DMigoto loader a game's Mods run in, found by its `d3dx.ini`.

use crate::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoaderEnvironment {
    pub root: PathBuf,
    pub d3dx: PathBuf,
}

fn environment(mods: Option<PathBuf>) -> Option<LoaderEnvironment> {
    let root = mods?.parent()?.to_path_buf();
    let d3dx = root.join("d3dx.ini");
    d3dx.exists().then_some(LoaderEnvironment { root, d3dx })
}

/// The folder of the current primary loader, when its Mods folder and its `d3dx.ini` exist.
pub fn loader_environment(game_id: &str) -> Option<LoaderEnvironment> {
    environment(super::settings::mods_path(game_id).filter(|folder| folder.exists()))
}

/// The importer's folder, also while another primary loader (EFMR) owns the game's Mods.
pub fn importer_environment(game_id: &str) -> Option<LoaderEnvironment> {
    if super::settings::primary_loader(game_id).is_none_or(|loader| loader.data_root.is_none()) {
        return loader_environment(game_id);
    }
    environment(super::settings::game_paths(game_id).folder_mods)
}
