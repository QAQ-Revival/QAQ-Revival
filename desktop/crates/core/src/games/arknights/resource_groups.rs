//! Parts: which resources of a game bundle belong together and are switched together.
//!
//! A part is known by its key. A whole bundle is its logical path, `avg/characters/x.ab`. Inside
//! the bundles that hold several, the key goes on with a role and an outfit,
//! `chararts/char_377_gdglow.ab::illustration::char_377_gdglow_2`, or in an album of story
//! pictures with a texture's name, `avg/imgs/avg_img_40_0.ab::picture::40_i01`.

use std::{hash::Hash, sync::LazyLock};

use indexmap::IndexMap;
use regex::Regex;

use super::art;
use crate::prelude::*;

macro_rules! pattern {
    ($name:ident, $text:literal) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).expect("a valid pattern"));
    };
}

pattern!(OUTFIT, r"^char_[0-9]+_[a-z0-9]+(?:_[a-z0-9]+#[0-9]+)?$");
// The default look has one picture per elite stage. Each is a choice of its own; a key without a
// stage is the older spelling for all of them.
pattern!(STAGED, r"^(char_[0-9]+_[a-z0-9]+)_(1\+?|2)$");
// An album is one bundle with many story pictures. A picture that has a bundle to itself is
// that bundle.
pattern!(ALBUM, r"^avg/(?:imgs|bg)/[^/]+\.ab$");
pattern!(CONTENT_MARK, r"\.[0-9a-f]{6}\.ab$");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PartKind {
    Illustration,
    /// The front and the back of the battle model.
    Battle,
    /// The model in the base.
    Base,
    Dynamic,
    /// A picture of an album.
    Picture,
    /// A whole bundle.
    #[default]
    Bundle,
}

impl PartKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Illustration => "illustration",
            Self::Battle => "battle",
            Self::Base => "base",
            Self::Dynamic => "dynamic",
            Self::Picture => "picture",
            Self::Bundle => "bundle",
        }
    }

    /// The kinds an outfit is made of.
    fn of_outfit(role: &str) -> Option<Self> {
        [Self::Illustration, Self::Battle, Self::Base, Self::Dynamic].into_iter().find(|kind| kind.as_str() == role)
    }
}

/// The elite stage a picture of the default look belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Stage {
    #[serde(rename = "1")]
    Default,
    #[serde(rename = "1+")]
    Elite1,
    #[serde(rename = "2")]
    Elite2,
}

impl Stage {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "1",
            Self::Elite1 => "1+",
            Self::Elite2 => "2",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Default, Self::Elite1, Self::Elite2].into_iter().find(|stage| stage.as_str() == text)
    }
}

/// A resource as grouping looks at it. `target` is the name the loader gives it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Resource<'a> {
    pub bundle: &'a str,
    pub target: &'a str,
    /// The outfits whose prefabs use the resource, empty when that is not known.
    pub aliases: &'a [String],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceGroup {
    pub key: String,
    pub bundle: String,
    pub kind: PartKind,
    pub skin: String,
    pub stage: Option<Stage>,
    pub picture: Option<String>,
    /// Indexes of the resources that were given.
    pub resources: Vec<usize>,
}

/// What a version holds of one part.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BundlePart {
    pub key: String,
    pub bundle: String,
    pub kind: PartKind,
    pub skin: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<Stage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    pub enabled: bool,
    pub targets: Vec<String>,
    /// The game's own name of the bundle, once names are known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource_name: Option<String>,
}

/// A bundle and the name a loose file has in it, inferred from the file's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LooseBinding {
    pub bundle: String,
    pub target: String,
}

/// A bundle's path in the one spelling it is compared in, without the content mark of its file
/// name. Nothing for text that is no path of a bundle.
pub fn logical_key(bundle: &str) -> Option<String> {
    if bundle.chars().any(|letter| letter == ':' || letter < ' ') {
        return None;
    }
    let mut key = bundle.replace('\\', "/").to_lowercase();
    if !key.ends_with(".ab") || key.split('/').any(|part| part.is_empty() || part.ends_with(['.', ' '])) {
        return None;
    }
    if let Some(mark) = CONTENT_MARK.find(&key) {
        let start = mark.start();
        key.truncate(start);
        key.push_str(".ab");
    }
    Some(key)
}

