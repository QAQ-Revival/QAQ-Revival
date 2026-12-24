//! The sections a character's Mods are sorted under: official outfits and the ones users add.

use std::fs;

use chrono::{SecondsFormat, Utc};

pub use crate::characters::{
    images::{ImageSource, NewImage},
    skins::AppearanceSection,
};
use crate::{
    characters::skins::{self, BASE_APPEARANCE_SECTION_ID, CustomSection},
    desktop::notifications::{ModsChanged, notify_mods_changed},
    games::settings::active_game_id,
    mods::{appearance, metadata::read_mod_metadata, store},
    prelude::*,
    support::operation_log::observe,
};

/// A character of the active game under the name its data is kept with.
struct Subject {
    game_id: String,
    name: String,
}

impl Subject {
    fn find(character_name: &str) -> Result<Self> {
        let game_id = active_game_id();
        let name = appearance::resolve_character(character_name, &game_id)?.display_name;
        Ok(Self { game_id, name })
    }

    fn custom(&self) -> Vec<CustomSection> {
        skins::custom_sections(&self.name, &self.game_id)
    }

    fn save(&self, sections: Vec<CustomSection>) -> Result<Vec<CustomSection>> {
        skins::set_custom_sections(&self.name, sections, &self.game_id)
    }

    fn section(&self, section_id: &str) -> Result<AppearanceSection> {
        skins::section_definition(&self.name, section_id, &self.game_id)
            .with_context(|| t!("backend.ipc.appearance.customSectionMissing"))
    }

    /// Whether a section other than `except` has this name.
    fn has_name(&self, name: &str, except: &str) -> bool {
        let sections = skins::section_definitions(&self.name, &self.game_id);
        sections.iter().any(|section| section.section_id != except && section.name.trim().to_lowercase() == name.to_lowercase())
    }

    fn notify(&self, mod_name: Option<&str>) {
        notify_mods_changed(ModsChanged {
            mod_name: mod_name.map(str::to_owned),
            resources_unchanged: true,
            ..ModsChanged::of(&self.game_id, &self.name)
        });
    }
}

fn cut(text: &str, length: usize) -> String {
    text.trim().chars().take(length).collect()
}

fn now() -> Value {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true).into()
}

/// The id of a section the user made. Official ones fail with `refusal`.
fn custom_id(section_id: &str, refusal: &str) -> Result<String> {
    let id = skins::normalize_section_id(section_id);
    ensure!(!id.is_empty(), t!("backend.ipc.appearance.sectionIdMissing"));
    ensure!(skins::is_custom_section_id(&id), t!(refusal));
    Ok(id)
}

pub fn get_character_sections(character_name: &str) -> Result<Vec<AppearanceSection>> {
    operation_log::run("character-section:list", json!({ "characterName": character_name }), || {
        let subject = Subject::find(character_name)?;
        Ok(skins::section_definitions(&subject.name, &subject.game_id))
    })
}

pub fn create_character_section(
    character_name: &str,
    name: &str,
    name_en: &str,
    cover: Option<&NewImage>,
) -> Result<AppearanceSection> {
    observe("character-section:create", &json!({ "characterName": character_name, "name": name }), || {
        let subject = Subject::find(character_name)?;
        let name = cut(name, 60);
        ensure!(!name.is_empty(), t!("backend.ipc.appearance.sectionNameEmpty"));
        ensure!(!subject.has_name(&name, ""), t!("backend.ipc.appearance.sectionAlreadyExists"));
        let id = format!("custom:{}", uuid::Uuid::new_v4());
        let section = CustomSection { id: id.clone(), name, name_en: cut(name_en, 80), created_at: now(), updated_at: now() };
        let create = || -> Result<()> {
            if let Some(cover) = cover {
                skins::save_section_cover(&subject.name, &id, cover, &subject.game_id)?;
            }
            let mut sections = subject.custom();
            sections.push(section.clone());
            subject.save(sections)?;
            Ok(())
        };
        if let Err(error) = create() {
            if let Ok(folder) = skins::section_images_dir(&subject.name, &id, &subject.game_id) {
                let _ = fs::remove_dir_all(folder);
            }
            return Err(error);
        }
        subject.notify(None);
        subject.section(&id)
    })
}

/// `None` leaves a name as it is.
pub fn update_character_section(
    character_name: &str,
    section_id: &str,
    name: Option<&str>,
    name_en: Option<&str>,
) -> Result<AppearanceSection> {
    observe("character-section:update", &json!({ "characterName": character_name, "sectionId": section_id, "name": name }), || {
        let subject = Subject::find(character_name)?;
        let id = custom_id(section_id, "backend.ipc.appearance.officialSectionReadOnly")?;
        let mut sections = subject.custom();
        let section = sections
            .iter_mut()
            .find(|section| section.id == id)
            .with_context(|| t!("backend.ipc.appearance.customSectionMissing"))?;
        let name = name.map_or_else(|| section.name.clone(), |name| cut(name, 60));
        ensure!(!name.is_empty(), t!("backend.ipc.appearance.sectionNameEmpty"));
        ensure!(!subject.has_name(&name, &id), t!("backend.ipc.appearance.sectionAlreadyExists"));
        section.name = name;
        if let Some(name_en) = name_en {
            section.name_en = cut(name_en, 80);
        }
        section.updated_at = now();
        subject.save(sections)?;
        subject.notify(None);
        subject.section(&id)
    })
}

