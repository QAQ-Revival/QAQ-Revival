//! Which library an import goes to.
//!
//! An import can name a loader that is not in use. Its own folder is resolved before names are
//! chosen, conflicts are looked for or anything is unpacked.

use std::fs;

use crate::{
    characters::{directories, hidden},
    games::{
        definitions::{self, LoaderDefinition},
        endfield::{better, eff},
        settings,
    },
    mods::loaders,
    prelude::*,
};

/// Where the Mods of one loader go.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportTarget {
    pub game_id: String,
    /// The loader that was asked for, empty when none was.
    pub loader: String,
    /// The loader that is meant: `loader`, or the one in use.
    pub id: String,
    pub definition: Option<&'static LoaderDefinition>,
    /// Empty while the game's Mod folder is not set.
    pub root: PathBuf,
    /// Another loader than the one in use.
    pub other: bool,
    /// A loader with a service of its own, which files its Mods itself.
    pub companion: bool,
}

/// Fails for a loader the game does not have or that is not installed.
pub fn resolve(game_id: &str, loader: &str) -> Result<ImportTarget> {
    let unavailable = || Error::msg(t!("backend.games.launch.loaderUnavailable"));
    let current = settings::primary_loader(game_id);
    let definition = match loader {
        "" => current,
        _ => Some(definitions::game_loader(game_id, loader).ok_or_else(unavailable)?),
    };
    let other = !loader.is_empty() && current.is_none_or(|current| current.id != loader);
    let companion = other && definition.is_some_and(|definition| !definition.primary);
    if companion && !loaders::describe(game_id).iter().any(|item| item.id == loader) {
        return Err(unavailable());
    }
    let mods = settings::mods_path(game_id).unwrap_or_default();
    let root = match definition {
        Some(definition) if other => loaders::loader_mods_root(game_id, definition.id),
        _ => mods.clone(),
    };
    ensure!(
        !other || !root.as_os_str().is_empty() && !paths::same(&root, &mods),
        t!("backend.imports.batch.modsDirectoryUnresolved")
    );
    let id = definition.map(|definition| definition.id).unwrap_or_default().to_owned();
    Ok(ImportTarget { game_id: game_id.into(), loader: loader.into(), id, definition, root, other, companion })
}

impl ImportTarget {
    /// The name and folder of the character in this library. Creates the folder in the library
    /// of the loader in use.
    pub fn character(&self, name: &str) -> Result<(String, Option<PathBuf>)> {
        if !self.other {
            let target = directories::resolve_install_target(name, &self.game_id)?;
            return Ok((target.character_name, target.character_path));
        }
        let name = directories::preview_install_target(name, &self.game_id)?.character_name;
        hidden::assert_character_visible(&name, &self.game_id)?;
        let folder = loaders::item_folder(&self.game_id, &self.root, &name)?;
        Ok((name, Some(folder)))
    }

    /// Where a character's Mods are or would be in this library. Creates nothing.
    pub fn preview_folder(&self, name: &str) -> Result<Option<PathBuf>> {
        let target = directories::preview_install_target(name, &self.game_id)?;
        if !self.other {
            return Ok(target.character_path);
        }
        loaders::item_folder(&self.game_id, &self.root, &target.character_name).map(Some)
    }

    /// Fails unless the companion loader can load every one of these packages. Changes nothing,
    /// so a group is refused before its first member is installed.
    pub fn check_members<'a>(&self, members: impl IntoIterator<Item = &'a Path>) -> Result<()> {
        if !self.companion {
            return Ok(());
        }
        for member in members {
            let folder = fs::symlink_metadata(member).is_ok_and(|data| data.is_dir());
            let supported = match self.id.as_str() {
                "eff" => folder && eff::is_eff_mod(member),
                better::ID => better::is_package(member)?,
                _ => false,
            };
            ensure!(supported, self.rejected(member));
        }
        Ok(())
    }

    /// The error for a package this loader cannot use.
    pub fn rejected(&self, package: &Path) -> Error {
        let name = package.file_name().unwrap_or_default().to_string_lossy();
        let loader = self.definition.map(|definition| definition.label).unwrap_or_default();
        Error::msg(format!("{name} · {}", t!("backend.imports.batch.loaderRejected", loader = loader)))
    }
}
