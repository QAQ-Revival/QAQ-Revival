//! A named combination of EFMR Mods for one character. The loader keeps
//! the options of each Mod when its folder is switched off.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::PoisonError,
};

use super::{ACTIONS, EFMR, Slot, loader_changed};
use crate::{
    characters::directories,
    games::{definitions::ENDFIELD, endfield::efmr_control, settings},
    mods::{
        library::{self, ModToggle},
        selection::{self, ToggleBatch},
    },
    prelude::*,
    support::json_store,
};

type Selection = BTreeSet<String>;
type Wardrobe = BTreeMap<String, BTreeMap<String, Selection>>;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outfit {
    pub name: String,
    pub mods: Vec<String>,
    pub selected: bool,
    pub missing: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum OutfitAction {
    List,
    Save(String),
    Remove(String),
    Wear(String),
}

fn check_loader() -> Result<()> {
    ensure!(
        settings::active_game_id() == ENDFIELD && settings::primary_loader(ENDFIELD).is_some_and(|l| l.id == EFMR),
        loader_changed()
    );
    Ok(())
}

// Preflight the entire set before taking off the previous one.
fn changes(current: &Selection, available: &Selection, wanted: &Selection) -> Result<Vec<(String, bool)>> {
    if let Some(name) = wanted.difference(available).next() {
        bail!(t!("desktop.overlay.outfit.missing", name = name));
    }
    ensure!(!wanted.is_empty(), t!("desktop.overlay.outfit.none"));
    Ok(current
        .difference(wanted)
        .map(|name| (name.clone(), false))
        .chain(wanted.difference(current).map(|name| (name.clone(), true)))
        .collect())
}

fn wear(character: &str, plan: &[(String, bool)]) -> Result<()> {
    let control = efmr_control::control_for(ENDFIELD).ok_or_else(loader_changed)?;
    let status = control.status()?;
    ensure!(status.ready && !status.hidden && !status.reloading, t!("desktop.overlay.outfit.busy"));
    let mut batch = ToggleBatch::default();
    let mut toggle = |name: &str, enable: bool| -> Result<()> {
        check_loader()?;
        let request = ModToggle {
            game_id: ENDFIELD.to_owned(),
            character_name: character.to_owned(),
            mod_name: name.to_owned(),
            enable,
            auto_reload: false,
        };
        library::apply_mod_toggle(&request, Some(&mut batch))?;
        Ok(())
    };
    let mut attempted = 0;
    let result = (|| -> Result<()> {
        for (name, on) in plan {
            // A toggle can fail while publishing state after the rename.
            attempted += 1;
            toggle(name, *on)?;
        }
        check_loader()?;
        control.reload()?;
        Ok(())
    })();
    if let Err(error) = result {
        let mut restored = true;
        for (name, on) in plan[..attempted].iter().rev() {
            if let Err(failure) = toggle(name, !on) {
                warn!("Restoring {name}: {failure:#}");
                restored = false;
            }
        }
        library::commit_toggle_batch(&mut batch)?;
        if !restored {
            bail!(t!("desktop.overlay.outfit.partial", error = error));
        }
        return Err(error);
    }
    library::commit_toggle_batch(&mut batch)
}

pub fn update(character: &str, action: &OutfitAction) -> Result<Vec<Outfit>> {
    let _turn = ACTIONS.turn.lock().unwrap_or_else(PoisonError::into_inner);
    check_loader()?;
    let name = library::safe_character_name(character)?;
    let entry = directories::resolve_character_folder(&name, ENDFIELD).ok_or_else(library::mod_not_found)?;
    let character = entry.display_name;
    let file = paths::profile_dir().join("efmr-outfits.json");
    let mut wardrobe: Wardrobe = if file.try_exists()? { json_store::read(&file)? } else { Wardrobe::new() };
    let outfits = wardrobe.entry(character.clone()).or_default();
    let changing = matches!(action, OutfitAction::Save(_) | OutfitAction::Wear(_));
    let _selection = changing.then(|| selection::reserve_outfit(ENDFIELD, &entry.root)).transpose()?;
    let folders = directories::mod_folders(&entry.root, ENDFIELD);
    let available: Selection = folders.iter().map(|f| f.mod_name.clone()).collect();
    let mut current: Selection = folders.iter().filter(|f| f.enabled).map(|f| f.mod_name.clone()).collect();
    if changing {
        let record = ACTIONS.store.game(ENDFIELD)?;
        ensure!(
            record.all.is_none() && record.entry(Slot::Character(&character)).is_none(),
            t!("desktop.overlay.outfit.restore")
        );
        ensure!(available.len() == folders.len(), t!("desktop.overlay.outfit.duplicateMod"));
        check_loader()?;
    }
    match action {
        OutfitAction::List => {}
        OutfitAction::Save(label) => {
            let label = label.trim();
            ensure!(!label.is_empty() && label.chars().count() <= 48, t!("desktop.overlay.outfit.badName"));
            ensure!(!current.is_empty(), t!("desktop.overlay.outfit.none"));
            ensure!(!outfits.contains_key(label), t!("desktop.overlay.outfit.duplicate"));
            outfits.insert(label.to_owned(), current.clone());
        }
        OutfitAction::Remove(label) => {
            outfits.remove(label);
        }
        OutfitAction::Wear(label) => {
            let wanted = outfits.get(label).ok_or_else(|| Error::msg(t!("desktop.overlay.outfit.gone")))?;
            wear(&character, &changes(&current, &available, wanted)?)?;
            current.clone_from(wanted);
        }
    }
    let list = outfits
        .iter()
        .map(|(name, mods)| Outfit {
            name: name.clone(),
            mods: mods.iter().cloned().collect(),
            selected: *mods == current,
            missing: mods.difference(&available).cloned().collect(),
        })
        .collect();
    if matches!(action, OutfitAction::Save(_) | OutfitAction::Remove(_)) {
        wardrobe.retain(|_, sets| !sets.is_empty());
        json_store::write_pretty(&file, &wardrobe)?;
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_switch_the_difference_and_refuse_incomplete_sets() {
        let current = ["hair", "coat"].map(String::from).into();
        let available = ["hair", "coat", "dress", "hat"].map(String::from).into();
        let wanted = ["hair", "dress", "hat"].map(String::from).into();
        assert_eq!(
            changes(&current, &available, &wanted).unwrap(),
            [("coat".to_owned(), false), ("dress".to_owned(), true), ("hat".to_owned(), true)]
        );
        assert!(changes(&current, &available, &current).unwrap().is_empty());
        assert!(changes(&current, &current, &wanted).is_err());
        assert!(changes(&current, &available, &Selection::new()).is_err());
    }
}
