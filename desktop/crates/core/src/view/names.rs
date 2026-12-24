//! What a Mod's name says: `Character-Title V1.2-Variant`.
//!
//! Collections are remembered under keys made here, so a key must stay the same for a name.

use std::{cmp::Ordering, sync::LazyLock};

use regex::Regex;

use crate::support::collate;

const DASHES: [char; 4] = ['-', '－', '–', '—'];

static PURE_VERSION: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)^v?\s*([0-9]+(?:\.[0-9]+){0,3}[a-z]?)$"));

fn pattern(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

/// Trims the text and joins its words with single spaces.
pub fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A name without case, brackets, spaces and separators, to compare names people typed.
pub fn key(name: &str) -> String {
    const IGNORED: &str = "【】[]（）(){}<>《》\"'`_-－–—.:：/\\";
    let name = name.to_lowercase();
    name.chars().filter(|letter| !letter.is_whitespace() && !IGNORED.contains(*letter)).collect()
}

/// The keys under which a Mod's name may begin with its character.
pub fn character_keys<'a>(name: &'a str, aliases: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut keys = Vec::new();
    for key in std::iter::once(name).chain(aliases).map(key) {
        if !key.is_empty() && !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

pub fn without_disabled_prefix(name: &str) -> &str {
    match name.get(..9) {
        Some(prefix) if prefix.eq_ignore_ascii_case("DISABLED_") => &name[9..],
        _ => name,
    }
}

/// The parts of a name between its dashes.
fn parts(name: &str) -> Vec<String> {
    let name = clean(name);
    let parts = without_disabled_prefix(&name).split(DASHES).map(str::trim);
    parts.filter(|part| !part.is_empty()).map(str::to_owned).collect()
}

/// Splits a version off the end: `Dress v1.2` and `Dress 1.2`, but not `Dress 12`.
fn split_version(text: &str) -> (String, String) {
    static COMPACT: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)^(.*?)(v\s*[0-9]+(?:\.[0-9]+){0,3}[a-z]?)$"));
    static SEPARATED: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"(?i)^(.*?)[\s_\-－–—]+([0-9]+(?:\.[0-9]+){1,3}[a-z]?)$"));
    let text = clean(text);
    for pattern in [&*COMPACT, &*SEPARATED] {
        if let Some(found) = pattern.captures(&text)
            && !found[1].trim().is_empty()
        {
            let title = found[1].trim().trim_end_matches(|letter: char| {
                letter == '_' || letter.is_whitespace() || DASHES.contains(&letter)
            });
            return (title.to_owned(), found[2].to_owned());
        }
    }
    (text, String::new())
}

/// `v1.2` and `1.2` become `V1.2`. Other text stays, with a capital V.
pub fn version_label(version: &str) -> String {
    let text = clean(version);
    let trimmed = text.trim_start_matches(['v', 'V']);
    let single = if trimmed.len() < text.len() { format!("v{trimmed}") } else { text.clone() };
    if let Some(found) = PURE_VERSION.captures(&single) {
        return format!("V{}", &found[1]);
    }
    match text.strip_prefix('v') {
        Some(rest) => format!("V{rest}"),
        None => text,
    }
}

/// The numbers and the letter of a version, nothing for a text that is none.
fn version_weight(label: &str) -> Option<(Vec<u64>, String)> {
    let label = version_label(label);
    let version = PURE_VERSION.captures(&label)?[1].to_owned();
    let digits = version.trim_end_matches(|letter: char| letter.is_ascii_alphabetic());
    let suffix = version[digits.len()..].to_owned();
    let numbers: Vec<_> = digits.split('.').collect();
    // `1.12` is written by people who mean `1.1.2`.
    let numbers = match numbers[..] {
        [major, minor] if minor.len() == 2 => vec![major, &minor[..1], &minor[1..]],
        _ => numbers,
    };
    Some((numbers.into_iter().map(|number| number.parse().unwrap_or(0)).collect(), suffix))
}

/// The newest version first, texts without a version last.
pub fn compare_versions(left: &str, right: &str) -> Ordering {
    match (version_weight(left), version_weight(right)) {
        (Some((left, left_suffix)), Some((right, right_suffix))) => {
            let length = left.len().max(right.len());
            let number = |numbers: &[u64], index: usize| numbers.get(index).copied().unwrap_or(0);
            (0..length)
                .map(|index| number(&right, index).cmp(&number(&left, index)))
                .find(|order| order.is_ne())
                .unwrap_or_else(|| collate::compare(&left_suffix, &right_suffix))
        }
        (left, right) => right.is_some().cmp(&left.is_some()),
    }
}

/// A Mod's name taken apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CollectionName {
    /// The title that Mods of one collection share.
    pub name: String,
    pub key: String,
    pub variant: String,
    /// Empty when the name has none.
    pub version: String,
}

