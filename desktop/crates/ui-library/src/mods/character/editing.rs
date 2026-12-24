//! Everything done to a Mod besides switching it.

use std::{collections::BTreeMap, path::PathBuf};

use qaqr_core::{
    api::{
        characters::save_mod_order,
        desktop::open_mod_folder,
        developer::{ModMetaPatch, dev_mark_mod, dev_unmark_mod, set_mod_meta},
        imports::fix_run_mod,
        mods::{
            ShownPreview, delete_mod, pin_mod, rename_mod, select_mod_preview, set_mod_preview,
            set_mod_preview_from_clipboard, set_mod_preview_from_data,
        },
        overlay::{ManagerTarget, open_manager_view, set_mod_marked},
        presets::{list_mod_ini_backups, reset_mod_ini, restore_mod_ini_backup},
    },
    error::Result,
    task,
    view::mod_list::ModSort,
};
use qaqr_ui::prelude::*;

use super::{Backups, CharacterMods, CharacterModsEvent};
use crate::mods::say;

impl CharacterMods {
    /// Runs `work` with the character's name and hands the result to `then`.
    fn work<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce(&str) -> Result<T> + Send + 'static,
        then: impl FnOnce(&mut Self, Result<T>, &mut Context<Self>) + 'static,
    ) {
        let character = self.character.to_string();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || work(&character)).await;
            let _ = this.update(cx, |this, cx| then(this, result, cx));
        })
        .detach();
    }

    /// The title of a Mod.
    pub fn title(&self, name: &str) -> SharedString {
        self.get(name).map_or_else(|| name.to_owned(), |item| item.display_name.clone()).into()
    }

    pub fn pin(&mut self, name: &str, pinned: bool, cx: &mut Context<Self>) {
        for item in &mut self.mods {
            if item.name == name {
                item.pinned = pinned;
                item.pinned_index = pinned.then_some(0);
            } else if pinned {
                item.pinned_index = item.pinned_index.map(|index| index + 1);
            }
        }
        self.arrange();
        if pinned {
            cx.emit(CharacterModsEvent::Reveal(name.to_owned().into()));
        }
        cx.notify();
        let (name, title) = (name.to_owned(), self.title(name));
        self.work(
            cx,
            move |character| pin_mod(character, &name, Some(pinned)),
            move |this, result, cx| {
                match result {
                    Ok(true) => say::success(t!("mods.pin.added", modName = title), cx),
                    Ok(false) => say::success(t!("mods.pin.removed", modName = title), cx),
                    Err(error) => say::error(t!("mods.pin.failed", error = error), cx),
                }
                this.reload(cx);
            },
        );
    }

    /// Gives a Mod another title. The answer tells a dialog whether it can close.
    pub fn rename(&mut self, name: &str, title: &str, cx: &mut Context<Self>) -> Task<bool> {
        let title = title.trim().to_owned();
        if title.is_empty() {
            say::error(t!("common.errors.nameRequired"), cx);
            return Task::ready(false);
        }
        if *self.title(name) == *title {
            return Task::ready(true);
        }
        let (character, name) = (self.character.to_string(), name.to_owned());
        cx.spawn(async move |this, cx| {
            let asked = title.clone();
            let result = task::attempt(move || rename_mod(&character, &name, &asked)).await;
            let done = this.update(cx, |this, cx| match result {
                Ok(name) => {
                    say::success(t!("mods.status.renamed", nextName = title), cx);
                    this.wanted = Some(name.into());
                    this.reload(cx);
                    true
                }
                Err(error) => {
                    say::error(t!("mods.errors.renameWithReason", error = error), cx);
                    false
                }
            });
            done.unwrap_or(true)
        })
    }

    /// Moves Mods to the recycle bin. The Mod after them is selected next.
    pub fn delete(&mut self, names: Vec<SharedString>, cx: &mut Context<Self>) -> Task<()> {
        let character = self.character.to_string();
        let next = self.neighbour_of(&names);
        cx.spawn(async move |this, cx| {
            let one = names.len() == 1;
            let requested = names.clone();
            let result = task::attempt(move || {
                let mut deleted = Vec::new();
                let mut failure = None;
                for name in requested {
                    match delete_mod(&character, &name, None) {
                        Ok(()) => deleted.push(name),
                        Err(error) => failure = failure.or(Some(error)),
                    }
                }
                Ok((deleted, failure))
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                let (deleted, failure) = result.unwrap_or_else(|error| (Vec::new(), Some(error)));
                if this.selected.as_ref().is_some_and(|name| deleted.contains(name)) {
                    this.set_selected(next, cx);
                }
                this.chosen.retain(|name| !deleted.contains(name));
                this.mods.retain(|item| !deleted.iter().any(|name| **name == *item.name));
                this.arrange();
                match failure {
                    Some(error) => say::error(t!("common.errors.deleteWithReason", error = error), cx),
                    None if one => say::success(t!("mods.delete.recycled"), cx),
                    None => say::success(t!("mods.delete.selectedRecycled", count = deleted.len()), cx),
                }
                this.reload(cx);
                cx.notify();
            });
        })
    }

    /// The Mod to go on with when these are gone.
    fn neighbour_of(&self, names: &[SharedString]) -> Option<SharedString> {
        let position = names.iter().filter_map(|name| self.position(name)).min()?;
        let stays = |card: usize| {
            let name = &self.card(card)?.0.name;
            (!names.iter().any(|gone| **gone == **name)).then(|| SharedString::from(name.clone()))
        };
        (position..self.cards().len()).chain((0..position).rev()).find_map(stays)
    }

    /// Puts cards before another one, as they were dragged. The order is saved and used from now on.
    pub fn move_cards(&mut self, cards: &[usize], before: usize, cx: &mut Context<Self>) {
        // A card of several versions carries all of them.
        let variants = |card: usize| -> Vec<usize> {
            let Some(card) = self.cards.get(card) else { return Vec::new() };
            match card.collection.and_then(|index| self.grouped.collections.get(index)) {
                Some(collection) => collection.variants.iter().map(|variant| variant.index).collect(),
                None => vec![card.index],
            }
        };
        let count = self.cards.len();
        let stay = |range: std::ops::Range<usize>| range.filter(|card| !cards.contains(card));
        let order: Vec<usize> = stay(0..before.min(count))
            .chain(cards.iter().copied())
            .chain(stay(before.min(count)..count))
            .flat_map(variants)
            .collect();
        let mut arrangement = std::mem::take(&mut self.order);
        let names = arrangement.place(&self.mods, &order, &self.section);
        self.order = arrangement;
        self.sort = ModSort::Custom;
        self.sort.save();
        self.arrange();
        cx.notify();
        self.work(
            cx,
            move |character| save_mod_order(character, names),
            |_, result, cx| {
                if let Err(error) = result {
                    say::error(error.to_string(), cx);
                }
            },
        );
    }

    pub fn open_folder(&mut self, name: &str, cx: &mut Context<Self>) {
        let name = name.to_owned();
        self.work(cx, move |character| open_mod_folder(character, &name), |_, result, cx| {
            if let Err(error) = result {
                say::error(error.to_string(), cx);
            }
        });
    }

    /// Leads from the in-game window to this Mod in the main one.
    pub fn show_in_manager(&mut self, name: &str, _: &mut Context<Self>) {
        open_manager_view(ManagerTarget {
            character_name: self.character.to_string(),
            mod_name: Some(name.to_owned()),
        });
    }

    /// Opens the repair program, asking for it first when none is known.
    pub fn repair(&mut self, name: &str, cx: &mut Context<Self>) {
        let (name, game) = (name.to_owned(), self.game_id.to_string());
        self.work(cx, move |character| fix_run_mod(character, &name, &game), |this, result, cx| match result {
            Ok(Some(_)) => {
                // It leaves new backups.
                this.backups = None;
                say::success(t!("characters.fixer.opened"), cx);
            }
            Ok(None) => {}
            Err(error) => say::error(error.to_string(), cx),
        });
    }

    /// Reads the scripts again for the variables that are remembered.
    pub fn reset_states(&mut self, name: &str, cx: &mut Context<Self>) {
        let (name, title) = (name.to_owned(), self.title(name));
        self.work(cx, move |character| reset_mod_ini(character, &name), move |_, result, cx| match result {
            Ok(count) => say::success(t!("mods.ini.resetSuccess", name = title, restoredCount = count), cx),
            Err(error) => say::error(t!("mods.ini.resetFailed", message = error), cx),
        });
    }

    /// The backups repair programs left of the scripts, the newest first. The first call for a Mod
    /// reads them; the windows are drawn again when they are there.
    pub fn backups(&mut self, name: &str, cx: &mut Context<Self>) -> Backups {
        if let Some((known, backups)) = &self.backups
            && **known == *name
        {
            return backups.clone();
        }
        let name = SharedString::from(name.to_owned());
        self.backups = Some((name.clone(), Backups::Reading));
        let asked = name.clone();
        self.work(cx, move |character| list_mod_ini_backups(character, &asked), move |this, result, cx| {
            if this.backups.as_ref().is_some_and(|(known, _)| *known == name) {
                let backups = match result {
                    Ok(backups) => Backups::Read(backups.into()),
                    Err(error) => Backups::Failed(error.to_string().into()),
                };
                this.backups = Some((name, backups));
                cx.refresh_windows();
            }
        });
        Backups::Reading
    }

    /// Writes a backup to an archive and shows it. The Mod stays as it is.
    pub fn export_backup(&mut self, name: &str, stamp: &str, cx: &mut Context<Self>) -> Task<()> {
        let (character, title) = (self.character.to_string(), self.title(name));
        let (name, stamp) = (name.to_owned(), stamp.to_owned());
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || restore_mod_ini_backup(&character, &name, &stamp)).await;
            let _ = this.update(cx, |_, cx| match result {
                Ok(archive) => {
                    say::success(t!("mods.rollback.completed", name = title, restoredCount = archive.count), cx);
                }
                Err(error) => say::error(error.to_string(), cx),
            });
        })
    }

    pub fn copy_path(&self, name: &str, cx: &mut Context<Self>) {
        if let Some(item) = self.get(name) {
            cx.write_to_clipboard(ClipboardItem::new_string(item.path.display().to_string()));
            say::success(t!("mods.pathCopied"), cx);
        }
    }

    /// Changes notes, tags or names of keys. `change` carries the edit over to the list.
    fn edit_meta(
        &mut self,
        name: &str,
        patch: ModMetaPatch,
        change: impl FnOnce(&mut qaqr_core::api::mods::Mod) + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let Some(path) = self.get(name).map(|item| item.path.clone()) else { return Task::ready(Ok(())) };
        let name = name.to_owned();
        cx.spawn(async move |this, cx| {
            task::attempt(move || set_mod_meta(&path, patch)).await?;
            let _ = this.update(cx, |this, cx| {
                if let Some(item) = this.mods.iter_mut().find(|item| item.name == name) {
                    change(item);
                }
                this.tags = qaqr_core::view::mod_list::tags(&this.mods).into();
                this.arrange();
                cx.notify();
            });
            Ok(())
        })
    }

    pub fn set_notes(&mut self, name: &str, notes: String, cx: &mut Context<Self>) -> Task<Result<()>> {
        let patch = ModMetaPatch { notes: Some(notes.clone()), ..Default::default() };
        self.edit_meta(name, patch, move |item| item.notes = notes, cx)
    }

    pub fn set_tags(&mut self, name: &str, tags: Vec<String>, cx: &mut Context<Self>) -> Task<Result<()>> {
        let patch = ModMetaPatch { tags: Some(tags.clone()), ..Default::default() };
        self.edit_meta(name, patch, move |item| item.tags = tags, cx)
    }

    /// Names a key; an empty name brings the script's own back.
    pub fn set_key_name(&mut self, name: &str, key: String, title: String, cx: &mut Context<Self>) -> Task<Result<()>> {
        let title = title.trim().to_owned();
        let names = BTreeMap::from([(key.clone(), title.clone())]);
        let patch = ModMetaPatch { hotkey_aliases: Some(names), ..Default::default() };
        let change = move |item: &mut qaqr_core::api::mods::Mod| {
            if title.is_empty() {
                item.hotkey_aliases.remove(&key);
            } else {
                item.hotkey_aliases.insert(key, title);
            }
        };
        self.edit_meta(name, patch, change, cx)
    }

    // Pictures.

    /// Shows a picture at once on the card and in the details.
    fn show_preview(&mut self, name: &str, shown: ShownPreview, cx: &mut Context<Self>) {
        if let Some(item) = self.mods.iter_mut().find(|item| item.name == name) {
            item.preview = Some(shown.image.clone());
        }
        self.cover_revision += 1;
        cx.notify();
    }

    /// Chooses one of a Mod's pictures for its card.
    pub fn choose_preview(&mut self, name: &str, shown: ShownPreview, cx: &mut Context<Self>) {
        let (id, game) = (shown.image_id.clone(), self.game_id.to_string());
        self.show_preview(name, shown, cx);
        let name = name.to_owned();
        let changed = SharedString::from(name.clone());
        self.work(
            cx,
            move |character| select_mod_preview(character, &name, &id, Some(&game)),
            move |_, result, cx| {
                if let Err(error) = result {
                    say::error(t!("mods.preview.saveFailed", error = error), cx);
                    cx.emit(CharacterModsEvent::DetailsChanged(changed));
                }
            },
        );
    }

    fn new_preview(&mut self, name: &str, result: Result<ShownPreview>, text: &str, cx: &mut Context<Self>) {
        match result {
            Ok(shown) => {
                self.show_preview(name, shown, cx);
                cx.emit(CharacterModsEvent::DetailsChanged(name.to_owned().into()));
                say::success(t!(text), cx);
            }
            Err(error) => say::error(t!("mods.preview.saveFailed", error = error), cx),
        }
    }

    pub fn set_preview_file(&mut self, name: &str, file: PathBuf, cx: &mut Context<Self>) {
        let (name, changed) = (name.to_owned(), name.to_owned());
        self.work(
            cx,
            move |character| set_mod_preview(character, &name, &file),
            move |this, result, cx| this.new_preview(&changed, result, "mods.preview.updated", cx),
        );
    }

    pub fn set_preview_bytes(&mut self, name: &str, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let (name, changed) = (name.to_owned(), name.to_owned());
        self.work(
            cx,
            move |character| set_mod_preview_from_data(character, &name, bytes),
            move |this, result, cx| this.new_preview(&changed, result, "mods.preview.updated", cx),
        );
    }

    /// Uses the picture on the clipboard.
    pub fn paste_preview(&mut self, name: &str, cx: &mut Context<Self>) {
        let (name, changed) = (name.to_owned(), name.to_owned());
        self.work(
            cx,
            move |character| set_mod_preview_from_clipboard(character, &name),
            move |this, result, cx| match result.transpose() {
                Some(result) => this.new_preview(&changed, result, "mods.preview.pasted", cx),
                None => say::info(t!("mods.preview.clipboardNoImage"), cx),
            },
        );
    }

    // Marks of developer mode.

    pub fn mark(&mut self, name: &str, marked: bool, cx: &mut Context<Self>) {
        let Some(item) = self.mods.iter_mut().find(|item| item.name == name) else { return };
        item.marked = marked;
        let (path, name, game) = (item.path.clone(), name.to_owned(), self.game_id.to_string());
        let overlay = self.overlay;
        cx.notify();
        self.work(
            cx,
            move |character| {
                // The in-game window marks without the developer kit.
                if overlay {
                    return set_mod_marked(character, &name, marked);
                }
                if marked { dev_mark_mod(&game, character, &name, &path) } else { dev_unmark_mod(&game, character, &name) }
            },
            |this, result, cx| {
                if let Err(error) = result {
                    say::error(error.to_string(), cx);
                    this.reload(cx);
                }
            },
        );
    }
}
