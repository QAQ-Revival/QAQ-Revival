//! Moves folders of items within a library, with everything that is kept by their path: the
//! preferences and saved states in the manager's database, the values the game's own files keep
//! per script, and the scripts that name others by where they lie. 3DMigoto calls the variables of
//! a script without a namespace after its path: `$\mods\<item>\<Mod>\mod.ini\x`.

use std::{collections::HashMap, fs, io};

use super::{
    inventory::read_folder,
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

/// Lets [`carry_along`] run again after it was cut off, without doing anything twice: a path that
/// was changed would be changed once more. The Electron manager goes by the same names.
pub(super) struct Repeatable<'a> {
    /// Names this run. The database, which is written last, keeps it with all that followed.
    pub id: Option<&'a str>,
    /// Holds each file as it was before its change. A file that differs from its original has been
    /// changed.
    pub originals: &'a Path,
}

const FOLLOWED: &str = "library-sorting";

/// Once a run cannot be repeated any more, the note about it goes as well.
pub(super) fn forget(game_id: &str, mods_path: &Path) -> Result<()> {
    store::set(&scope_of(game_id, mods_path), FOLLOWED, None::<&str>)
}

/// What [`write_atomic`] leaves beside a file when the program ends in the middle of it.
fn clear_unfinished(file: &Path) -> Result<()> {
    let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else { return Ok(()) };
    let start = format!("{}.qaqr-update-", name.to_string_lossy());
    for entry in read_folder(folder)?.into_iter().filter(|entry| entry.name.starts_with(&start)) {
        fs::remove_file(entry.path)?;
    }
    Ok(())
}

/// The files of one run as they were.
enum Originals<'a> {
    Folder(&'a Path),
    Memory(HashMap<String, Vec<u8>>),
}

fn read_if_there(file: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(file) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| file.display().to_string()),
    }
}

impl Originals<'_> {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        match self {
            Self::Folder(folder) => read_if_there(&folder.join(key)),
            Self::Memory(kept) => Ok(kept.get(key).cloned()),
        }
    }

    fn keep(&mut self, key: &str, bytes: &[u8]) -> Result<()> {
        match self {
            Self::Folder(folder) => write_atomic(&folder.join(key), Some(bytes)),
            Self::Memory(kept) => {
                kept.insert(key.to_owned(), bytes.to_vec());
                Ok(())
            }
        }
    }
}

/// A file that names paths.
struct Script {
    /// Its place in the list of scripts, or its name.
    key: String,
    file: PathBuf,
    /// The levels of its folder in the library.
    before: Vec<String>,
    after: Vec<String>,
}

impl Script {
    fn change(&self, relocator: &Relocator, owned: &[String], originals: &mut Originals) -> Result<()> {
        let known = originals.get(&self.key)?;
        if known.is_some() {
            clear_unfinished(&self.file)?;
        }
        let Some(bytes) = read_if_there(&self.file)? else { return Ok(()) };
        if known.as_ref().is_some_and(|known| *known != bytes) {
            return Ok(());
        }
        let places = Places { relocator, owned, before: &self.before, after: &self.after };
        let next = script_paths::rewrite(&bytes, &places);
        if next == bytes {
            return Ok(());
        }
        if known.is_none() {
            originals.keep(&self.key, &bytes)?;
        }
        write_atomic(&self.file, Some(&next))
    }

    fn restore(&self, originals: &Originals) -> Result<()> {
        let Some(original) = originals.get(&self.key)? else { return Ok(()) };
        match read_if_there(&self.file)? {
            Some(bytes) if bytes != original => write_atomic(&self.file, Some(&original)),
            _ => Ok(()),
        }
    }
}

fn relative(mods_path: &Path, folder: &Path) -> String {
    levels_below(mods_path, folder).unwrap_or_default().join("\\")
}

/// `found` is what the scripts named before. All of it follows or, with an error, nothing.
pub(super) fn carry_along(
    game_id: &str,
    mods_path: &Path,
    moves: &[Move],
    found: &Found,
    run: Option<&Repeatable>,
) -> Result<()> {
    let scope = scope_of(game_id, mods_path);
    let id = run.and_then(|run| run.id);
    if id.is_some() && store::text(&scope, FOLLOWED)?.as_deref() == id {
        return Ok(());
    }
    let moved: Vec<_> =
        moves.iter().map(|step| (relative(mods_path, &step.from), relative(mods_path, &step.to))).collect();
    let relocator = Relocator::new(moved.iter().map(|(from, to)| (from.as_str(), to.as_str())));
    let folder = |levels: &[String]| levels[..levels.len().saturating_sub(1)].to_vec();
    let scripts = found.scripts.iter().enumerate().map(|(index, script)| {
        let before = levels_of(script);
        let after = relocator.relocate(&before).unwrap_or_else(|| before.clone());
        Script {
            key: index.to_string(),
            file: after.iter().fold(mods_path.to_path_buf(), |path, level| path.join(level)),
            before: folder(&before),
            after: folder(&after),
        }
    });
    let beside = mods_path.parent().unwrap_or(mods_path);
    let user_files = USER_FILES.into_iter().map(|name| Script {
        key: name.to_owned(),
        file: beside.join(name),
        before: Vec::new(),
        after: Vec::new(),
    });
    let files: Vec<Script> = scripts.chain(user_files).collect();
    let mut originals = run.map_or_else(|| Originals::Memory(HashMap::new()), |run| Originals::Folder(run.originals));
    let result = store::transaction(|| {
        for step in moves {
            store::move_owner(&step.from, &step.to)?;
        }
        rename_namespaces(&scope, |name| {
            if script_paths::is_owned(name, &found.owned) {
                return None;
            }
            let levels: Vec<String> = name.split('\\').skip(1).map(str::to_owned).collect();
            Some(format!("mods\\{}", relocator.relocate(&levels)?.join("\\")).to_lowercase())
        })?;
        for file in &files {
            file.change(&relocator, &found.owned, &mut originals)?;
        }
        match id {
            Some(id) => store::set(&scope, FOLLOWED, id),
            None => Ok(()),
        }
    });
    if result.is_err() {
        // Also what an earlier run that was cut off had changed.
        for file in &files {
            if let Err(error) = file.restore(&originals) {
                warn!("could not put {} back: {error:#}", file.file.display());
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
    carry_along(game_id, mods_path, &[step], &found, None).inspect_err(|_| {
        if let Err(error) = fs::rename(to, from) {
            warn!("could not move {} back: {error}", to.display());
        }
    })
}
