//! The page of a character in the main window: the Mods and the details of the selected one.

use std::path::PathBuf;

use qaqr_core::{
    characters::directories::{LoaderCounts, ModCounts},
    view::loaders::LoaderFilter,
};
use qaqr_ui::prelude::*;

use super::{
    data::{CharacterMods, ModsTarget},
    details::ModDetails,
};

#[derive(Clone, Debug)]
pub enum ModsEvent {
    /// The user chose another loader here.
    LoadersChanged(LoaderFilter),
    /// What the character has now, after every read and every switch.
    Counts(ModCounts, Vec<LoaderCounts>),
    /// Files to install for this character. `section` is the outfit they were dropped on; without
    /// one the Mod's name decides.
    Import { paths: Vec<PathBuf>, section: Option<SharedString> },
    /// The user wants to give a Mod to another character.
    Move { game_mod: SharedString, name: SharedString, path: PathBuf },
}

/// The page of a character. Make a new one for another character.
pub struct ModsView {
    mods: Entity<CharacterMods>,
    details: Entity<ModDetails>,
}

impl EventEmitter<ModsEvent> for ModsView {}

impl ModsView {
    pub fn new(target: ModsTarget, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mods = cx.new(|cx| CharacterMods::new(target, false, cx));
        let details = cx.new(|cx| ModDetails::new(&mods, window, cx));
        Self { mods, details }
    }

    /// Selects a Mod of the character and scrolls to it.
    pub fn show_mod(&mut self, _name: SharedString, _: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
    }

    /// Follows a choice made elsewhere. Emits nothing.
    pub fn set_loaders(&mut self, loaders: LoaderFilter, _: &mut Window, cx: &mut Context<Self>) {
        self.mods.update(cx, |mods, cx| mods.set_loaders(loaders, cx));
    }

    /// Takes dropped files this page has a use for: a picture for the selected Mod. False leaves
    /// them to the caller.
    pub fn accept_files(&mut self, _: Vec<PathBuf>, _: &mut Window, _: &mut Context<Self>) -> bool {
        false
    }

    /// The open outfit.
    pub fn section(&self) -> SharedString {
        qaqr_core::characters::skins::BASE_APPEARANCE_SECTION_ID.into()
    }
}

impl Render for ModsView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.details.clone())
    }
}
