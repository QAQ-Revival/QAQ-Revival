//! The outfits of a character as its page names them.

use super::mod_list::section_of;
use crate::{
    characters::skins::{AppearanceSection, BASE_APPEARANCE_SECTION_ID, SectionKind},
    mods::library::Mod,
    t,
};

fn is_base(section: &AppearanceSection) -> bool {
    section.section_id.is_empty() || section.section_id == BASE_APPEARANCE_SECTION_ID || section.kind == SectionKind::Base
}

fn first_filled<'a>(texts: impl IntoIterator<Item = &'a String>) -> Option<String> {
    texts.into_iter().find(|text| !text.is_empty()).cloned()
}

pub fn name(section: &AppearanceSection) -> String {
    let unnamed = if is_base(section) { "mods.sections.originalCharacter" } else { "mods.sections.unnamed" };
    first_filled([&section.name_zh, &section.name]).unwrap_or_else(|| t!(unnamed))
}

/// The line below the name.
pub fn subtitle(section: &AppearanceSection) -> String {
    if section.kind == SectionKind::Shared && !is_base(section) {
        return t!("arknights.sharedSubtitle");
    }
    first_filled([&section.name_en]).unwrap_or_else(|| match section.kind {
        _ if is_base(section) => "Default".into(),
        SectionKind::Custom => t!("mods.sections.custom"),
        _ if section.section_id.starts_with("custom:") => t!("mods.sections.custom"),
        _ => "Official Outfit".into(),
    })
}

/// Where an import on this page goes. On the original look its outfit is recognised by its name.
pub fn import_target_name(section: &AppearanceSection) -> String {
    if section.section_id == BASE_APPEARANCE_SECTION_ID {
        t!("mods.import.detectAppearanceFallback")
    } else {
        name(section)
    }
}

/// The outfit to open a page with: the one open last time, unless only others hold Mods. Once the
/// page is open keep the user's choice, which may be an empty outfit to import into.
pub fn first_open<'a>(mods: &[Mod], sections: &'a [AppearanceSection], last: &'a str) -> &'a str {
    let known = sections.is_empty() || sections.iter().any(|section| section.section_id == last);
    let wanted = if known { last } else { BASE_APPEARANCE_SECTION_ID };
    let holds_mods = |id: &str| mods.iter().any(|item| section_of(item, sections) == id);
    if mods.is_empty() || holds_mods(wanted) {
        return wanted;
    }
    sections.iter().map(|section| section.section_id.as_str()).find(|id| holds_mods(id)).unwrap_or(wanted)
}

/// Width over height of the frame around a picture, kept from getting too narrow or too wide.
pub fn preview_aspect(width: f32, height: f32) -> f32 {
    let ratio = width / height;
    if ratio.is_finite() && ratio > 0. { ratio.clamp(0.75, 1.85) } else { 4. / 3. }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::mod_list::tests::item;

    #[test]
    fn a_page_opens_on_an_outfit_that_holds_mods() {
        let section = |id: &str| AppearanceSection { section_id: id.into(), kind: SectionKind::Custom, ..Default::default() };
        let sections = [section("base"), section("skin:x"), section("custom:y")];
        let mut mods = [item("a", false)];
        mods[0].appearance_section_id = "custom:y".into();
        assert_eq!(first_open(&mods, &sections, "skin:x"), "custom:y");
        assert_eq!(first_open(&[], &sections, "skin:x"), "skin:x");
        assert_eq!(first_open(&[], &sections, "skin:gone"), "base");
        mods[0].appearance_section_id = "skin:gone".into();
        assert_eq!(first_open(&mods, &sections, "skin:x"), "base");
        assert_eq!((name(&sections[0]), subtitle(&sections[0])), (t!("mods.sections.originalCharacter"), "Default".into()));
        assert_eq!((preview_aspect(100., 0.), preview_aspect(100., 1.), preview_aspect(1., 1.)), (4. / 3., 1.85, 1.));
    }
}
