//! The sections a character's Mods are sorted under: official outfits and the ones users add.

use crate::prelude::*;

pub use crate::characters::{
    images::{ImageSource, NewImage},
    skins::AppearanceSection,
};

pub fn get_character_sections(_character_name: &str) -> Result<Vec<AppearanceSection>> {
    todo!()
}

pub fn create_character_section(
    _character_name: &str,
    _name: &str,
    _name_en: &str,
    _cover: Option<&NewImage>,
) -> Result<AppearanceSection> {
    todo!()
}

/// `None` leaves a name as it is.
pub fn update_character_section(
    _character_name: &str,
    _section_id: &str,
    _name: Option<&str>,
    _name_en: Option<&str>,
) -> Result<AppearanceSection> {
    todo!()
}

/// Deletes a section. Its Mods go back to the character's own look; returns how many.
pub fn delete_character_section(_character_name: &str, _section_id: &str) -> Result<usize> {
    todo!()
}

pub fn set_character_section_cover(_character_name: &str, _section_id: &str, _image: &NewImage) -> Result<ImageSource> {
    todo!()
}

/// Sorts a Mod under a section, the character's own look for an empty id. Returns the section used.
pub fn assign_mod_to_character_section(_character_name: &str, _mod_name: &str, _section_id: &str) -> Result<String> {
    todo!()
}
