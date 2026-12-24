//! What an item is of: the outfit it shows, the part it belongs to, the Mods that replace it.

use std::{collections::BTreeMap, sync::LazyLock};

use regex::Regex;

use super::*;
use crate::{
    characters::skins::AppearanceSection,
    games::arknights::{
        art,
        files,
        names::{Names, Outfit},
        resource_groups::{Resource, group_resources, logical_key},
    },
};

macro_rules! pattern {
    ($name:ident, $text:literal) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).expect("a valid pattern"));
    };
}

fn normalize(name: &str) -> String {
    name.to_lowercase().replace(['#', '@'], "_")
}

/// The form of an operator with several, by its id. A Mod of one form has no need of the game's
/// tables to tell.
fn form_of(operator: &str) -> Option<Form> {
    match operator {
        "char_002_amiya" => Some(Form::Caster),
        "char_1001_amiya2" => Some(Form::Warrior),
        "char_1037_amiya3" => Some(Form::Medic),
        _ => None,
    }
}

/// Names the outfit each model, picture and voice belongs to, by the aliases of the operator's
/// outfits.
pub(super) fn annotate(items: &mut [PreviewItem], ids: &[String], outfits: &[AppearanceSection]) {
    pattern!(VOICE, r"(?i)(?:^|/)voice[^/]*/");
    pattern!(MARK, r"(?i)(?:\.[a-f0-9]{6})?\.ab$");
    pattern!(OWNER, r"^char_[0-9]+_[a-z0-9]+");
    let mut skins = HashMap::new();
    for outfit in outfits {
        let name = if outfit.name_zh.is_empty() { &outfit.name } else { &outfit.name_zh };
        for alias in &outfit.aliases {
            skins.entry(normalize(alias)).or_insert(name);
        }
    }
    let ids: Vec<String> = ids.iter().map(|id| normalize(id)).collect();
    for item in items {
        let bundle = if item.bundle.is_empty() { &item.source } else { &item.bundle };
        // Names of clips such as CN_001 repeat in every pack. The bundle names the form and the
        // outfit.
        let voice = item.kind == ItemKind::Audio && VOICE.is_match(bundle);
        let subject = if item.subject.is_empty() && voice {
            normalize(&MARK.replace(bundle.rsplit('/').next().unwrap_or_default(), ""))
        } else {
            normalize(&item.subject)
        };
        if subject.is_empty() {
            continue;
        }
        let owner = OWNER.find(&subject).map(|owner| owner.as_str());
        let form = item.form.or_else(|| form_of(owner?));
        item.form = form;
        if let Some(skin) = skins.get(&subject) {
            item.skin = (*skin).clone();
            continue;
        }
        if voice {
            continue;
        }
        // The operator's own art, also by elite stage. Each form counts as the operator.
        let own = |id: &str| {
            subject.strip_prefix(id).is_some_and(|rest| {
                let rest = rest.strip_prefix('_').map(|rest| rest.strip_suffix('+').unwrap_or(rest));
                subject == id || rest.is_some_and(|stage| stage.len() == 1 && stage.as_bytes()[0].is_ascii_digit())
            })
        };
        if ids.iter().any(|id| own(id)) || owner.is_some_and(|owner| form.is_some() && own(owner)) {
            item.skin.clear();
            item.base = true;
        }
    }
}

/// The part of the game an item is of, in the keys the switches use.
pub fn preview_key(item: &PreviewItem, bundle: &str) -> String {
    pattern!(CHARACTER, r"(?i-u)^char_[0-9]+_");
    let mut target = if item.name.is_empty() { item.subject.clone() } else { item.name.clone() };
    let lower = target.to_lowercase();
    if item.kind == ItemKind::Image && CHARACTER.is_match(&target) && !lower.contains("__texture_") {
        // The game names a picture after its texture, without the prefix of the tools.
        target.insert_str(0, "illust_");
    }
    let sided = ["front_", "back_", "build_"].iter().any(|side| lower.starts_with(side));
    if let (ItemKind::Spine, Some(role), false) = (item.kind, item.role.filter(|role| role.is_chibi()), sided) {
        // A battle model without a side is switched with the front and the back.
        let side = if role == Role::Battle { "front" } else { role.as_str() };
        target = format!("{side}_{target}");
    }
    let groups = group_resources(&[Resource { bundle, target: &target, aliases: &[] }]);
    groups.into_iter().next().map(|group| group.key).unwrap_or_default()
}

