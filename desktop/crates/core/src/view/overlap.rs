//! Which Mods of a character overlap, for the single-select switch and the notice about loaders
//! that both change one outfit.

use crate::{games::settings::ModLoaderInfo, mods::library::Mod};

/// What gives way when a Mod is enabled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExclusiveMode {
    #[default]
    Off,
    /// Every other Mod of the character.
    Character,
    /// Only the Mods that overlap it.
    Part,
}

/// A Mod of the current primary loader has its overlaps found by [`toggle_mod`] from the hashes it
/// replaces: pass `displace` there. The other loaders have no such check.
///
/// [`toggle_mod`]: crate::mods::library::toggle_mod
pub fn is_checked_by_service(item: &Mod, loaders: &[ModLoaderInfo]) -> bool {
    let Some(own) = &item.loader else { return true };
    loaders.iter().any(|loader| loader.id == *own && loader.primary)
}

/// The enabled Mods a page switches off itself when `target` is enabled. In [`ExclusiveMode::Part`]
/// that is the same loader's Mods of the same outfit, unless the service checks the overlaps.
pub fn displaced_by(mods: &[Mod], target: &Mod, mode: ExclusiveMode, loaders: &[ModLoaderInfo]) -> Vec<usize> {
    let gives_way = |item: &Mod| match mode {
        ExclusiveMode::Off => false,
        ExclusiveMode::Character => true,
        ExclusiveMode::Part => {
            !is_checked_by_service(target, loaders)
                && item.loader == target.loader
                && item.appearance_section_id == target.appearance_section_id
        }
    };
    let enabled = mods.iter().enumerate().filter(|(_, item)| item.name != target.name && item.enabled);
    enabled.filter(|(_, item)| gives_way(item)).map(|(index, _)| index).collect()
}

/// Loaders that run side by side and both hold enabled Mods for the same outfit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoaderConflict {
    pub section_id: String,
    /// The position of each loader and of its Mods, in the order the loaders are declared.
    pub loaders: Vec<(usize, Vec<usize>)>,
}

pub fn loader_conflicts(mods: &[Mod], loaders: &[ModLoaderInfo]) -> Vec<LoaderConflict> {
    let mut found: Vec<LoaderConflict> = Vec::new();
    for (index, item) in mods.iter().enumerate().filter(|(_, item)| item.enabled) {
        let running = |loader: &ModLoaderInfo| loader.enabled && Some(&loader.id) == item.loader.as_ref();
        let Some(loader) = loaders.iter().position(running) else { continue };
        let section = found.iter().position(|conflict| conflict.section_id == item.appearance_section_id);
        let section = section.unwrap_or_else(|| {
            found.push(LoaderConflict { section_id: item.appearance_section_id.clone(), loaders: Vec::new() });
            found.len() - 1
        });
        let entries = &mut found[section].loaders;
        match entries.binary_search_by_key(&loader, |entry| entry.0) {
            Ok(entry) => entries[entry].1.push(index),
            Err(place) => entries.insert(place, (loader, vec![index])),
        }
    }
    found.retain(|conflict| conflict.loaders.len() > 1);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::loaders::tests::loader;

    fn item(name: &str, loader: &str, enabled: bool, section: &str) -> Mod {
        Mod {
            name: name.into(),
            loader: Some(loader.into()),
            enabled,
            appearance_section_id: section.into(),
            ..Default::default()
        }
    }

    fn loaders() -> [ModLoaderInfo; 3] {
        [loader("efmr", true, true), loader("efmi", false, false), loader("eff", false, true)]
    }

    #[test]
    fn enabling_a_mod_displaces_the_character_or_only_what_the_service_does_not_check() {
        let mods = [
            item("a", "efmr", true, "base"),
            item("b", "efmr", true, "skin:x"),
            item("c", "eff", true, "base"),
            item("d", "eff", true, "skin:x"),
            item("e", "eff", false, "base"),
            item("f", "eff", true, "base"),
        ];
        let displaced = |target: usize, mode| displaced_by(&mods, &mods[target], mode, &loaders());
        assert!(displaced(5, ExclusiveMode::Off).is_empty());
        assert_eq!(displaced(5, ExclusiveMode::Character), [0, 1, 2, 3]);
        assert_eq!(displaced(5, ExclusiveMode::Part), [2]);
        assert!(displaced(0, ExclusiveMode::Part).is_empty(), "the service finds these");
        let alone = Mod { name: "x".into(), enabled: true, ..Default::default() };
        assert!(is_checked_by_service(&alone, &[]));
    }

    #[test]
    fn loaders_conflict_only_while_both_run_and_change_one_outfit() {
        let mods = [
            item("c", "eff", true, "base"),
            item("a", "efmr", true, "base"),
            item("b", "efmi", true, "base"),
            item("d", "eff", true, "skin:x"),
            item("e", "efmr", false, "skin:x"),
        ];
        let conflicts = loader_conflicts(&mods, &loaders());
        assert_eq!(conflicts, [LoaderConflict { section_id: "base".into(), loaders: vec![(0, vec![1]), (2, vec![0])] }]);
        let mut off = loaders();
        off[2].enabled = false;
        assert!(loader_conflicts(&mods, &off).is_empty());
    }
}