/// Deletes a section. Its Mods go back to the character's own look; returns how many.
pub fn delete_character_section(character_name: &str, section_id: &str) -> Result<usize> {
    observe("character-section:delete", &json!({ "characterName": character_name, "sectionId": section_id }), || {
        let subject = Subject::find(character_name)?;
        let id = custom_id(section_id, "backend.ipc.appearance.officialSectionCannotDelete")?;
        let sections = subject.custom();
        ensure!(sections.iter().any(|section| section.id == id), t!("backend.ipc.appearance.customSectionMissing"));
        let mut mods = appearance::character_mod_records(&subject.name, &subject.game_id);
        mods.retain(|item| appearance::stored_section_id(&read_mod_metadata(&item.mod_dir)) == id);
        let deleted = store::transaction(|| {
            for item in &mods {
                appearance::write_section_metadata(
                    &item.mod_dir,
                    &subject.name,
                    BASE_APPEARANCE_SECTION_ID,
                    &subject.game_id,
                    "section-deleted",
                )?;
            }
            subject.save(sections.iter().filter(|section| section.id != id).cloned().collect())?;
            Ok(())
        });
        if let Err(error) = deleted {
            // The sections are in the configuration, which the transaction does not cover.
            if let Err(error) = subject.save(sections) {
                warn!("the deleted section of {} was not put back: {error:#}", subject.name);
            }
            bail!(t!("backend.ipc.appearance.deleteRollbackFailed", reason = format!("{error:#}")));
        }
        if let Ok(folder) = skins::section_images_dir(&subject.name, &id, &subject.game_id) {
            let _ = fs::remove_dir_all(folder);
        }
        subject.notify(None);
        Ok(mods.len())
    })
}

pub fn set_character_section_cover(character_name: &str, section_id: &str, image: &NewImage) -> Result<ImageSource> {
    observe("character-section:set-cover", &json!({ "characterName": character_name, "sectionId": section_id }), || {
        let subject = Subject::find(character_name)?;
        let id = skins::normalize_section_id(section_id);
        ensure!(!id.is_empty(), t!("backend.ipc.appearance.sectionOrCoverMissing"));
        ensure!(subject.custom().iter().any(|section| section.id == id), t!("backend.ipc.appearance.customCoverOnly"));
        let cover = skins::save_section_cover(&subject.name, &id, image, &subject.game_id)?;
        subject.notify(None);
        Ok(cover)
    })
}

/// Sorts a Mod under a section, the character's own look for an empty id. Returns the section used.
pub fn assign_mod_to_character_section(character_name: &str, mod_name: &str, section_id: &str) -> Result<String> {
    let input = json!({ "characterName": character_name, "modName": mod_name, "sectionId": section_id });
    observe("character-section:assign-mod", &input, || {
        let subject = Subject::find(character_name)?;
        let name = skins::assert_safe_path_segment(mod_name, &t!("backend.validation.modName"))?;
        let id = Some(skins::normalize_section_id(section_id)).filter(|id| !id.is_empty());
        let id = id.unwrap_or_else(|| BASE_APPEARANCE_SECTION_ID.to_owned());
        let known = skins::section_definition(&subject.name, &id, &subject.game_id).is_some();
        ensure!(known, t!("backend.ipc.appearance.targetSectionMissing"));
        let found = appearance::resolve_existing_mod_directory(&subject.name, &name, &subject.game_id)?
            .with_context(|| t!("backend.developer.export.modFolderMissing"))?;
        let assigned = appearance::write_section_metadata(&found.mod_path, &subject.name, &id, &subject.game_id, "user")?;
        subject.notify(Some(&name));
        Ok(assigned.section_id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::support::testing;

    #[test]
    fn a_section_lives_from_its_name_to_its_last_mod() {
        let _exclusive = testing::exclusive();
        let before = config::current();
        let mods = tempfile::tempdir().unwrap();
        for name in ["红裙", "DISABLED_蓝裙"] {
            fs::create_dir_all(mods.path().join("测试角色").join(name)).unwrap();
        }
        config::update(|config| {
            config.set("activeGameId", "zzz");
            config.set("games", json!([{ "id": "zzz", "name": "绝区零", "modFolderPath": mods.path() }]));
            Ok(())
        })
        .unwrap();

        let made = create_character_section("测试角色", " 泳装 ", "Swimsuit", None).unwrap();
        assert_eq!((made.name.as_str(), made.name_en.as_str()), ("泳装", "Swimsuit"));
        assert!(create_character_section("测试角色", "泳装", "", None).is_err(), "a name is there once");
        assert!(create_character_section("测试角色", " ", "", None).is_err());
        assert_eq!(assign_mod_to_character_section("测试角色", "蓝裙", &made.section_id).unwrap(), made.section_id);
        assert!(assign_mod_to_character_section("测试角色", "红裙", "custom:none").is_err());
        assert!(assign_mod_to_character_section("测试角色", "没有", "").is_err());

        let renamed = update_character_section("测试角色", &made.section_id, Some("夏日"), None).unwrap();
        assert_eq!((renamed.name.as_str(), renamed.name_en.as_str()), ("夏日", "Swimsuit"));
        assert!(update_character_section("测试角色", BASE_APPEARANCE_SECTION_ID, Some("x"), None).is_err());
        assert!(get_character_sections("测试角色").unwrap().iter().any(|section| section.section_id == made.section_id));

        let folder = mods.path().join("测试角色").join("DISABLED_蓝裙");
        assert_eq!(appearance::stored_section_id(&read_mod_metadata(&folder)), made.section_id);
        assert_eq!(delete_character_section("测试角色", &made.section_id).unwrap(), 1);
        assert_eq!(appearance::stored_section_id(&read_mod_metadata(&folder)), BASE_APPEARANCE_SECTION_ID);
        assert!(get_character_sections("测试角色").unwrap().iter().all(|section| section.section_id != made.section_id));
        assert!(delete_character_section("测试角色", &made.section_id).is_err());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0, "a Mod's folder is never written to");

        config::update(|config| {
            *config = (*before).clone();
            Ok(())
        })
        .unwrap();
    }
}
