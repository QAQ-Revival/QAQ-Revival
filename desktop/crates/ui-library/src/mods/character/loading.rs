//! Reading the list, and following what changes it.

use std::collections::HashSet;

use qaqr_core::{
    api::{
        appearance::AppearanceSection,
        developer::MARKED_MODS_CHANGED,
        mods::{HOTKEYS_CHANGED, ModList, ShownPreview, TOGGLE_QUEUE_CHANGED, get_mods},
    },
    characters::skins::{BASE_APPEARANCE_SECTION_ID, SectionKind},
    desktop::notifications::{ALL_CHARACTERS, ChangeReason, MODS_CHANGED, ModsChanged},
    task,
    view::{mod_list, names, sections, switches},
};
use qaqr_ui::prelude::*;

use super::{CharacterMods, CharacterModsEvent};
use crate::mods::say;

/// Mods without an outfit of their own need the character's own look to be listed under.
pub(super) fn with_base_section(mut sections: Vec<AppearanceSection>) -> Vec<AppearanceSection> {
    if !sections.iter().any(|section| section.section_id == BASE_APPEARANCE_SECTION_ID) {
        sections.insert(
            0,
            AppearanceSection {
                id: BASE_APPEARANCE_SECTION_ID.into(),
                section_id: BASE_APPEARANCE_SECTION_ID.into(),
                kind: SectionKind::Base,
                name_zh: t!("mods.sections.originalCharacter"),
                ..Default::default()
            },
        );
    }
    sections
}

impl CharacterMods {
    pub(super) fn listen(cx: &mut Context<Self>) -> Vec<Task<()>> {
        let mods = cx.spawn(async move |this, cx| {
            let mut changes = MODS_CHANGED.stream();
            while let Some(change) = changes.next().await {
                if this.update(cx, |this, cx| this.follow(change, cx)).is_err() {
                    break;
                }
            }
        });
        let queue = cx.spawn(async move |this, cx| {
            let mut changes = TOGGLE_QUEUE_CHANGED.stream();
            while let Some(change) = changes.next().await {
                let known = this.update(cx, |this, cx| {
                    if *change.game_id != *this.game_id || *change.character_name != *this.character {
                        return;
                    }
                    this.switches.accept(change.queue);
                    switches::apply_batch(&mut this.mods, &change.applied);
                    this.count();
                    this.emit_counts(cx);
                    cx.notify();
                });
                if known.is_err() {
                    break;
                }
            }
        });
        let keys = cx.spawn(async move |this, cx| {
            let mut changes = HOTKEYS_CHANGED.stream();
            while let Some(change) = changes.next().await {
                let known = this.update(cx, |this, cx| {
                    let ours = *change.game_id == *this.game_id
                        && change.character_name.as_deref().is_none_or(|name| name == ALL_CHARACTERS || name == &*this.character);
                    let changed = change.mod_name.map(SharedString::from).or_else(|| this.selected.clone());
                    if let Some(name) = changed.filter(|_| ours) {
                        cx.emit(CharacterModsEvent::DetailsChanged(name));
                    }
                });
                if known.is_err() {
                    break;
                }
            }
        });
        let marks = cx.spawn(async move |this, cx| {
            let mut changes = MARKED_MODS_CHANGED.stream();
            while let Some(change) = changes.next().await {
                let known = this.update(cx, |this, cx| {
                    if change.game_id.is_empty() || *change.game_id == *this.game_id {
                        this.reload(cx);
                    }
                });
                if known.is_err() {
                    break;
                }
            }
        });
        vec![mods, queue, keys, marks]
    }

    fn follow(&mut self, change: ModsChanged, cx: &mut Context<Self>) {
        if !change.game_id.is_empty() && *change.game_id != *self.game_id {
            return;
        }
        let ours = *change.character_name == *self.character;
        match (change.reason, change.preview, change.mod_name) {
            (ChangeReason::Preview, Some(preview), Some(name)) if ours => {
                if let Some(item) = self.mods.iter_mut().find(|item| item.name == name) {
                    item.preview = preview.image.clone();
                }
                self.cover_revision += 1;
                let name = SharedString::from(name);
                match (preview.image, preview.image_id) {
                    (Some(image), Some(image_id)) if !preview.gallery_changed => {
                        cx.emit(CharacterModsEvent::PreviewShown(name, ShownPreview { image, image_id }));
                    }
                    _ => cx.emit(CharacterModsEvent::DetailsChanged(name)),
                }
                cx.notify();
            }
            _ if ours || change.character_name == ALL_CHARACTERS => self.reload(cx),
            _ => {}
        }
    }

    /// Reads the list again. Changes that arrive meanwhile cause one more reading.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if self.reading {
            self.read_again = true;
            return;
        }
        self.reading = true;
        cx.notify();
        let character = self.character.to_string();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || get_mods(&character)).await;
            let _ = this.update(cx, |this, cx| {
                this.reading = false;
                // A list that is already old is not shown, unless there is none yet.
                let outdated = std::mem::take(&mut this.read_again);
                if !outdated || !this.loaded {
                    match result {
                        Ok(list) => this.receive(list, cx),
                        Err(error) => {
                            this.error = Some(error.to_string().into());
                            this.wanted = None;
                        }
                    }
                }
                if outdated {
                    this.reload(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn receive(&mut self, list: ModList, cx: &mut Context<Self>) {
        let first = !std::mem::replace(&mut self.loaded, true);
        self.error = None;
        let known: HashSet<String> = self.mods.drain(..).map(|item| item.name).collect();
        self.mods = list.mods;
        self.sections = with_base_section(list.sections);
        self.aliases = list.character_aliases;
        self.character_keys = names::character_keys(&self.character, self.aliases.iter().map(String::as_str));
        self.covers_deferred = list.covers_deferred;
        self.switches.accept(list.toggle_queue);
        self.tags = mod_list::tags(&self.mods).into();
        // Tags that no Mod has any more would hide everything without a way to lift them.
        let tags = self.tags.clone();
        self.tag_filter.retain(|tag| tags.iter().any(|known| known.0 == *tag));

        // A Mod that has just arrived is never left hidden by the loader filter.
        let is_hidden = |item: &qaqr_core::api::mods::Mod| {
            !self.loaders.matches(item.loader.as_deref().unwrap_or_default()) && !known.contains(&item.name)
        };
        if !first && self.mods.iter().any(is_hidden) {
            self.loaders.select(&self.game_id, "");
            cx.emit(CharacterModsEvent::LoadersChanged(self.loaders.clone()));
        }
        self.order.observe(&self.mods, &self.loaders);

        // The page opens with an outfit that has Mods. Later an empty one stays open: the user
        // chose it, perhaps to put something into it.
        let exists = self.sections.iter().any(|section| *section.section_id == *self.section);
        if first || !exists {
            self.section = sections::first_open(&self.mods, &self.sections, &self.section).to_owned().into();
        }

        self.arrange();
        if first {
            cx.emit(CharacterModsEvent::Loaded);
        }
        let mods = &self.mods;
        self.chosen.retain(|name| mods.iter().any(|item| *item.name == **name));
        match self.wanted.take() {
            Some(name) if self.get(&name).is_some() => self.show(name, cx),
            wanted => {
                if let Some(name) = wanted {
                    say::error(t!("mods.library.notFound", modName = name), cx);
                }
                self.reselect(cx);
            }
        }
        self.emit_counts(cx);
        // The same name may be another version of the Mod now.
        if let Some(name) = self.selected.clone().filter(|_| !first) {
            cx.emit(CharacterModsEvent::DetailsChanged(name));
        }
    }
}