/// A part's key in its one spelling, nothing when it is not valid.
pub fn selection_key(value: &str) -> Option<String> {
    let value = value.to_lowercase();
    let mut parts = value.split("::");
    let bundle = logical_key(parts.next()?)?;
    let Some(role) = parts.next() else { return Some(bundle) };
    let (Some(name), None) = (parts.next(), parts.next()) else { return None };
    let valid = if role == "picture" {
        ALBUM.is_match(&bundle) && is_picture(name)
    } else {
        PartKind::of_outfit(role)
            .is_some_and(|kind| OUTFIT.is_match(name) || (kind == PartKind::Illustration && STAGED.is_match(name)))
    };
    valid.then(|| format!("{bundle}::{role}::{name}"))
}

/// The bundle of a part's key.
pub fn bundle_of(key: &str) -> Option<String> {
    let mut key = selection_key(key)?;
    key.truncate(key.find("::").unwrap_or(key.len()));
    Some(key)
}

/// The key that stood for every stage of the default look's artwork before the stages had keys
/// of their own. Nothing for any other key.
pub fn merged_key(key: &str) -> Option<String> {
    let key = selection_key(key)?;
    let (rest, name) = key.rsplit_once("::")?;
    let staged = STAGED.captures(name).filter(|_| rest.ends_with("::illustration"))?;
    Some(format!("{rest}::{}", &staged[1]))
}

/// The picture of an album a texture belongs to. Its mask is part of the same picture.
pub fn picture_name(target: &str) -> String {
    art::without_mask(&art::texture_name(target)).to_owned()
}

/// The route of a loose file by its name, for older folders without a manifest. Only for
/// recognizable resources.
pub fn loose_binding(target: &str) -> Option<LooseBinding> {
    pattern!(KNOWN, r"(?i-u)\.(?:png|skel|atlas|json)$");
    pattern!(
        DYNAMIC,
        r"^(?:sp_|entry_)?dyn_(?:illust|portrait|entrance)_(char_[0-9]+_[a-z0-9]+_(?:[12]|[a-z0-9]+#[0-9]+))(?:_start)?(?:__(?:page|atlas)[0-9]+)?(?:\[alph[ae]\]|_alpha)?\."
    );
    pattern!(CHARACTER, r"^(?:(?:sp_)?illust_|front_|back_|build_)?(char_[0-9]+_[a-z0-9]+)[_.\[]");
    pattern!(SKIN, r"_[a-z0-9]+#[0-9]+");
    if !KNOWN.is_match(target) {
        return None;
    }
    let name = outfit_name(target);
    let route = |bundle| Some(LooseBinding { bundle, target: target.to_owned() });
    if let Some(dynamic) = DYNAMIC.captures(&name) {
        return route(format!("arts/dynchars/{}.ab", &dynamic[1]));
    }
    let found = CHARACTER.captures(&name)?;
    let character = &found[1];
    let skin = SKIN.is_match(&name) && !name.starts_with(&format!("{character}__texture_atlas#"));
    identify(target, &[], character, skin)?;
    route(format!("{}/{character}.ab", if skin { "skinpack" } else { "chararts" }))
}

fn is_picture(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= 200 && !name.contains(|letter| matches!(letter, ':' | '/' | '\\') || letter < ' ')
}

/// The PC loader treats `#`, `@` and `_` as equivalent in the number of an outfit.
fn outfit_name(target: &str) -> String {
    pattern!(NUMBER, r"(char_[0-9]+_[a-z0-9]+_[a-z0-9]+)_([0-9]+b?(?:[._\[]|$))");
    let name = target.to_lowercase().replace('@', "#");
    NUMBER.replace(&name, "$1#$2").into_owned()
}

struct Unit {
    kind: PartKind,
    skin: String,
    stage: Option<Stage>,
}

