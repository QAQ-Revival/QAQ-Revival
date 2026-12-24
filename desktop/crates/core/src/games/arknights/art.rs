//! Names and order of the game's pictures, `shared/arknights-art.mjs`.

use std::{cmp::Ordering, collections::HashMap, sync::LazyLock};

use regex::Regex;

use crate::support::collate;

macro_rules! pattern {
    ($name:ident, $text:literal) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).expect("a valid pattern"));
    };
}

pattern!(MASK, r"(?:\[alph[ae]\]|_alpha)$");
pattern!(BINDING, r"__binding_[0-9a-f]{12}$");

/// The Unity name of a texture. A preview item may use that name, a converted file name or a
/// binding target.
pub fn texture_name(value: &str) -> String {
    let lower = value.to_lowercase().replace('\\', "/");
    let name = lower.rsplit('/').next().unwrap_or_default();
    let name = name.rsplit("__texture_").next().unwrap_or_default();
    let name = name.strip_suffix(".png").unwrap_or(name);
    BINDING.replace(name, "").into_owned()
}

/// A texture's name without the mark of its mask.
pub fn without_mask(name: &str) -> &str {
    MASK.find(name).map_or(name, |mark| &name[..mark.start()])
}

/// What a story picture is called: the game's files only number them, sometimes with a word for
/// what is on them. Folder names use the Chinese kinds whatever the language shown.
pub fn picture_title(name: &str) -> String {
    picture_title_in(name, "背景", "标题图")
}

/// [`picture_title`] with the kinds in the language shown.
pub fn picture_title_in(name: &str, background: &str, episode: &str) -> String {
    pattern!(NUMBERED, r"^(?:pic_rogue_\d+_|\d+_(?:i|mini)|(?:avg_)?(?:ac)?\d+_)(\d+)(?:_(\d+))?(?:_([a-z]))?$");
    pattern!(EPISODE, r"^(?:avg_)?ep_?(\d+)(.*)$");
    pattern!(BACKGROUND, r"^(?:\d+_g|bg_(?:\d+_g)?)(\d+)(?:_(.+))?$");
    pattern!(NAMED_BACKGROUND, r"^bg_(.+)$");
    pattern!(PICTURE, r"^(?:avg_)?(?:pic_rogue_\d+_|\d+_(?:i|mini)?|ac\d+_)(\d+)(.*)$");
    pattern!(NAMED, r"^(?:avg_|cg_|\d+_|ac\d+_|pic_rogue_\d+_)+(.+)$");
    let join = |parts: &[&str]| parts.iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(" · ");
    let rest = |value: Option<regex::Match<'_>>| {
        value.map_or("", |value| value.as_str()).trim_start_matches('_').replace('_', " ")
    };
    if let Some(found) = NUMBERED.captures(name) {
        let parts: Vec<_> = (1..4).filter_map(|at| found.get(at)).map(|part| part.as_str()).collect();
        return format!("CG {}", join(&parts));
    }
    if let Some(found) = EPISODE.captures(name) {
        return join(&[&format!("{episode} {}", &found[1]), &rest(found.get(2))]);
    }
    if let Some(found) = BACKGROUND.captures(name) {
        return join(&[&format!("{background} {}", &found[1]), &rest(found.get(2))]);
    }
    if let Some(found) = NAMED_BACKGROUND.captures(name) {
        return join(&[background, &rest(found.get(1))]);
    }
    if let Some(found) = PICTURE.captures(name) {
        return join(&[&format!("CG {}", &found[1]), &rest(found.get(2))]);
    }
    if let Some(found) = NAMED.captures(name) {
        return join(&["CG", &rest(found.get(1))]);
    }
    name.to_owned()
}

/// The stories an album's picture appears in. A mask appears where its picture does.
pub fn image_stories<'a>(images: &'a HashMap<String, Vec<String>>, value: &str) -> &'a [String] {
    let key = texture_name(value);
    images.get(&key).or_else(|| images.get(without_mask(&key))).map(Vec::as_slice).unwrap_or_default()
}