/// Whether a Mod's part concerns an item. A pack of summons holds unrelated looks under one key,
/// and a file for one of them must not mark the others.
fn touches(item: &PreviewItem, part: &BundlePart) -> bool {
    let stem = |name: &str| {
        pattern!(EXTENSION, r"\.(?:png|atlas|skel|json)$");
        pattern!(PAGE, r"__(?:page|atlas)[0-9]+$");
        let key = files::resource_key(name);
        let key = EXTENSION.replace(&key, "");
        let key = PAGE.replace(key.strip_suffix("[alpha]").unwrap_or(&key), "").into_owned();
        let side = ["front_", "back_", "build_"].iter().find_map(|side| key.strip_prefix(side)).map(str::to_owned);
        side.unwrap_or(key)
    };
    if part.targets.is_empty() || item.name.is_empty() {
        return true;
    }
    let name = stem(&item.name);
    if !["token_", "trap_", "enemy_"].iter().any(|kind| name.starts_with(kind)) {
        return true;
    }
    part.targets.iter().any(|target| stem(target) == name)
}

/// The Mods that replace each bundle and, where their files say so, each item.
pub(super) fn replacements(items: &[PreviewItem], bundles: &[String], mods: &[EnabledMod]) -> Replacements {
    let wanted: HashSet<String> = bundles.iter().filter_map(|bundle| logical_key(bundle)).collect();
    let mut result = Replacements::new();
    let mut owners = BTreeMap::<&str, Vec<(&EnabledMod, Vec<&BundlePart>)>>::new();
    for own in mods {
        let mut parts = BTreeMap::<&str, Vec<&BundlePart>>::new();
        for part in own.parts.iter().filter(|part| wanted.contains(&part.bundle)) {
            parts.entry(&part.bundle).or_default().push(part);
        }
        for (bundle, parts) in parts {
            result.entry(bundle.to_owned()).or_default().push(own.replaces(bundle));
            owners.entry(bundle).or_default().push((own, parts));
        }
    }
    for item in items {
        let Some(bundle) = logical_key(&item.source) else { continue };
        let Some(mods) = owners.get(bundle.as_str()) else { continue };
        let key = preview_key(item, &bundle);
        // Unknown names use what is said of the bundle. An empty list says that another part of
        // the bundle is replaced.
        if key == bundle && !mods.iter().any(|(_, parts)| parts.iter().any(|part| !part.targets.is_empty())) {
            continue;
        }
        let own = mods.iter().filter_map(|(own, parts)| {
            let part = parts.iter().find(|part| (part.key == key || part.key == bundle) && touches(item, part))?;
            Some(own.replaces(&part.key))
        });
        result.insert(item.id.clone(), own.collect());
    }
    result
}

impl EnabledMod {
    fn replaces(&self, key: &str) -> Replacement {
        Replacement {
            character_name: self.character_name.clone(),
            mod_name: self.mod_name.clone(),
            key: Some(key.to_owned()),
        }
    }
}

/// Whether an item is a summon, a device or an enemy.
pub(super) fn is_member(item: &PreviewItem) -> bool {
    pattern!(MEMBER, r"(?i-u)^(?:front_|back_|build_)?(?:token|trap|enemy)_");
    item.kind == ItemKind::Spine && MEMBER.is_match(if item.subject.is_empty() { &item.name } else { &item.subject })
}