/// The part of an outfit a resource is of. Front and back remain one battle model. A binding
/// always overrides the naming of loose files, also for models reserve operators share.
fn identify(target: &str, aliases: &[String], character: &str, is_skin: bool) -> Option<Unit> {
    pattern!(MASK, r"(?:\[alphe\]|_alpha)\.png$");
    pattern!(EXTENSION, r"\.(?:png|skel|atlas|json)$");
    pattern!(BINDING, r"__binding_[a-f0-9]{12}$");
    pattern!(PAGE, r"(?:__atlas[0-9]+)?__page[0-9]+$|__atlas[0-9]+$");
    pattern!(ART, r"^char_[0-9]+_[a-z0-9]+_(?:[12]\+?|[a-z0-9]+#[0-9]+)b?$");
    pattern!(CROPPED_MASK, r"_spb?$");
    pattern!(CROPPED, r"([0-9]\+?)b$");
    pattern!(PLAIN_SHEET, r"^char_1028_texas2__texture_atlas#0a?$");
    pattern!(STAGE, r"^(.+)_(1\+?|2)$");
    pattern!(OPERATOR, r"^char_[0-9]+_[a-z0-9]+$");

    let target = outfit_name(target);
    let target = MASK.replace(&target, "[alpha].png");
    let picture = target.ends_with(".png");
    let known_file = EXTENSION.is_match(&target);
    let stem = EXTENSION.replace(&target, "");
    let stem = BINDING.replace(&stem, "");
    let stem = stem.strip_suffix("[alpha]").unwrap_or(&stem);
    let stem = PAGE.replace(stem, "");
    let sheet = stem.strip_prefix(character).and_then(|rest| rest.strip_prefix("__texture_")).filter(|_| picture);
    let owner = match aliases {
        [alias] => Some(alias.to_lowercase().replace('@', "#")),
        _ => None,
    };
    let owner = owner.filter(|owner| {
        if is_skin {
            owner.strip_prefix(character).is_some_and(|rest| rest.starts_with('_')) && OUTFIT.is_match(owner)
        } else {
            STAGED.captures(owner).is_some_and(|staged| &staged[1] == character)
        }
    });
    let model = [("front_", PartKind::Battle), ("back_", PartKind::Battle), ("build_", PartKind::Base)]
        .into_iter()
        .find_map(|(side, kind)| Some((kind, stem.strip_prefix(side).filter(|rest| !rest.is_empty())?)));
    let art = stem.strip_prefix("sp_").and_then(|rest| rest.strip_prefix("illust_")).or_else(|| stem.strip_prefix("illust_"));
    let (kind, mut name) = if let (Some(owner), Some(_)) = (owner, sheet) {
        // The original prefab owns this sheet, even if the file's name only says the material.
        (PartKind::Illustration, owner)
    } else if let Some((kind, name)) = model {
        (kind, name.to_owned())
    } else if art.is_some() || ART.is_match(&stem) {
        (PartKind::Illustration, art.unwrap_or(&stem).to_owned())
    } else if let Some(sheet) = sheet.filter(|_| target.contains("[alpha]") || CROPPED_MASK.is_match(&stem)) {
        // Separate masks of artwork, also of its cropped copy, were exported as textures of a
        // material. A shared atlas cannot be split by name.
        (PartKind::Illustration, sheet.to_owned())
    } else if !is_skin && stem == character && known_file {
        // Operators that face one way can use the bare name for their skeleton.
        (PartKind::Battle, character.to_owned())
    } else if !is_skin && character == "char_1028_texas2" && PLAIN_SHEET.is_match(&stem) {
        // Conversions of these two elite 2 pages made before owners were recorded.
        (PartKind::Illustration, format!("{character}_2"))
    } else {
        return None;
    };
    // The cropped copy of a picture (`…_2b`, `…#8b`) is that picture again.
    if kind == PartKind::Illustration {
        name = CROPPED.replace(&CROPPED_MASK.replace(&name, ""), "$1").into_owned();
    }
    let mut stage = None;
    if !is_skin && let Some(staged) = STAGE.captures(&name) {
        if kind == PartKind::Illustration {
            stage = Stage::parse(&staged[2]);
        }
        name = staged[1].to_owned();
    }
    if model.is_some() && !is_skin && OPERATOR.is_match(&name) {
        name = character.to_owned();
    }
    let own = if is_skin { name.strip_prefix(character).is_some_and(|rest| rest.starts_with('_')) } else { name == character };
    if !own || !OUTFIT.is_match(&name) {
        return None;
    }
    // Resources several outfits use belong to none of them alone.
    let staged = stage.map(|stage| format!("{name}_{}", stage.as_str()));
    let mut spelled = aliases.iter().map(|alias| alias.to_lowercase().replace('@', "#"));
    if let Some(first) = spelled.next()
        && (spelled.any(|other| other != first) || !(first == name || Some(&first) == staged.as_ref()))
    {
        return None;
    }
    Some(Unit { kind, skin: name, stage })
}

