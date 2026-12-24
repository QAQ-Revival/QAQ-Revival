//! The buttons, sliders and keys that loaded Mods declare, used through EFMR and EFF. The game is
//! asked only when the open overlay asks; nothing polls it.

use std::{cell::RefCell, collections::HashMap, fs, path::{Path, PathBuf}};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::{
    games::{
        endfield::{
            control_pipe::{Control, ControlError, Failure, Listed},
            controls::{ControlGroup, ControlSource, ControlUse},
            eff_control,
            eff_control_list::{self, EffModControls},
            efmr_control,
            efmr_control_list::{self, ScriptGroup},
        },
        settings,
    },
    support::{
        error::{Error, coded},
        paths,
    },
};

/// What the loaded Mods offer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModControls {
    /// Every Mod is hidden, and nothing can be used until they show again.
    pub hidden: bool,
    pub groups: Vec<ControlGroup>,
    /// Loaders that could not be asked, for the user.
    pub notes: Vec<String>,
}

/// The controls after one was used.
#[derive(Clone, Debug, PartialEq)]
pub struct UsedControl {
    pub controls: ModControls,
    /// Why the game refused.
    pub refused: Option<String>,
}

/// The real names of folders the runtime reports in lower case.
struct FolderNames {
    root: PathBuf,
    read: RefCell<HashMap<String, HashMap<String, String>>>,
}

impl FolderNames {
    fn new(root: PathBuf) -> Self {
        Self { root, read: RefCell::default() }
    }

    fn name(&self, parent: &str, folder: &str) -> Option<String> {
        let mut read = self.read.borrow_mut();
        let names = read.entry(parent.to_owned()).or_insert_with(|| {
            let entries = fs::read_dir(self.root.join(parent)).into_iter().flatten().flatten();
            let folders = entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
            folders.map(|entry| entry.file_name().to_string_lossy().into_owned()).map(|name| (name.to_lowercase(), name)).collect()
        });
        names.get(folder).cloned()
    }

    fn title(&self, group: &ScriptGroup) -> String {
        let Some(folders) = &group.folders else { return group.id.clone() };
        let mut parent = String::new();
        let mut names = Vec::new();
        for folder in folders {
            let name = self.name(&parent, folder).unwrap_or_else(|| folder.clone());
            parent = if parent.is_empty() { name.clone() } else { format!("{parent}\\{name}") };
            names.push(name);
        }
        names.join(" / ")
    }
}

/// An EFF Mod is named by its folder below EFF's Mods folder, else by its id.
fn eff_title(root: &Path, item: &EffModControls) -> String {
    if !paths::is_inside(&item.root, root) || paths::same(&item.root, root) {
        return item.id.clone();
    }
    let above = paths::resolve(root).components().count();
    let folder = paths::resolve(&item.root);
    folder.iter().skip(above).map(|part| part.to_string_lossy()).collect::<Vec<_>>().join(" / ")
}

fn groups(source: ControlSource, control: &Control, listed: &Listed) -> Vec<ControlGroup> {
    let mods = control.root.join("Mods");
    let hidden = listed.status.hidden;
    match source {
        ControlSource::Efmr => {
            let names = FolderNames::new(mods);
            efmr_control_list::organize(&listed.list, hidden, |group| names.title(group))
        }
        ControlSource::Eff => eff_control_list::organize(&listed.list, hidden, |item| eff_title(&mods, item)),
    }
}

type Source = (ControlSource, Control);
type ControlResult<T> = std::result::Result<T, ControlError>;

fn active() -> Vec<Source> {
    let game_id = settings::active_game_id();
    let efmr = efmr_control::control_for(&game_id).map(|control| (ControlSource::Efmr, control));
    let eff = eff_control::control_for(&game_id).map(|control| (ControlSource::Eff, control));
    efmr.into_iter().chain(eff).collect()
}