/// Names summons, devices and enemies as the game does. A look of a summon ends like the outfit
/// of the operator who calls it.
pub(super) fn name_members(items: &mut [PreviewItem], names: &Names) {
    pattern!(LOOK, r"^token_[0-9]+_([a-z0-9]+)_.+_([a-z0-9]+)[#@]([0-9]+)$");
    pattern!(NUMBERED, r"^(?:token|trap)_[0-9]+_");
    let tables = names.index.as_deref().map(|index| &index.names);
    for item in items.iter_mut().filter(|item| item.kind == ItemKind::Spine) {
        let subject = if item.subject.is_empty() { &item.name } else { &item.subject };
        let stem = subject.to_lowercase();
        let side = ["front_", "back_", "build_"].iter().find_map(|side| stem.strip_prefix(side));
        let stem = side.unwrap_or(&stem);
        let mut title = tables.and_then(|names| names.tokens.get(stem).or_else(|| names.enemies.get(stem))).cloned();
        if let Some(look) = LOOK.captures(stem) {
            let owner = names.operators.iter().find(|(id, _)| id.ends_with(&format!("_{}", &look[1])));
            let suffix = format!("_{}_{}", &look[2], &look[3]);
            let wears = |outfit: &&Outfit| outfit.aliases.iter().any(|alias| normalize(alias).ends_with(&suffix));
            let outfit = owner.and_then(|(_, name)| names.sections.get(name)).and_then(|own| own.iter().find(wears));
            let name = outfit.map(|outfit| if outfit.name_zh.is_empty() { &outfit.name } else { &outfit.name_zh });
            title = name.filter(|name| !name.is_empty()).cloned().or(title);
        } else if title.is_none()
            && let (Some(prefix), Some(names)) = (NUMBERED.find(stem), tables)
        {
            // Every variant of a number has the same name, or none is used.
            let mut variants = names.tokens.iter().filter(|(id, _)| id.starts_with(prefix.as_str())).map(|(_, name)| name);
            title = variants.next().filter(|first| variants.all(|name| name == *first)).cloned();
        }
        if let Some(title) = title {
            item.title = title;
        }
    }
}

/// How pictures are ordered, see [`art::compare_art`].
pub(super) fn art_of(item: &PreviewItem) -> art::Art<'_> {
    art::Art {
        name: &item.name,
        bundle: if item.bundle.is_empty() { &item.source } else { &item.bundle },
        image: item.kind == ItemKind::Image,
        category: item.category.map_or("", ItemCategory::as_str),
    }
}

/// Whether a picture only says how much another one covers.
pub fn is_mask(name: &str) -> bool {
    pattern!(MASK, r"(?i-u)(?:\[alph[ae]\]|_alpha)(?:\.png)?$");
    MASK.is_match(name)
}

/// The item that stands for a part in a list.
pub(super) fn representative<'a>(listing: &'a PreviewListing, part: &str) -> Option<&'a PreviewItem> {
    const ROLES: [Role; 7] =
        [Role::Dynamic, Role::Front, Role::Battle, Role::Build, Role::Back, Role::Entrance, Role::Portrait];
    let shown = |item: &&PreviewItem| {
        (!item.bundle_object || item.object == Some(ObjectType::Sprite)) && listing.in_part(item, part)
    };
    let items: Vec<&PreviewItem> = listing.items.iter().filter(shown).collect();
    let mut images: Vec<_> = items.iter().copied().filter(|item| item.kind == ItemKind::Image).collect();
    if let Some(theme) = art::home_theme_id(part) {
        let emblem = items.iter().find(|item| item.category == Some(ItemCategory::ThemeIcon) && item.name == theme);
        return emblem.copied().or_else(|| images.into_iter().min_by(|a, b| art::compare_theme_art(art_of(a), art_of(b))));
    }
    // A name card's own pictures are filed with the effects. Elsewhere an effect is no one's
    // picture, and a mask never is.
    let effect = |item: &PreviewItem| {
        item.category == Some(ItemCategory::Effect) && art::card_part(art_of(item)).is_none()
    };
    images.retain(|item| !is_mask(&item.name));
    images.sort_by(|a, b| {
        let stage = |item: &PreviewItem| item.stage.map_or(3, |stage| stage as usize);
        (stage(a), effect(a)).cmp(&(stage(b), effect(b))).then_with(|| art::compare_art(art_of(a), art_of(b)))
    });
    let role = |item: &PreviewItem| ROLES.iter().position(|role| Some(*role) == item.role).unwrap_or(ROLES.len());
    let model = items.iter().copied().filter(|item| item.kind == ItemKind::Spine).min_by_key(|item| role(item));
    // Moving artwork is the model; the pictures beside it are its effects.
    if part.contains("::dynamic::") && model.is_some() {
        return model;
    }
    let portrait = items.iter().copied().find(|item| item.kind == ItemKind::Portrait);
    images.first().copied().or(portrait).or(model)
}
