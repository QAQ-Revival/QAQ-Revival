//! Characters the user hid from a game's list. Their Mods are switched off.

use std::{collections::HashSet, fs};

use super::{catalog, directories::map_at, shelves};
use crate::prelude::*;

const FIELD: &str = "hiddenCharactersByGame";

/// The hidden characters of a game in the order they were hidden.
pub fn hidden_characters(game_id: &str) -> Vec<String> {
    config::read(|config| names_in(config.value(FIELD), game_id))
}

fn names_in(store: &Value, game_id: &str) -> Vec<String> {
    store[game_id].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

/// The form hidden names are compared in, the same for every name of a character.
fn identity(name: &str, game_id: &str) -> String {
    catalog::normalize_name(&catalog::display_name(name, game_id))
}

/// The hidden characters of a game for checking many names.
pub struct HiddenNames<'a> {
    game_id: &'a str,
    names: HashSet<String>,
}

impl<'a> HiddenNames<'a> {
    pub fn of(game_id: &'a str) -> Self {
        Self { game_id, names: hidden_characters(game_id).iter().map(|name| identity(name, game_id)).collect() }
    }

    pub fn contains(&self, name: &str) -> bool {
        !self.names.is_empty() && self.names.contains(&identity(name, self.game_id))
    }
}

pub fn is_character_hidden(name: &str, game_id: &str) -> bool {
    HiddenNames::of(game_id).contains(name)
}

/// Fails for a hidden character: its Mods stay off and nothing is installed for it.
pub fn assert_character_visible(name: &str, game_id: &str) -> Result<()> {
    ensure!(!is_character_hidden(name, game_id), t!("backend.characters.hidden.characterHidden"));
    Ok(())
}

pub(crate) fn set_hidden(name: &str, game_id: &str, hidden: bool) -> Result<()> {
    config::update(|config| {
        let mut names = names_in(config.value(FIELD), game_id);
        names.retain(|other| identity(other, game_id) != identity(name, game_id));
        if hidden {
            names.push(name.to_owned());
        }
        map_at(config, &[FIELD]).insert(game_id.to_owned(), names.into());
        Ok(())
    })
    .with_context(|| t!("backend.characters.hidden.saveHiddenFailed"))
}

/// Groups such as 武器 could be hidden like a character. A tab cannot, so the note goes with the
/// folder.
pub(super) fn forget_groups(mods_path: &Path, game_id: &str) -> Result<()> {
    if !shelves::is_sorted(mods_path) {
        return Ok(());
    }
    for name in hidden_characters(game_id).iter().filter(|name| shelves::is_loose(name)) {
        if shelves::root_of(mods_path, name)?.is_none() {
            set_hidden(name, game_id, false)?;
        }
    }
    Ok(())
}

/// A folder and the name it gets when its Mod is switched off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DisableMove {
    pub from: PathBuf,
    pub to: PathBuf,
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|data| data.file_type().is_symlink())
}

/// Switches the Mods off, then runs `commit`. Every destination is checked before any folder is
/// touched, and a failure puts the folders back: a visible character never loses Mods silently.
pub(crate) fn apply_disable_plan(
    plan: &[DisableMove],
    commit: impl FnOnce() -> Result<()>,
    rename: impl Fn(&Path, &Path) -> Result<()>,
) -> Result<()> {
    let mut destinations = HashSet::new();
    for DisableMove { from, to } in plan {
        let taken = to.exists() || !destinations.insert(paths::comparable(to));
        ensure!(!taken, t!("backend.hiddenCharacters.disableTargetExists", to = to.display()));
        ensure!(!is_link(from), t!("backend.hiddenCharacters.linkedDirectory", root = from.display()));
    }
    let mut done = Vec::new();
    let apply = || -> Result<()> {
        for step in plan {
            if let Some(parent) = step.to.parent() {
                fs::create_dir_all(parent)?;
            }
            rename(&step.from, &step.to)?;
            done.push(step);
        }
        commit()
    };
    let Err(error) = apply() else { return Ok(()) };
    let failed: Vec<String> = done
        .into_iter()
        .rev()
        .filter_map(|step| {
            let error = rename(&step.to, &step.from).err()?;
            Some(format!("{}: {error:#}", step.from.display()))
        })
        .collect();
    if failed.is_empty() {
        return Err(error);
    }
    let path = failed.join("；");
    Err(Error::msg(t!("backend.hiddenCharacters.partialRestoreFailed", reason = format!("{error:#}"), path = path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rename(from: &Path, to: &Path) -> Result<()> {
        Ok(fs::rename(from, to)?)
    }

    fn library() -> (tempfile::TempDir, Vec<DisableMove>) {
        let root = tempfile::tempdir().unwrap();
        let plan = ["ModA", "ModB"].map(|name| {
            let from = root.path().join(name);
            fs::create_dir(&from).unwrap();
            fs::write(from.join("mod.ini"), name).unwrap();
            DisableMove { from, to: root.path().join(format!("DISABLED_{name}")) }
        });
        (root, plan.to_vec())
    }

    #[test]
    fn mods_are_off_before_the_choice_is_saved_and_keep_their_files() {
        let (_root, plan) = library();
        let mut saved = false;
        let commit = || {
            assert!(plan.iter().all(|step| !step.from.exists() && step.to.exists()));
            saved = true;
            Ok(())
        };
        apply_disable_plan(&plan, commit, rename).unwrap();
        assert!(saved);
        assert_eq!(fs::read_to_string(plan[1].to.join("mod.ini")).unwrap(), "ModB");
    }

    #[test]
    fn a_taken_name_a_failed_save_and_a_locked_folder_leave_everything_as_it_was() {
        let (_root, plan) = library();
        let untouched = || assert!(plan.iter().all(|step| step.from.join("mod.ini").exists()));
        fs::create_dir(&plan[1].to).unwrap();
        let error = apply_disable_plan(&plan, || panic!("must not save"), rename).unwrap_err();
        assert!(error.to_string().contains("目标已存在"));
        untouched();
        assert!(!plan[0].to.exists());
        fs::remove_dir(&plan[1].to).unwrap();

        let error = apply_disable_plan(&plan, || bail!("disk full"), rename).unwrap_err();
        assert_eq!(error.to_string(), "disk full");
        untouched();
        let locked = |from: &Path, to: &Path| {
            ensure!(from != plan[1].from, "file locked");
            rename(from, to)
        };
        assert_eq!(
            apply_disable_plan(&plan, || panic!("must not save"), locked).unwrap_err().to_string(),
            "file locked"
        );
        untouched();
    }
}