/// Both runtimes' controls in one list. One that is not in this game is left out; one that cannot be
/// reached is named in the notes while the other's controls still show.
fn collect(answers: Vec<(Source, ControlResult<Listed>)>) -> Result<ModControls> {
    let mut controls = ModControls::default();
    let (mut first_error, mut listed, mut truncated) = (None, false, false);
    for ((source, control), answer) in answers {
        match answer {
            Ok(answer) => {
                listed = true;
                truncated |= source == ControlSource::Efmr && answer.list.truncated;
                controls.hidden |= answer.status.hidden;
                controls.groups.extend(groups(source, &control, &answer));
            }
            Err(error) => {
                if error.failure != Failure::NotRunning {
                    controls.notes.push(error.to_string());
                }
                first_error.get_or_insert(error);
            }
        }
    }
    if !listed {
        return Err(first_error.unwrap_or_else(|| efmr_control::SPEC.error(Failure::NotRunning)).into());
    }
    if truncated {
        // An incomplete list cannot prove that there are no controls.
        if controls.groups.is_empty() {
            controls.notes.insert(0, t!("settings.efmrKeys.partialEmpty"));
            return Err(coded("incomplete", controls.notes.join(" ")));
        }
        controls.notes.push(t!("settings.efmrKeys.partialControls"));
    }
    Ok(controls)
}

fn ask(source: Source) -> (Source, ControlResult<Listed>) {
    let answer = source.1.list();
    (source, answer)
}

/// The controls of the running game's Mods.
pub fn list() -> Result<ModControls> {
    collect(active().into_iter().map(ask).collect())
}

/// Uses a control of the last list. The game refuses one of an older list, and the answer has the
/// new one then too.
pub fn use_control(action: &ControlUse) -> Result<UsedControl> {
    let mut refused = None;
    let mut answers = Vec::new();
    let mut found = false;
    let mut sources = active();
    // The runtime that is used lists again by itself, so it goes first.
    sources.sort_by_key(|source| source.0 != action.target.source);
    for source in sources {
        if source.0 != action.target.source {
            answers.push(ask(source));
            continue;
        }
        found = true;
        let used = source.1.use_control(action)?;
        refused = used.outcome.err().map(|error| error.to_string());
        answers.push((source, Ok(used.listed)));
    }
    if !found {
        return Err(efmr_control::SPEC.error(Failure::NotRunning).into());
    }
    answers.sort_by_key(|answer| answer.0.0 != ControlSource::Efmr);
    match collect(answers) {
        Ok(controls) => Ok(UsedControl { controls, refused }),
        Err(error) => {
            // The use counts even when its result cannot be shown.
            let outcome = refused.unwrap_or_else(|| t!("overlay.controls.applied"));
            Err(Error::msg(format!("{outcome} · {error}")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_use_the_folder_names_on_disk() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir_all(folder.path().join("Lifeng/Red Coat")).unwrap();
        let names = FolderNames::new(folder.path().to_path_buf());
        let group = |id: &str, folders: Option<&[&str]>| ScriptGroup {
            id: id.to_owned(),
            folders: folders.map(|folders| folders.iter().map(|name| (*name).to_owned()).collect()),
        };
        assert_eq!(names.title(&group("mods\\lifeng\\red coat", Some(&["lifeng", "red coat"]))), "Lifeng / Red Coat");
        assert_eq!(names.title(&group("x", Some(&["lifeng", "gone"]))), "Lifeng / gone");
        assert_eq!(names.title(&group("author\\pack", None)), "author\\pack");
        let root = folder.path();
        let item = |path: &Path| EffModControls { id: "id".to_owned(), root: path.to_string_lossy().into_owned(), ..Default::default() };
        assert_eq!(eff_title(root, &item(&root.join("Lifeng/Red Coat"))), "Lifeng / Red Coat");
        assert_eq!(eff_title(root, &item(Path::new("C:\\elsewhere"))), "id");
        assert_eq!(eff_title(root, &item(root)), "id");
    }
}