/// Sorts resources into parts, in the order their bundles and parts first appear.
pub fn group_resources(resources: &[Resource<'_>]) -> Vec<ResourceGroup> {
    pattern!(DYNAMIC, r"^arts/dynchars/(char_[0-9]+_[a-z0-9]+(?:_[a-z0-9]+[#@][0-9]+)?)(?:_[12])?\.ab$");
    pattern!(PACK, r"^(skinpack|chararts)/(char_[0-9]+_[a-z0-9]+)\.ab$");
    let mut result = Vec::new();
    for (bundle, entries) in in_order(resources.iter().enumerate().map(|(at, item)| (logical_key(item.bundle).unwrap_or_default(), at))) {
        let whole = |entries| ResourceGroup {
            key: bundle.clone(),
            bundle: bundle.clone(),
            kind: PartKind::Bundle,
            skin: String::new(),
            stage: None,
            picture: None,
            resources: entries,
        };
        if let Some(found) = DYNAMIC.captures(&bundle) {
            // Names of materials and effects can refer to unrelated outfits. The prefab that owns
            // them moves with all its textures as one unit.
            let skin = found[1].replacen('@', "#", 1);
            let key = format!("{bundle}::dynamic::{skin}");
            result.push(ResourceGroup { key, kind: PartKind::Dynamic, skin, ..whole(entries) });
            continue;
        }
        if ALBUM.is_match(&bundle) {
            let names: Vec<_> = entries.iter().map(|at| (picture_name(resources[*at].target), *at)).collect();
            if names.iter().all(|(name, _)| is_picture(name)) {
                result.extend(in_order(names).into_iter().map(|(name, entries)| ResourceGroup {
                    key: format!("{bundle}::picture::{name}"),
                    kind: PartKind::Picture,
                    picture: Some(name),
                    ..whole(entries)
                }));
                continue;
            }
        }
        if let Some(pack) = PACK.captures(&bundle) {
            // A mask or a dependency nothing is known of must not be left behind: with one the
            // bundle keeps a single switch.
            let units: Option<Vec<_>> = entries
                .iter()
                .map(|at| {
                    let item = resources[*at];
                    let unit = identify(item.target, item.aliases, &pack[2], &pack[1] == "skinpack")?;
                    Some(((unit.kind, unit.skin, unit.stage), *at))
                })
                .collect();
            if let Some(units) = units {
                result.extend(in_order(units).into_iter().map(|((kind, skin, stage), entries)| {
                    let look = stage.map_or_else(|| skin.clone(), |stage| format!("{skin}_{}", stage.as_str()));
                    let key = format!("{bundle}::{}::{look}", kind.as_str());
                    ResourceGroup { key, kind, skin, stage, ..whole(entries) }
                }));
                continue;
            }
        }
        result.push(whole(entries));
    }
    result
}

/// Collects values by key, keys in the order they first appear.
fn in_order<K: Eq + Hash>(entries: impl IntoIterator<Item = (K, usize)>) -> IndexMap<K, Vec<usize>> {
    let mut groups = IndexMap::<K, Vec<usize>>::new();
    for (key, value) in entries {
        groups.entry(key).or_default().push(value);
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPERATOR: &str = "char_377_gdglow";
    const PACK: &str = "skinpack/char_377_gdglow.ab";

    fn group<'a>(bundle: &'a str, targets: &'a [String]) -> Vec<ResourceGroup> {
        let resources: Vec<_> = targets.iter().map(|target| Resource { bundle, target, aliases: &[] }).collect();
        group_resources(&resources)
    }

    fn outfit(variant: &str, masked: bool, art_masks: bool) -> Vec<String> {
        let skin = format!("{OPERATOR}_{variant}");
        let mut targets = vec![format!("illust_{skin}.png"), format!("illust_{skin}b.png")];
        if art_masks {
            targets.extend(["", "b"].map(|suffix| format!("{OPERATOR}__texture_{skin}{suffix}[alpha].png")));
        }
        for part in ["front", "back", "build"] {
            targets.extend([".skel", ".atlas", ".png"].map(|extension| format!("{part}_{skin}{extension}")));
            if part != "build" && masked {
                targets.push(format!("{part}_{skin}[alpha].png"));
            }
        }
        targets
    }

    #[test]
    fn a_loose_page_follows_its_outfit_and_a_shared_skeleton_its_owner() {
        let targets = [format!("front_{OPERATOR}_boc@4.png"), format!("back_{OPERATOR}_boc#4.skel"), format!("build_{OPERATOR}_boc#4.png")];
        let bound: Vec<_> = targets.iter().map(|target| loose_binding(target).unwrap()).collect();
        let resources: Vec<_> =
            bound.iter().map(|item| Resource { bundle: &item.bundle, target: &item.target, aliases: &[] }).collect();
        let groups = group_resources(&resources);
        let found: Vec<_> = groups.iter().map(|group| (group.key.as_str(), group.resources.len())).collect();
        assert_eq!(
            found,
            [
                ("skinpack/char_377_gdglow.ab::battle::char_377_gdglow_boc#4", 2),
                ("skinpack/char_377_gdglow.ab::base::char_377_gdglow_boc#4", 1)
            ]
        );
        assert_eq!(loose_binding("dyn_illust_char_377_gdglow_2.skel").unwrap().bundle, "arts/dynchars/char_377_gdglow_2.ab");
        assert_eq!(loose_binding("cover.png"), None);
        let reused = group("chararts/char_008_owl.ab", &["front_char_502_nblade.skel".into()]);
        assert_eq!(reused[0].key, "chararts/char_008_owl.ab::battle::char_008_owl");
    }

    #[test]
    fn an_unnamed_sheet_follows_the_one_prefab_that_uses_it() {
        let bundle = "chararts/char_377_gdglow.ab";
        let one = [format!("{OPERATOR}_1+")];
        let two = [format!("{OPERATOR}_1"), format!("{OPERATOR}_2")];
        let sheet = |aliases| group_resources(&[Resource { bundle, target: "char_377_gdglow__texture_sheet.png", aliases }]);
        assert_eq!(sheet(&one)[0].key, format!("{bundle}::illustration::{OPERATOR}_1+"));
        assert_eq!(sheet(&two)[0].kind, PartKind::Bundle);
    }

    #[test]
    fn one_pack_offers_each_outfit_with_all_its_pictures_and_models() {
        let targets = [outfit("snow#5", true, true), outfit("summer#12", true, false), outfit("sanrio#1", false, false)].concat();
        let groups = group(PACK, &targets);
        assert_eq!(groups.iter().map(|group| group.resources.len()).collect::<Vec<_>>(), [4, 8, 3, 2, 8, 3, 2, 6, 3]);
        for group in &groups {
            assert_eq!(bundle_of(&group.key).as_deref(), Some(PACK));
            assert_eq!(selection_key(&group.key.to_uppercase()).as_deref(), Some(group.key.as_str()));
        }
        // A dependency nothing is known of keeps the bundle whole. A dynamic bundle is one part
        // whatever its effects are called.
        let mixed = [outfit("summer#12", true, false), vec!["unresolved.png".into()]].concat();
        assert_eq!(group(PACK, &mixed)[0].key, PACK);
        let effects = ["char_377_gdglow_summer#12__texture_350_surtr_07.png".to_owned()];
        assert_eq!(group("arts/dynchars/char_377_gdglow_summer#12.ab", &effects)[0].skin, "char_377_gdglow_summer#12");
    }

    #[test]
    fn the_default_look_has_a_part_for_each_elite_stage() {
        let base = "chararts/char_377_gdglow.ab";
        let targets = ["illust_#_1.png", "illust_#_1+.png", "illust_#_2.png", "illust_#_2b.png", "#__texture_#_2_alpha.png", "front_#.skel", "back_#.png", "build_#.skel"]
            .map(|target| target.replace('#', OPERATOR));
        let groups = group(base, &targets);
        let found: Vec<_> = groups.iter().map(|group| (group.key.trim_start_matches(base), group.stage, group.resources.len())).collect();
        assert_eq!(
            found,
            [
                ("::illustration::char_377_gdglow_1", Some(Stage::Default), 1),
                ("::illustration::char_377_gdglow_1+", Some(Stage::Elite1), 1),
                ("::illustration::char_377_gdglow_2", Some(Stage::Elite2), 3),
                ("::battle::char_377_gdglow", None, 2),
                ("::base::char_377_gdglow", None, 1)
            ]
        );
        let older = format!("{base}::illustration::{OPERATOR}");
        assert_eq!(merged_key(&groups[1].key), Some(older.clone()));
        assert_eq!(merged_key(&groups[3].key), None);
        assert_eq!(selection_key(&older), Some(older));
        assert_eq!(selection_key(&format!("{base}::battle::{OPERATOR}_2")), None);
    }

    #[test]
    fn each_picture_of_an_album_is_a_part_with_its_mask() {
        let album = "avg/imgs/avg_img_40_0.ab";
        let targets = ["40_i01.png", "40_i02.png", "40_i02[alpha].png"].map(|name| format!("avg_img_40_0__texture_{name}"));
        let found: Vec<_> = group(album, &targets).into_iter().map(|group| (group.key, group.resources.len())).collect();
        assert_eq!(found, [(format!("{album}::picture::40_i01"), 1), (format!("{album}::picture::40_i02"), 2)]);
        assert!(selection_key(&found[0].0).is_some());
        assert_eq!(selection_key("avg/images/75_i02.ab::picture::75_i02"), None);
    }

    #[test]
    fn keys_accept_no_paths_and_no_other_roles() {
        assert_eq!(selection_key(r"AVG\imgs\cg.012abc.ab").as_deref(), Some("avg/imgs/cg.ab"));
        for bad in ["../x.ab", "C:/x.ab", "x.ab::base::", "x.ab::voice::char_1_a", "x.ab::base::char_1_a::", "a//x.ab"] {
            assert_eq!((selection_key(bad), logical_key(bad)), (None, None), "{bad}");
        }
    }
}