pub fn is_name_card(key: &str) -> bool {
    let key = key.to_lowercase();
    key.starts_with("arts/ui/namecardskin/") || key.contains("/arts/ui/namecardskin/")
}

/// The id of a home theme's bundle, `tm_…`.
pub fn home_theme_id(key: &str) -> Option<String> {
    pattern!(THEME, r"^(?i-u:arts/ui/hometheme/(?:\[uc\])?(tm_\w+)\.ab)$");
    THEME.captures(key).map(|found| found[1].to_lowercase())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CardPart {
    Background,
    Long,
    Short,
    Vertical,
    Extras,
}

/// What the order of pictures looks at. `bundle` is the bundle or, without one, the source.
#[derive(Clone, Copy, Debug, Default)]
pub struct Art<'a> {
    pub name: &'a str,
    pub bundle: &'a str,
    pub image: bool,
    pub category: &'a str,
}

pub fn card_part(item: Art<'_>) -> Option<CardPart> {
    let numbered = |name: &str, prefix: &str| {
        name.strip_prefix(prefix).is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()))
    };
    if !item.image || !is_name_card(item.bundle) {
        return None;
    }
    let name = texture_name(item.name);
    Some(match name.as_str() {
        "bg" => CardPart::Background,
        name if numbered(name, "name_card_long_") => CardPart::Long,
        name if numbered(name, "name_card_short_") => CardPart::Short,
        name if numbered(name, "sdk_") => CardPart::Vertical,
        _ => CardPart::Extras,
    })
}

/// Picks the same first picture for a thumbnail and for the player. A mask is never a
/// substitute for a missing illustration.
pub fn compare_art(left: Art<'_>, right: Art<'_>) -> Ordering {
    pattern!(EPISODE, r"^avg_ep\d");
    let rank = |item: Art<'_>| {
        if let Some(part) = card_part(item) {
            return part as usize;
        }
        let name = texture_name(item.name);
        if MASK.is_match(&name) {
            3
        } else if EPISODE.is_match(&name) {
            2
        } else {
            usize::from(name.starts_with("bg_"))
        }
    };
    rank(left)
        .cmp(&rank(right))
        .then_with(|| collate::compare_numeric(&texture_name(left.name), &texture_name(right.name)))
}

/// A theme's common gallery has a wide preview and a square emblem. Loose replacements only
/// contain the individual parts of the interface.
pub fn compare_theme_art(left: Art<'_>, right: Art<'_>) -> Ordering {
    pattern!(MAIN, r"^btn_(battle|building|squad|char_repo)$");
    pattern!(PIECE, r"^\d+$|mask|shadow|outline|^line_|^empty$");
    pattern!(BUTTON, r"^btn_|logo");
    let rank = |item: Art<'_>| {
        let name = texture_name(item.name);
        match item.category {
            "themePreview" => 0,
            "themeIcon" => 1,
            _ if MAIN.is_match(&name) => 2,
            _ if PIECE.is_match(&name) => 5,
            _ if BUTTON.is_match(&name) => 3,
            _ => 4,
        }
    };
    rank(left).cmp(&rank(right)).then_with(|| compare_art(left, right))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_named_by_kind_and_number() {
        for (name, title) in [
            ("40_i02", "CG 02"),
            ("avg_ep_3_night", "标题图 3 · night"),
            ("21_g3_dark_hall", "背景 3 · dark hall"),
            ("bg_corridor", "背景 · corridor"),
            ("pic_rogue_2_14", "CG 14"),
            ("ac12_7_b", "CG 7 · b"),
            ("cg_blackday", "CG · blackday"),
            ("something", "something"),
        ] {
            assert_eq!(picture_title(name), title, "{name}");
        }
        assert_eq!(texture_name("avg_img_40_0__texture_40_I01[alpha].png"), "40_i01[alpha]");
        let images = HashMap::from([("40_i01".to_owned(), vec!["act1".to_owned()])]);
        assert_eq!(image_stories(&images, "avg_img_40_0__texture_40_i01[alpha].png"), ["act1"]);
        assert_eq!(home_theme_id("arts/ui/hometheme/[uc]tm_Rhodes.ab").as_deref(), Some("tm_rhodes"));
    }
}
