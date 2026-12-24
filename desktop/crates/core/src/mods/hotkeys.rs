//! The keys Mods bind in their scripts.

use std::collections::{HashMap, HashSet};

use crate::{
    overlay::hotkey_expression::{self, HotkeyPayload, HotkeyToken},
    prelude::*,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyAlternative {
    pub original: String,
    pub display_keys: Vec<String>,
    pub label: String,
    pub can_apply: bool,
    pub is_preferred: bool,
}

/// One `[Key...]` section, or several that bind the same keys.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hotkey {
    /// The section's name without `Key`.
    pub section: String,
    pub keys: Vec<String>,
    pub raw_keys: Vec<String>,
    pub description: String,
    /// Opens the Mod's own menu.
    pub is_menu: bool,
    /// The manager can press it.
    pub can_apply: bool,
    pub apply_payload: Option<HotkeyPayload>,
    pub alternatives: Vec<HotkeyAlternative>,
    /// How many sections bind these keys.
    pub duplicate_count: usize,
    pub sections: Vec<String>,
    pub descriptions: Vec<String>,
}

/// The keys of the scripts in one folder of a Mod.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HotkeyGroup {
    pub name: String,
    pub relative_path: String,
    pub hotkeys: Vec<Hotkey>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotkeysChanged {
    pub game_id: String,
    /// `None` for all of the game.
    pub character_name: Option<String>,
    pub mod_name: Option<String>,
}

/// Keys were read again; pages showing them take the new ones.
pub static HOTKEYS_CHANGED: Topic<HotkeysChanged> = Topic::new();

pub fn invalidate_hotkeys_for_game(game_id: &str) {
    HOTKEYS_CHANGED.emit(HotkeysChanged { game_id: game_id.to_owned(), character_name: None, mod_name: None });
}

pub fn notify_hotkeys_changed(game_id: &str, character_name: &str, mod_name: &str) {
    HOTKEYS_CHANGED.emit(HotkeysChanged {
        game_id: game_id.to_owned(),
        character_name: Some(character_name.to_owned()),
        mod_name: Some(mod_name.to_owned()),
    });
}

/// Two expressions with the same key bind the same keys, whatever order or names they use.
fn expression_key(expression: &str) -> String {
    fn tokens(tokens: &[HotkeyToken]) -> String {
        let mut names: Vec<_> = tokens.iter().map(|token| format!("{:?}:{}", token.device, token.code)).collect();
        names.sort();
        names.join(",")
    }
    let parsed = hotkey_expression::parse(expression);
    let mut unsupported: Vec<_> = parsed.unsupported_tokens.iter().map(|token| token.to_uppercase()).collect();
    unsupported.sort();
    format!("{};{};{}", tokens(&parsed.pressed), tokens(&parsed.released), unsupported.join(","))
}

/// A `[Key...]` section while it is read.
struct Section<'a> {
    name: &'a str,
    description: &'a str,
    expressions: Vec<&'a str>,
}

impl Section<'_> {
    fn finish(self) -> Option<Hotkey> {
        let mut seen = HashSet::new();
        let expressions: Vec<_> =
            self.expressions.into_iter().filter(|expression| seen.insert(expression_key(expression))).collect();
        if expressions.is_empty() {
            return None;
        }
        let parsed: Vec<_> = expressions.iter().map(|expression| hotkey_expression::parse(expression)).collect();
        let preferred = hotkey_expression::preferred(&parsed);
        let description = if self.description.is_empty() { self.name } else { self.description };
        let is_menu = description.eq_ignore_ascii_case("menu");
        Some(Hotkey {
            section: self.name.to_owned(),
            keys: preferred.map(|item| item.display_keys.clone()).unwrap_or_default(),
            raw_keys: expressions.iter().map(|expression| (*expression).to_owned()).collect(),
            description: if is_menu { t!("backend.mods.hotkeys.menu") } else { description.to_owned() },
            is_menu,
            can_apply: preferred.is_some_and(|item| item.can_auto_apply),
            apply_payload: preferred.map(|item| item.payload()),
            alternatives: parsed
                .iter()
                .map(|item| HotkeyAlternative {
                    original: item.original.clone(),
                    display_keys: if item.display_keys.is_empty() {
                        vec![item.original.clone()]
                    } else {
                        item.display_keys.clone()
                    },
                    label: item.display_label.clone(),
                    can_apply: item.can_auto_apply,
                    is_preferred: preferred.is_some_and(|preferred| std::ptr::eq(preferred, item)),
                })
                .collect(),
            ..Default::default()
        })
    }
}