/// Takes the name of a Mod apart. `characters` are the [`character_keys`] of its character.
pub fn parse(mod_name: &str, characters: &[String]) -> Option<CollectionName> {
    let mut parts = parts(mod_name);
    if characters.contains(&key(parts.first()?)) {
        parts.remove(0);
    }
    let first = parts.first()?;
    let (title, version) = split_version(first);
    let name = if title.is_empty() { first.clone() } else { title };
    let mut version = version_label(&version);
    let mut variants = Vec::new();
    for part in &parts[1..] {
        let is_version = PURE_VERSION.is_match(part);
        let (text, own_version) = split_version(part);
        if version.is_empty() && (is_version || !own_version.is_empty()) {
            version = version_label(if own_version.is_empty() { part } else { &own_version });
        }
        if !is_version && !text.is_empty() {
            variants.push(text);
        }
    }
    Some(CollectionName { key: key(&name), name, variant: variants.join("-"), version })
}

/// Takes the name of an Arknights Mod apart, which must have exactly one version.
///
/// Converted bundles carry a content fingerprint, which says nothing about which Mod it is. The
/// whole title counts, with its hyphens: a common beginning is no evidence of a release. `scope`
/// is part of the key, see [`super::collections`].
pub fn parse_arknights(mod_name: &str, characters: &[String]) -> Option<CollectionName> {
    static FINGERPRINT: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\s*\[[a-f0-9]{8}\]$"));
    static SUFFIX: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\s*\((?:PC|Repaired)(?: [0-9]+)?\)$"));
    let name = clean(mod_name);
    let name = FINGERPRINT.replace(&name, "");
    let suffix = SUFFIX.find(&name).map_or("", |found| found.as_str());
    let mut parts = parts(&name[..name.len() - suffix.len()]);
    if parts.first().is_some_and(|part| characters.contains(&key(part))) {
        parts.remove(0);
    }
    let mut version = String::new();
    let mut titles = Vec::new();
    for part in parts {
        let (title, own_version) =
            if PURE_VERSION.is_match(&part) { (String::new(), part) } else { split_version(&part) };
        if !own_version.is_empty() {
            if !version.is_empty() {
                return None;
            }
            version = version_label(&own_version);
        }
        if !title.is_empty() {
            titles.push(title);
        }
    }
    if version.is_empty() || titles.is_empty() {
        return None;
    }
    let name = clean(&format!("{}{suffix}", titles.join("-")));
    Some(CollectionName { key: key(&name), name, variant: String::new(), version })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(name: &str) -> [String; 3] {
        let characters = character_keys("安可", ["Encore", "En core", ""]);
        assert_eq!(characters, ["安可", "encore"]);
        let CollectionName { name, variant, version, .. } = parse(name, &characters).unwrap();
        [name, variant, version]
    }

    #[test]
    fn names_split_into_title_variant_and_version() {
        assert_eq!(parsed("DISABLED_Encore-夏日 v1.0"), ["夏日", "", "V1.0"]);
        assert_eq!(parsed("安可－夏日 2.0b — 黑色"), ["夏日", "黑色", "V2.0b"]);
        assert_eq!(parsed("夏日-V3-清凉 v4"), ["夏日", "清凉", "V3"]);
        assert_eq!(parsed("Set 12"), ["Set 12", "", ""]);
        assert_eq!(parsed("v2"), ["v2", "", ""]);
        assert_eq!(parse("Encore", &character_keys("安可", ["Encore"])), None);
        assert_eq!(key(" 【黑色】 Dress_V1.0 "), "黑色dressv10");
    }

    #[test]
    fn versions_sort_newest_first() {
        let mut versions = ["V1.0", "none", "1.2", "V1.12", "v2", "V1.2b", "V1.1.1"];
        versions.sort_by(|left, right| compare_versions(left, right));
        // `1.12` counts as 1.1.2.
        assert_eq!(versions, ["v2", "1.2", "V1.2b", "V1.12", "V1.1.1", "V1.0", "none"]);
        assert_eq!(["vV1.0", "v 3", "Beta", "vNext", ""].map(version_label), ["V1.0", "V3", "Beta", "VNext", ""]);
    }

    #[test]
    fn arknights_titles_need_one_version_and_keep_their_hyphens() {
        let characters = character_keys("黍", []);
        let parse = |name| parse_arknights(name, &characters).map(|parsed| (parsed.name, parsed.version));
        assert_eq!(parse("黍-夏日-连衣裙 V1.0 (PC) [1234abcd]"), Some(("夏日-连衣裙 (PC)".into(), "V1.0".into())));
        assert_eq!(parse("黍皮肤 - 另一套 (PC) [aabbccdd]"), None);
        assert_eq!(parse("黍-夏日 V1.0-V2.0"), None);
        assert_eq!(parse("黍-V1.0"), None);
    }
}
