//! Moves folders of items within a library, with everything that is kept by their path: the
//! preferences and saved states in the manager's database, the values the game's own files keep
//! per script, and the scripts that name others by where they lie. 3DMigoto calls the variables of
//! a script without a namespace after its path: `$\mods\<item>\<Mod>\mod.ini\x`.

use std::fs;

use super::{
    script_paths::{self, Found, Places, Relocator, levels_of},
    shelves::levels_below,
};
use crate::{
    install::mi_forks::write_atomic,
    mods::store,
    persist::relocate::{rename_namespaces, scope_of},
    prelude::*,
};

/// Beside the library: the values of its variables.
const USER_FILES: [&str; 2] = ["d3dx_user.ini", "efmr-user.ini"];

/// The code of the error for a folder whose name is taken at the new place.
pub const TAKEN: &str = "EEXIST";

/// A folder of a library that was renamed on disk already.
pub(super) struct Move {
    pub from: PathBuf,
    pub to: PathBuf,
}

fn relative(mods_path: &Path, folder: &Path) -> String {
    levels_below(mods_path, folder).unwrap_or_default().join("\\")
}

/// `found` is what the scripts named before. All of it follows or, with an error, nothing.
pub(super) fn carry_along(game_id: &str, mods_path: &Path, moves: &[Move], found: &Found) -> Result<()> {
    let moved: Vec<_> =
        moves.iter().map(|step| (relative(mods_path, &step.from), relative(mods_path, &step.to))).collect();
    let relocator = Relocator::new(moved.iter().map(|(from, to)| (from.as_str(), to.as_str())));
    let mut written: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let mut change = |file: &Path, before: &[String], after: &[String]| -> Result<()> {
        let original = fs::read(file).with_context(|| file.display().to_string())?;
        let places = Places { relocator: &relocator, owned: &found.owned, before, after };
        let next = script_paths::rewrite(&original, &places);
        if next != original {
            written.push((file.to_path_buf(), original));
            write_atomic(file, Some(&next))?;
        }
        Ok(())
    };
    let result = store::transaction(|| {
        for step in moves {
            store::move_owner(&step.from, &step.to)?;
        }
        rename_namespaces(&scope_of(game_id, mods_path), |name| {
            if script_paths::is_owned(name, &found.owned) {
                return None;
            }
            let levels: Vec<String> = name.split('\\').skip(1).map(str::to_owned).collect();
            Some(format!("mods\\{}", relocator.relocate(&levels)?.join("\\")).to_lowercase())
        })?;
        for script in &found.scripts {
            let before = levels_of(script);
            let after = relocator.relocate(&before).unwrap_or_else(|| before.clone());
            let file = after.iter().fold(mods_path.to_path_buf(), |path, level| path.join(level));
            let folder = |levels: &[String]| levels[..levels.len().saturating_sub(1)].to_vec();
            change(&file, &folder(&before), &folder(&after))?;
        }
        let beside = mods_path.parent().unwrap_or(mods_path);
        for file in USER_FILES.map(|name| beside.join(name)).iter().filter(|file| file.exists()) {
            change(file, &[], &[])?;
        }
        Ok(())
    });
    if result.is_err() {
        for (file, original) in written {
            if let Err(error) = write_atomic(&file, Some(&original)) {
                warn!("could not put {} back: {error:#}", file.display());
            }
        }
    }
    result
}

/// Moves one item's folder.
pub(super) fn move_item(game_id: &str, mods_path: &Path, from: &Path, to: &Path) -> Result<()> {
    if to.exists() && !paths::same(from, to) {
        return Err(coded(TAKEN, t!("backend.ipc.characters.characterAlreadyExists")));
    }
    let found = script_paths::scan(mods_path, from)?;
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::rename(from, to).with_context(|| from.display().to_string())?;
    let step = Move { from: from.to_path_buf(), to: to.to_path_buf() };
    carry_along(game_id, mods_path, &[step], &found).inspect_err(|_| {
        if let Err(error) = fs::rename(to, from) {
            warn!("could not move {} back: {error}", to.display());
        }
    })
}
