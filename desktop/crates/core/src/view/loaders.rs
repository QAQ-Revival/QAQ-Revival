//! What pages show of a game with several Mod loaders.
//!
//! A filter is the id of a loader, or empty for the Mods of all of them. "All" lists every Mod but
//! shows what a launch loads: a Mod of a loader that is off counts as off there, whatever its own
//! switch says, and cannot be switched there. A loader's own filter shows its Mods' own state.

use crate::{
    characters::directories::{LoaderCounts, ModCounts},
    games::settings::{GameInfo, ModLoaderInfo},
    prelude::*,
};

/// The loaders worth telling apart. A game with a single one shows no loader controls.
pub fn selectable(game: &GameInfo) -> &[ModLoaderInfo] {
    if game.mod_loaders.len() > 1 { &game.mod_loaders } else { &[] }
}

/// The loaders beside the launch button.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchLoaders {
    /// Shown once there is a choice to make, or one to undo.
    pub switches: Vec<ModLoaderInfo>,
    pub primary_off: bool,
    /// The names of those a launch loads.
    pub labels: String,
    pub count: usize,
}

impl LaunchLoaders {
    pub fn new(game: &GameInfo) -> Self {
        let switches: Vec<_> = game.mod_loaders.iter().filter(|loader| loader.switchable).cloned().collect();
        let on: Vec<_> = switches.iter().filter(|loader| loader.enabled).map(|loader| loader.label.as_str()).collect();
        Self {
            primary_off: switches.iter().any(|loader| loader.primary && !loader.enabled),
            labels: on.join(&t!("common.listSeparator")),
            count: on.len(),
            switches: if switches.len() > 1 || on.len() < switches.len() { switches } else { Vec::new() },
        }
    }
}

/// Which Mods a page shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoaderFilter {
    /// Empty when the game has one loader.
    pub loaders: Vec<ModLoaderInfo>,
    /// A loader's id, or empty for all.
    pub filter: String,
}

impl LoaderFilter {
    /// The choice of a game, shared by the character list, the rail and the Mod page. A remembered
    /// loader that is no longer there counts as all of them.
    pub fn load(game: &GameInfo) -> Self {
        let loaders = selectable(game).to_vec();
        let filter = prefs::get(&Self::key(&game.id)).unwrap_or_default();
        let known = loaders.iter().any(|loader| loader.id == filter);
        Self { loaders, filter: if known { filter } else { String::new() } }
    }

    fn key(game_id: &str) -> String {
        format!("charview-loader-{}", super::or_default(game_id))
    }

    pub fn select(&mut self, game_id: &str, filter: &str) {
        prefs::set(&Self::key(game_id), filter);
        self.filter = filter.into();
    }

    pub fn matches(&self, loader: &str) -> bool {
        self.filter.is_empty() || self.filter == loader
    }

    /// A Mod of a loader that is off, seen among all Mods.
    pub fn is_dormant(&self, loader: &str) -> bool {
        self.filter.is_empty() && self.loaders.iter().any(|item| item.id == loader && !item.enabled)
    }

    /// The counts the filter leaves of a character's.
    pub fn counts(&self, total: ModCounts, loaders: &[LoaderCounts]) -> ModCounts {
        if !self.filter.is_empty() {
            return loaders.iter().find(|item| item.loader == self.filter).map(|item| item.counts).unwrap_or_default();
        }
        let dormant = loaders.iter().filter(|item| self.is_dormant(&item.loader));
        let off: usize = dormant.map(|item| item.counts.enabled_count).sum();
        ModCounts { enabled_count: total.enabled_count.saturating_sub(off), ..total }
    }
}

/// The counts of a character's Mods, in total and per loader.
pub fn count_mods<'a>(mods: impl IntoIterator<Item = (&'a str, bool)>) -> (ModCounts, Vec<LoaderCounts>) {
    let mut total = ModCounts::default();
    let mut loaders: Vec<LoaderCounts> = Vec::new();
    for (loader, enabled) in mods {
        total.mod_count += 1;
        total.enabled_count += usize::from(enabled);
        if loader.is_empty() {
            continue;
        }
        let index = loaders.iter().position(|item| item.loader == loader).unwrap_or_else(|| {
            loaders.push(LoaderCounts { loader: loader.into(), counts: ModCounts::default() });
            loaders.len() - 1
        });
        loaders[index].counts.mod_count += 1;
        loaders[index].counts.enabled_count += usize::from(enabled);
    }
    (total, loaders)
}

/// Whether a game's Mods are Unreal packages, which have no ini: what reads or repairs one, as the
/// fixer, ini backups, keys and remembered options, does not apply to them.
pub fn uses_pak(game: &GameInfo) -> bool {
    game.mod_loaders.iter().any(|loader| loader.id == "pak")
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn loader(id: &str, primary: bool, enabled: bool) -> ModLoaderInfo {
        ModLoaderInfo { id: id.into(), label: id.to_uppercase(), primary, switchable: true, enabled }
    }

    #[test]
    fn all_counts_a_loader_that_is_off_as_off_but_its_own_filter_does_not() {
        let mods = [("efmr", true), ("eff", true), ("eff", false), ("efmr", false), ("eff", true)];
        let (total, loaders) = count_mods(mods);
        assert_eq!((total.mod_count, total.enabled_count), (5, 3));
        let mut filter =
            LoaderFilter { loaders: vec![loader("efmr", true, true), loader("eff", false, false)], filter: String::new() };
        let counts = |filter: &LoaderFilter| {
            let counts = filter.counts(total, &loaders);
            (counts.mod_count, counts.enabled_count)
        };
        assert_eq!(counts(&filter), (5, 1));
        assert!(filter.is_dormant("eff") && !filter.is_dormant("efmr"));
        filter.filter = "eff".into();
        assert_eq!(counts(&filter), (3, 2));
        assert!(!filter.is_dormant("eff") && !filter.matches("efmr"));
    }

    #[test]
    fn launch_switches_show_once_there_is_a_choice() {
        let game = |loaders: &[ModLoaderInfo]| GameInfo { mod_loaders: loaders.to_vec(), ..Default::default() };
        let one = LaunchLoaders::new(&game(&[loader("gimi", true, true)]));
        assert!(one.switches.is_empty() && !one.primary_off);
        let off = LaunchLoaders::new(&game(&[loader("gimi", true, false)]));
        assert!(off.switches.len() == 1 && off.primary_off && off.labels.is_empty());
        let two = LaunchLoaders::new(&game(&[loader("efmr", true, true), loader("eff", false, true)]));
        assert_eq!((two.switches.len(), two.count), (2, 2));
        assert_eq!(two.labels, format!("EFMR{}EFF", t!("common.listSeparator")));
    }
}
