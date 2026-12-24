//! The outfits Mods are sorted under.

use std::path::PathBuf;

use qaqr_core::{
    api::appearance::{
        NewImage, assign_mod_to_character_section, create_character_section, delete_character_section,
        set_character_section_cover, update_character_section,
    },
    characters::skins::BASE_APPEARANCE_SECTION_ID,
    error::Result,
    task,
    view::sections,
};
use qaqr_ui::prelude::*;

use super::CharacterMods;
use crate::mods::say;

/// What the dialog of an own outfit saves.
#[derive(Clone, Debug, Default)]
pub struct SectionEdit {
    /// The outfit to change, a new one without.
    pub id: Option<String>,
    pub name: String,
    pub name_en: String,
    pub cover: Option<PathBuf>,
}

impl CharacterMods {
    pub fn section_name(&self, id: &str) -> SharedString {
        self.sections.iter().find(|section| section.section_id == id).map(sections::name).unwrap_or_default().into()
    }

    /// Saves an own outfit and opens it. The error is for the dialog.
    pub fn save_section(&mut self, edit: SectionEdit, cx: &mut Context<Self>) -> Task<Result<()>> {
        self.section_busy = true;
        cx.notify();
        let character = self.character.to_string();
        let (name, created) = (edit.name.clone(), edit.id.is_none());
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || {
                let cover = edit.cover.map(NewImage::File);
                match &edit.id {
                    None => create_character_section(&character, &edit.name, &edit.name_en, cover.as_ref()),
                    Some(id) => {
                        let section = update_character_section(&character, id, Some(&edit.name), Some(&edit.name_en))?;
                        if let Some(cover) = &cover {
                            set_character_section_cover(&character, id, cover)?;
                        }
                        Ok(section)
                    }
                }
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.section_busy = false;
                if let Ok(section) = &result {
                    // The list knows the new outfit only after it was read again.
                    if !this.sections.iter().any(|known| known.section_id == section.section_id) {
                        this.sections.push(section.clone());
                    }
                    this.open_section(&section.section_id, cx);
                    let key = if created { "mods.sections.created" } else { "mods.sections.updated" };
                    say::success(t!(key, name = name), cx);
                    this.reload(cx);
                }
                cx.notify();
            });
            result.map(|_| ())
        })
    }

    /// Deletes an own outfit. Its Mods go back to the character's own look.
    pub fn delete_section(&mut self, id: &str, cx: &mut Context<Self>) -> Task<Result<()>> {
        self.section_busy = true;
        cx.notify();
        let (character, id) = (self.character.to_string(), id.to_owned());
        cx.spawn(async move |this, cx| {
            let deleted = id.clone();
            let result = task::attempt(move || delete_character_section(&character, &deleted)).await;
            let _ = this.update(cx, |this, cx| {
                this.section_busy = false;
                if let Ok(moved) = &result {
                    this.sections.retain(|section| section.section_id != id);
                    if *this.section == *id {
                        this.open_section(BASE_APPEARANCE_SECTION_ID, cx);
                    }
                    this.arrange();
                    let text = match moved {
                        0 => t!("mods.sections.deleted"),
                        count => t!("mods.sections.deletedAndReassigned", reassignedCount = count),
                    };
                    say::success(text, cx);
                    this.reload(cx);
                }
                cx.notify();
            });
            result.map(|_| ())
        })
    }

    /// Sorts Mods under another outfit. With `follow` that outfit opens and shows the Mod.
    pub fn move_to_section(&mut self, names: Vec<SharedString>, id: &str, follow: bool, cx: &mut Context<Self>) {
        let is_moved = |name: &SharedString| {
            self.get(name).is_some_and(|item| !item.companion && item.appearance_section_id != id)
        };
        let moved: Vec<SharedString> = names.iter().filter(|name| is_moved(name)).cloned().collect();
        if moved.is_empty() {
            if let Some(label) = names.iter().filter_map(|name| self.get(name)?.loader_label.clone()).next()
                && names.iter().any(|name| self.get(name).is_some_and(|item| item.companion))
            {
                say::info(t!("desktop.mods.sectionFixed", loader = label), cx);
            }
            return;
        }
        for item in &mut self.mods {
            if moved.iter().any(|name| **name == *item.name) {
                item.appearance_section_id = id.to_owned();
            }
        }
        self.section_busy = true;
        self.stop_choosing();
        if follow {
            self.wanted = Some(moved[0].clone());
            self.show(moved[0].clone(), cx);
        } else {
            self.arrange();
            self.reselect(cx);
        }
        cx.notify();
        let (character, section, id) = (self.character.to_string(), self.section_name(id), id.to_owned());
        let title = self.get(&moved[0]).map(|item| self.short_title(item)).unwrap_or_default();
        cx.spawn(async move |this, cx| {
            let count = moved.len();
            let result = task::attempt(move || {
                for name in &moved {
                    assign_mod_to_character_section(&character, name, &id)?;
                }
                Ok(())
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.section_busy = false;
                match result {
                    Ok(()) if count == 1 => {
                        say::success(t!("mods.sections.modMoved", movedModName = title, sectionName = section), cx);
                    }
                    Ok(()) => say::success(t!("desktop.mods.sectionMoved", count = count, sectionName = section), cx),
                    Err(error) => say::error(error.to_string(), cx),
                }
                this.reload(cx);
                cx.notify();
            });
        })
        .detach();
    }
}
