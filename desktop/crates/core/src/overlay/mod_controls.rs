//! The buttons, sliders and keys that loaded Mods declare, used through EFMR and EFF. The game is
//! asked only when the open overlay asks; nothing polls it.

use std::{cell::RefCell, collections::HashMap, fs, path::{Path, PathBuf}};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::{
    characters::shelves::{self, Item},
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
    support::error::{Error, coded},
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

/// The real names of the Mods whose folders the runtime reports in lower case.
struct FolderNames {
    /// The items and where they are, relative to the library in lower case.
    items: Vec<(String, Item)>,
    /// The Mods of the items that were asked for, by their name in lower case.
    mods: RefCell<HashMap<PathBuf, HashMap<String, String>>>,
}

impl FolderNames {
    fn new(library: &Path) -> Self {
        let place = |item: &Item| item.root.strip_prefix(library).unwrap_or(&item.root).to_string_lossy().to_lowercase();
        let items = shelves::items(library).unwrap_or_default().into_iter();
        Self { items: items.map(|item| (place(&item), item)).collect(), mods: RefCell::default() }
    }

    fn mod_name(&self, item: &Item, folder: &str) -> Option<String> {
        let mut mods = self.mods.borrow_mut();
        let names = mods.entry(item.root.clone()).or_insert_with(|| {
            let entries = fs::read_dir(&item.root).into_iter().flatten().flatten();
            let folders = entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
            let names = folders.map(|entry| entry.file_name().to_string_lossy().into_owned());
            names.map(|name| (name.to_lowercase(), name)).collect()
        });
        names.get(folder).cloned()
    }

    fn title(&self, group: &ScriptGroup) -> String {
        let Some(folders) = &group.folders else { return group.id.clone() };
        let item_at = |folders: &[String]| {
            let place = folders.join("\\");
            self.items.iter().find(|(known, _)| *known == place).map(|(_, item)| item)
        };
        if let Some(item) = item_at(folders) {
            return item.name.clone();
        }
        let Some((last, above)) = folders.split_last() else { return group.id.clone() };
        let Some(item) = item_at(above) else { return folders.join(" / ") };
        format!("{} / {}", item.name, self.mod_name(item, last).unwrap_or_else(|| last.clone()))
    }
}

/// An EFF Mod is named by its item and folder in EFF's library, else by its id.
fn eff_title(library: &Path, item: &EffModControls) -> String {
    match shelves::identify(library, Path::new(&item.root)) {
        Some(place) => std::iter::once(place.name).chain(place.rest).collect::<Vec<_>>().join(" / "),
        None => item.id.clone(),
    }
}

fn groups(source: ControlSource, control: &Control, listed: &Listed) -> Vec<ControlGroup> {
    let mods = control.root.join("Mods");
    let hidden = listed.status.hidden;
    match source {
        ControlSource::Efmr => {
            let names = FolderNames::new(&mods);
            let sorted = shelves::is_sorted(&mods);
            let depth = |levels: &[&str]| shelves::mod_depth(levels, sorted);
            efmr_control_list::organize(&listed.list, hidden, depth, |group| names.title(group))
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
    settle(refused, answers)
}

fn settle(refused: Option<String>, answers: Vec<(Source, ControlResult<Listed>)>) -> Result<UsedControl> {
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
    use crate::games::endfield::{
        control_pipe::ControlListReply,
        eff_control_list::EffValue,
        efmr_control_list::{MenuAction, MenuControl, MenuControls},
    };

    fn efmr() -> Source {
        (ControlSource::Efmr, efmr_control::control("C:\\none"))
    }
    fn eff() -> Source {
        (ControlSource::Eff, eff_control::control("C:\\none"))
    }
    fn answer(list: ControlListReply) -> ControlResult<Listed> {
        Ok(Listed { status: Default::default(), list })
    }
    /// One button that EFMR lists although its reply had no room for the rest.
    fn truncated(controls: usize) -> ControlResult<Listed> {
        let button = MenuControl {
            id: 780,
            kind: "button".to_owned(),
            image: Some("resourcecoat".to_owned()),
            enabled: true,
            primary: Some(MenuAction { run: true, ..Default::default() }),
            ..Default::default()
        };
        let menu = MenuControls { scope: "wardrobe".to_owned(), active: true, controls: vec![button; controls], ..Default::default() };
        answer(ControlListReply { generation: Some(9), truncated: true, menus: vec![menu], ..Default::default() })
    }
    fn mods() -> ControlResult<Listed> {
        let value = EffValue { variable: "$size".to_owned(), value: Some(1.), ..Default::default() };
        let item = EffModControls { id: "Coat".to_owned(), enabled: true, values: vec![value], ..Default::default() };
        answer(ControlListReply { mods: vec![item], ..Default::default() })
    }

    #[test]
    fn a_runtime_that_does_not_answer_leaves_the_other_one() {
        let titles = |controls: &ModControls| controls.groups.iter().map(|group| group.title.clone()).collect::<Vec<_>>();
        let absent = || Err(eff_control::SPEC.error(Failure::NotRunning));
        let old = || Err(eff_control::SPEC.error(Failure::TooOld));
        let controls = collect(vec![(efmr(), truncated(1)), (eff(), mods())]).unwrap();
        assert_eq!(titles(&controls), ["wardrobe", "Coat"]);
        assert_eq!(controls.notes, [t!("settings.efmrKeys.partialControls")]);
        assert!(collect(vec![(eff(), mods()), (efmr(), absent())]).unwrap().notes.is_empty());
        let controls = collect(vec![(efmr(), answer(Default::default())), (eff(), old())]).unwrap();
        assert_eq!(controls.notes, [eff_control::SPEC.error(Failure::TooOld).to_string()]);
        let error = collect(vec![(efmr(), old()), (eff(), absent())]).unwrap_err();
        assert_eq!(error.downcast_ref::<ControlError>().unwrap().failure, Failure::TooOld);
        assert_eq!(collect(vec![]).unwrap_err().downcast_ref::<ControlError>().unwrap().failure, Failure::NotRunning);
    }

    #[test]
    fn an_incomplete_list_never_claims_that_there_is_nothing() {
        let error = collect(vec![(efmr(), truncated(0))]).unwrap_err();
        assert_eq!(crate::support::error::error_code(&error), Some("incomplete"));
        let applied = settle(None, vec![(efmr(), truncated(0))]).unwrap_err().to_string();
        assert!(applied.starts_with(&t!("overlay.controls.applied")) && applied.ends_with(&error.to_string()), "{applied}");
        let refused = settle(Some("stale".to_owned()), vec![(efmr(), truncated(1))]).unwrap();
        assert_eq!((refused.refused.as_deref(), refused.controls.groups.len()), (Some("stale"), 1));
    }

    #[test]
    fn titles_use_the_folder_names_on_disk() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir_all(folder.path().join("Lifeng/Red Coat")).unwrap();
        let names = FolderNames::new(folder.path());
        let group = |id: &str, folders: Option<&[&str]>| ScriptGroup {
            id: id.to_owned(),
            folders: folders.map(|folders| folders.iter().map(|name| (*name).to_owned()).collect()),
        };
        assert_eq!(names.title(&group("mods\\lifeng\\red coat", Some(&["lifeng", "red coat"]))), "Lifeng / Red Coat");
        assert_eq!(names.title(&group("x", Some(&["lifeng", "gone"]))), "Lifeng / gone");
        assert_eq!(names.title(&group("x", Some(&["gone", "mod"]))), "gone / mod");
        assert_eq!(names.title(&group("author\\pack", None)), "author\\pack");
        let root = folder.path();
        let item = |path: &Path| EffModControls { id: "id".to_owned(), root: path.to_string_lossy().into_owned(), ..Default::default() };
        assert_eq!(eff_title(root, &item(&root.join("Lifeng/Red Coat"))), "Lifeng / Red Coat");
        assert_eq!(eff_title(root, &item(Path::new("C:\\elsewhere"))), "id");
        assert_eq!(eff_title(root, &item(root)), "id");
    }
}