/// The variable a line assigns: `$name =`. Names with a namespace are not one word and do not count.
fn assigned_variable(line: &str) -> Option<&str> {
    line.match_indices('$').find_map(|(at, _)| {
        let rest = &line[at + 1..];
        let end = rest.find(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_').unwrap_or(rest.len());
        (end > 0 && rest[end..].trim_start().starts_with('=')).then(|| &rest[..end])
    })
}

/// The `[Key...]` sections of a script.
pub fn parse_hotkeys(script: &str) -> Vec<Hotkey> {
    let mut hotkeys = Vec::new();
    let mut current: Option<Section> = None;
    for line in script.lines().map(str::trim) {
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(header) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            hotkeys.extend(current.take().and_then(Section::finish));
            if header.get(..3).is_some_and(|start| start.eq_ignore_ascii_case("key")) {
                let name = &header[3..];
                let description = name.strip_prefix('_').unwrap_or(name);
                current = Some(Section { name, description, expressions: Vec::new() });
            }
            continue;
        }
        let Some(section) = &mut current else { continue };
        if let Some((field, value)) = line.split_once('=')
            && field.trim_end().eq_ignore_ascii_case("key")
            && !value.trim().is_empty()
        {
            section.expressions.push(value.trim());
        }
        // The variable a key changes says more than the section's name.
        if let Some(name) = assigned_variable(line)
            && !["active", "active0", "active1", "pressed", "hold"].iter().any(|other| name.eq_ignore_ascii_case(other))
        {
            section.description = name;
        }
    }
    hotkeys.extend(current.and_then(Section::finish));
    hotkeys
}

/// Merges sections that bind the same keys, whatever order or names they write them in.
pub fn dedupe_hotkeys(hotkeys: Vec<Hotkey>) -> Vec<Hotkey> {
    let mut merged: Vec<Hotkey> = Vec::new();
    let mut places: HashMap<Vec<String>, usize> = HashMap::new();
    for mut hotkey in hotkeys {
        let mut keys: Vec<_> = hotkey.raw_keys.iter().map(|expression| expression_key(expression)).collect();
        keys.sort();
        keys.dedup();
        if keys.is_empty() {
            merged.push(hotkey);
            continue;
        }
        let Some(first) = places.get(&keys).map(|place| &mut merged[*place]) else {
            places.insert(keys, merged.len());
            hotkey.duplicate_count = 1;
            hotkey.sections = Some(hotkey.section.clone()).filter(|text| !text.is_empty()).into_iter().collect();
            hotkey.descriptions = Some(hotkey.description.clone()).filter(|text| !text.is_empty()).into_iter().collect();
            merged.push(hotkey);
            continue;
        };
        first.duplicate_count += 1;
        for (list, text) in [(&mut first.sections, &hotkey.section), (&mut first.descriptions, &hotkey.description)] {
            if !text.is_empty() && !list.contains(text) {
                list.push(text.clone());
            }
        }
        if hotkey.is_menu && !first.is_menu {
            *first = Hotkey {
                duplicate_count: first.duplicate_count,
                sections: std::mem::take(&mut first.sections),
                descriptions: std::mem::take(&mut first.descriptions),
                ..hotkey
            };
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_is_described_by_the_variable_it_changes() {
        let script = "[KeySwap]\r\nkey = no_modifiers VK_F6\r\nkey = NO_MODIFIERS f6\nkey = ctrl [\n; key = F7\n$active = 1\n$hair = 0,1\n\
                      [TextureOverride]\nkey = F1\n[Key_Coat]\nkey = F8\ntype = cycle\n[KeyMenu]\nkey = XB_A\n[KeyEmpty]\ntype = cycle";
        let hotkeys = parse_hotkeys(script);
        let summary: Vec<_> = hotkeys.iter().map(|key| (key.section.as_str(), key.description.as_str(), key.raw_keys.len())).collect();
        let menu = t!("backend.mods.hotkeys.menu");
        assert_eq!(summary, [("Swap", "hair", 2), ("_Coat", "Coat", 1), ("Menu", menu.as_str(), 1)]);
        assert!(hotkeys[0].can_apply && !hotkeys[2].can_apply && hotkeys[2].is_menu);
        assert_eq!(hotkeys[0].alternatives.iter().filter(|item| item.is_preferred).count(), 1);
    }

    #[test]
    fn sections_with_the_same_keys_are_one_and_the_menu_names_it() {
        let script = "[KeyA]\nkey = ctrl alt F6\n$hair = 1\n[KeyB]\nkey = VK_MENU VK_CONTROL VK_F6\n$coat = 1\n[KeyMenu]\nkey = alt ctrl f6\n[KeyC]\nkey = F6";
        let hotkeys = dedupe_hotkeys(parse_hotkeys(script));
        assert_eq!(hotkeys.len(), 2);
        assert_eq!((hotkeys[0].duplicate_count, hotkeys[0].section.as_str(), hotkeys[0].is_menu), (3, "Menu", true));
        assert_eq!(hotkeys[0].sections, ["A", "B", "Menu"]);
        assert_eq!(hotkeys[1].section, "C");
    }
}
