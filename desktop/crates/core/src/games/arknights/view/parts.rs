//! Parts: what the game shows as one thing, such as an outfit's artwork, its battle model or a
//! story portrait. Every Mod that replaces a part is one version of it, and the game's own is
//! another.

use std::{collections::HashSet, sync::Arc};

use indexmap::IndexMap;

use super::{
    items::Item,
    listed::{self, OperatorNames, Section as ItemSection, pattern},
    relations::Change,
    stories::{StoryBook, StoryGroup, album_pictures, picture_key},
};
use crate::{
    characters::skins::AppearanceSection,
    games::arknights::{
        appearance::{AppearanceScope, ContentType, Form, LibraryMod},
        art,
        layout::{self, ModName},
        library::targets_overlap,
        preview::{ObjectType, PreviewListing},
        resource_groups::{BundlePart, PartKind, Stage},
        service::UsePart,
        story_index::GameNames,
    },
    prelude::*,
    support::collate,
};

/// What a part is. The first four belong to an outfit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Illustration,
    Dynamic,
    Battle,
    Base,
    Story,
    Cg,
    Background,
    Other,
    Voice,
    /// A thing that is listed by itself, with its one part.
    Item(ItemSection),
}

impl Kind {
    pub fn is_of_outfit(self) -> bool {
        matches!(self, Self::Illustration | Self::Dynamic | Self::Battle | Self::Base)
    }

    pub fn is_sound(self) -> bool {
        use ItemSection as Of;
        matches!(
            self,
            Self::Voice
                | Self::Item(
                    Of::Music
                        | Of::Voice
                        | Of::StorySounds
                        | Of::OperatorSounds
                        | Of::EnemySounds
                        | Of::ActivitySounds
                        | Of::GeneralSounds
                )
        )
    }

    /// Whether [`arknights_group_previews`](crate::api::arknights_preview::arknights_group_previews)
    /// can tell versions of it apart.
    pub fn is_compared(self) -> bool {
        self.is_of_outfit() || self == Self::Story
    }

    fn of_bundle(bundle: &str) -> Self {
        if bundle.starts_with("audio/") {
            Self::Voice
        } else if bundle.starts_with("avg/characters/") {
            Self::Story
        } else if pattern!(r"^avg/(?:imgs|images|bg|backgrounds)/").is_match(bundle) {
            Self::Cg
        } else {
            Self::Other
        }
    }

    fn section_name(self) -> String {
        let id = match self {
            Self::Story => "story",
            Self::Cg => "cg",
            Self::Background => "background",
            Self::Voice => "voice",
            Self::Item(section) => return section.name(),
            _ => "other",
        };
        t!(&format!("arknights.parts.sections.{id}"))
    }
}

/// A Mod as the page of a part shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VersionMod {
    pub name: ModName,
    pub title: String,
    /// The package it was cut from.
    pub package_name: Option<String>,
    pub enabled: bool,
    pub bundles: Vec<BundlePart>,
    /// It holds recordings, which the PC client cannot replace.
    pub voice: bool,
    /// Why its import could not be converted.
    pub issue: Option<String>,
    /// Filed on another page than the one that shows it.
    pub elsewhere: bool,
}

impl VersionMod {
    pub fn from_library(entry: &LibraryMod) -> Self {
        let title =
            if entry.display_name.is_empty() { layout::version_label(&entry.mod_name) } else { &entry.display_name };
        Self {
            name: ModName::new(&entry.character_name, &entry.mod_name),
            title: title.to_owned(),
            package_name: entry.package_name.clone(),
            enabled: entry.enabled,
            bundles: entry.bundles.clone(),
            ..Default::default()
        }
    }

    pub fn new(name: ModName, title: String, enabled: bool, scope: AppearanceScope) -> Self {
        let voice = scope.content_types.contains(&ContentType::Voice);
        Self { name, title, enabled, voice, bundles: scope.bundles, ..Default::default() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    /// `character/Mod`.
    pub id: String,
    pub game_mod: Arc<VersionMod>,
    /// What it holds of the part. Nothing for a version that can only be looked at: of a kind the
    /// PC client cannot load, or still the author's file.
    pub holds: Option<BundlePart>,
    pub enabled: bool,
}

impl Version {
    pub fn owner(&self) -> &ModName {
        &self.game_mod.name
    }
    pub fn title(&self) -> &str {
        &self.game_mod.title
    }
    pub fn is_blocked(&self) -> bool {
        self.holds.is_none()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub key: String,
    pub bundle: String,
    pub kind: Kind,
    /// The outfit in the spelling of the game's files.
    pub skin: String,
    pub stage: Option<Stage>,
    /// The texture's name in an album.
    pub picture: Option<String>,
    pub title: String,
    /// The outfit's name, or what kind of thing it is.
    pub owner: String,
    /// Where a picture is kept, beside its title.
    pub note: String,
    /// Nothing the PC client can load. It is listed to be looked at.
    pub blocked: bool,
    /// Those in use first.
    pub versions: Vec<Version>,
}

impl Part {
    fn new(key: &str, bundle: &str, kind: Kind) -> Self {
        Self {
            key: key.into(),
            bundle: bundle.into(),
            kind,
            skin: String::new(),
            stage: None,
            picture: None,
            title: String::new(),
            owner: String::new(),
            note: String::new(),
            blocked: false,
            versions: Vec::new(),
        }
    }

    /// The part a key names.
    fn of_key(key: &str) -> Self {
        let mut levels = key.split("::");
        let bundle = levels.next().unwrap_or_default();
        let (Some(role), Some(name)) = (levels.next(), levels.next()) else {
            return Self::new(key, bundle, Kind::of_bundle(bundle));
        };
        let kind = match role {
            "illustration" => Kind::Illustration,
            "dynamic" => Kind::Dynamic,
            "battle" => Kind::Battle,
            "base" => Kind::Base,
            _ => {
                let kind = if name.starts_with("bg_") { Kind::Background } else { Kind::of_bundle(bundle) };
                return Self { picture: Some(name.into()), ..Self::new(key, bundle, kind) };
            }
        };
        // The default look's artwork is one part per elite stage, named in its key.
        let staged =
            pattern!(r"^(char_[0-9]+_[a-z0-9]+)_(1\+?|2)$").captures(name).filter(|_| kind == Kind::Illustration);
        let (skin, stage) = match &staged {
            Some(found) => (found.get(1).unwrap().as_str(), Stage::parse(&found[2])),
            None => (name, None),
        };
        Self { skin: skin.into(), stage, ..Self::new(key, bundle, kind) }
    }

    fn blocked(title: String, kind: Kind) -> Self {
        let key = format!("raw:{title}");
        Self { title, blocked: true, ..Self::new(&key, "", kind) }
    }

    /// The first version in use. It gives the picture of the part and is what others are compared
    /// with.
    pub fn effective(&self) -> Option<&Version> {
        self.versions.first().filter(|version| version.enabled)
    }

    pub fn in_use(&self) -> usize {
        self.versions.iter().filter(|version| version.enabled).count()
    }

    pub fn version(&self, id: &str) -> Option<&Version> {
        self.versions.iter().find(|version| version.id == id)
    }

    /// Outfit and part together, for a title on its own.
    pub fn full_title(&self) -> String {
        if self.owner.is_empty() || self.owner == self.title {
            self.title.clone()
        } else {
            format!("{} · {}", self.owner, self.title)
        }
    }

    fn add(&mut self, game_mod: &Arc<VersionMod>, holds: Option<BundlePart>) {
        let enabled = holds.as_ref().is_some_and(|part| part.enabled);
        self.versions.push(Version { id: game_mod.name.id(), game_mod: game_mod.clone(), holds, enabled });
    }

    fn settle(&mut self) {
        self.versions.sort_by(|left, right| {
            right.enabled.cmp(&left.enabled).then_with(|| collate::compare_numeric(left.title(), right.title()))
        });
    }

    /// What a list says under the part's name.
    pub fn summary(&self) -> String {
        if self.blocked {
            return t!("arknights.library.previewOnly");
        }
        let state = match (self.effective(), self.in_use()) {
            (Some(_), count) if count > 1 => t!("arknights.parts.activeVersions", count = count),
            (Some(version), _) => version.title().to_owned(),
            (None, _) if self.versions.is_empty() => t!("arknights.parts.none"),
            (None, _) => t!("arknights.parts.original"),
        };
        if self.note.is_empty() { state } else { format!("{state} · {}", self.note) }
    }

    /// The versions in the order their cards are laid out: those in use, the game's own (`None`),
    /// the rest. The page takes the order once, so that a card does not jump away under the pointer
    /// when it is chosen.
    pub fn cards(&self) -> Vec<Option<String>> {
        let (used, rest): (Vec<_>, Vec<_>) = self.versions.iter().partition(|version| version.enabled);
        let ids =
            |versions: Vec<&Version>| versions.into_iter().map(|version| Some(version.id.clone())).collect::<Vec<_>>();
        let game = (!self.blocked).then_some(None);
        ids(used).into_iter().chain(game).chain(ids(rest)).collect()
    }

    /// The sides of a comparison with `candidate`: the version in use and the candidate, as
    /// positions in `versions` with the game's own after them.
    pub fn sides(&self, candidate: Option<&str>) -> [usize; 2] {
        let place = |id: Option<&str>| {
            id.and_then(|id| self.versions.iter().position(|version| version.id == id)).unwrap_or(self.versions.len())
        };
        [place(self.effective().map(|version| version.id.as_str())), place(candidate)]
    }

    /// The request a click on a version makes: it is taken into use, or released when it is in
    /// use. The game's own (`None`) releases all.
    pub fn request(&self, chosen: Option<&str>) -> Result<UsePart> {
        let selected = match chosen {
            Some(id) => {
                Some(self.version(id).ok_or_else(|| coded("PART_CHANGED", t!("arknights.errors.partChanged")))?)
            }
            None => None,
        };
        let release = selected.filter(|version| version.enabled);
        Ok(UsePart {
            choice: selected.filter(|version| !version.enabled).map(|version| version.owner().clone()),
            others: match release {
                Some(version) => vec![version.owner().clone()],
                None => self.versions.iter().map(|version| version.owner().clone()).collect(),
            },
            expected: Some(self.versions.iter().map(|version| (version.id.clone(), version.enabled)).collect()),
            approval: None,
        })
    }

    /// What [`Part::request`] switches, for the question about shared resources.
    pub fn changes(&self, chosen: Option<&str>) -> Vec<Change> {
        let selected = chosen.and_then(|id| self.version(id));
        let targets = |version: &Version| version.holds.as_ref().map(|part| part.targets.clone()).unwrap_or_default();
        let is_changed = |version: &&Version| match selected {
            None => version.enabled,
            Some(selected) if version.id == selected.id => true,
            Some(selected) => {
                !selected.enabled && version.enabled && targets_overlap(&targets(version), &targets(selected))
            }
        };
        let change = |version: &Version| Change {
            owner: version.owner().clone(),
            enable: !version.enabled,
            keys: Some(version.holds.iter().map(|part| part.key.clone()).collect()),
            parts: Some(version.holds.iter().cloned().collect()),
        };
        self.versions.iter().filter(is_changed).map(change).collect()
    }
}

/// Parts that are listed under one heading.
#[derive(Clone, Debug, PartialEq)]
pub struct PartSection {
    pub id: String,
    pub title: String,
    pub kind: Kind,
    pub skin: String,
    pub parts: Vec<Arc<Part>>,
}

impl PartSection {
    pub fn in_use(&self) -> usize {
        self.parts.iter().filter(|part| part.effective().is_some()).count()
    }
}

/// Everything of an operator, a story or a thing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parts {
    pub sections: Vec<PartSection>,
}

impl Parts {
    pub fn iter(&self) -> impl Iterator<Item = &Arc<Part>> {
        self.sections.iter().flat_map(|section| &section.parts)
    }
    pub fn find(&self, key: &str) -> Option<&Arc<Part>> {
        self.iter().find(|part| part.key == key)
    }
    /// The part a version is of.
    pub fn of_version(&self, mod_name: &str) -> Option<&Arc<Part>> {
        self.iter().find(|part| part.versions.iter().any(|version| version.owner().mod_name == mod_name))
    }
    pub fn count(&self) -> usize {
        self.iter().count()
    }
    pub fn in_use(&self) -> usize {
        self.iter().filter(|part| part.effective().is_some()).count()
    }
    pub fn is_empty(&self) -> bool {
        self.sections.is_empty()
    }
}

/// The part a version that cannot be used is of, by its place in the library.
fn blocked_title(game_mod: &VersionMod) -> String {
    let levels: Vec<_> = game_mod.name.mod_name.split(layout::SEPARATOR).collect();
    match levels[..] {
        [.., part, _] => part.to_owned(),
        _ => game_mod.title.clone(),
    }
}

/// What a part of an outfit is called: its role, and for the default look's artwork which elite
/// stage it is the picture of.
pub fn role_name(kind: PartKind, stage: Option<Stage>) -> Option<String> {
    if !matches!(kind, PartKind::Illustration | PartKind::Dynamic | PartKind::Battle | PartKind::Base) {
        return None;
    }
    let name = t!(&format!("arknights.library.parts.{}", kind.as_str()));
    Some(match stage {
        Some(stage) => {
            let id = match stage {
                Stage::Default => "stageDefault",
                Stage::Elite1 => "stageElite1",
                Stage::Elite2 => "stageElite2",
            };
            format!("{} · {name}", t!(&format!("arknights.preview.labels.{id}")))
        }
        None => name,
    })
}

fn part_kind(kind: Kind) -> PartKind {
    match kind {
        Kind::Illustration => PartKind::Illustration,
        Kind::Dynamic => PartKind::Dynamic,
        Kind::Battle => PartKind::Battle,
        Kind::Base => PartKind::Base,
        _ => PartKind::Bundle,
    }
}

fn is_bare(skin: &str) -> bool {
    pattern!(r"^char_[0-9]+_[a-z0-9]+$").is_match(skin)
}

fn outfit_place(skin: &str, sections: &[AppearanceSection]) -> Option<usize> {
    let spelled = |text: &str| text.to_lowercase().replace(['@', '#'], "_");
    let skin = spelled(skin);
    sections.iter().position(|section| section.aliases.iter().any(|alias| spelled(alias) == skin))
}

fn outfit_name(skin: &str, sections: &[AppearanceSection]) -> String {
    if let Some(section) = outfit_place(skin, sections).map(|at| &sections[at]) {
        return if section.name_zh.is_empty() { section.name.clone() } else { section.name_zh.clone() };
    }
    let form = match skin {
        "char_002_amiya" => Form::Caster,
        "char_1001_amiya2" => Form::Warrior,
        "char_1037_amiya3" => Form::Medic,
        _ if is_bare(skin) => return t!("arknights.preview.labels.original"),
        _ => return skin.to_owned(),
    };
    t!(&format!("arknights.preview.forms.{}", form.as_str()))
}

/// A whole bundle on an operator's page is named after what it shows. The number at the end of a
/// portrait's file is the only thing that tells an operator's portraits apart.
fn bundle_title(part: &Part, names: Option<&GameNames>) -> String {
    if part.kind != Kind::Story {
        return listed::item_title(names, &part.bundle);
    }
    let stem = listed::stem(&part.bundle);
    if let Some(npc) = pattern!(r"^avg_npc_([0-9]+)(?:_([0-9]+))?$").captures(stem) {
        return npc
            .get(2)
            .map_or(format!("NPC {}", &npc[1]), |variant| format!("NPC {} · {}", &npc[1], variant.as_str()));
    }
    let number = pattern!(r"_([0-9]+)$").captures(stem).map_or("1".to_owned(), |found| found[1].to_owned());
    let title = t!("arknights.parts.portrait", number = number);
    if stem.starts_with("avgnew_") { format!("{title} · {}", t!("arknights.parts.renewed")) } else { title }
}

/// The order of what belongs to no outfit.
fn sort_place(kind: Kind) -> usize {
    [Kind::Story, Kind::Cg, Kind::Other, Kind::Voice].iter().position(|other| *other == kind).unwrap_or(4)
}

/// Where the parts of an operator come from.
#[derive(Clone, Copy, Default)]
pub struct OperatorSource<'a> {
    /// What the game holds of the operator. Nothing while it is read or cannot be.
    pub listing: Option<&'a PreviewListing>,
    /// The keys of the game's parts, known before the bundles were opened.
    pub original_parts: &'a [String],
    pub mods: &'a [Arc<VersionMod>],
    /// The operator's outfits in the game's order.
    pub sections: &'a [AppearanceSection],
    pub names: Option<&'a GameNames>,
}

/// An operator by part: everything the game has of it, outfit by outfit, with the Mods for each.
pub fn of_operator(source: OperatorSource<'_>) -> Parts {
    let mut parts = IndexMap::<String, Part>::new();
    match source.listing {
        None => {
            for key in source.original_parts {
                parts.entry(key.clone()).or_insert_with(|| Part::of_key(key));
            }
        }
        Some(listing) => {
            for item in &listing.items {
                let Some(key) = listing.part_keys.get(&item.id) else { continue };
                let is_piece = item.bundle_object && item.object != Some(ObjectType::Sprite);
                // Recordings cannot be replaced on PC. They stay with the game's own resources.
                if !is_piece && !key.starts_with("audio/") {
                    parts.entry(key.clone()).or_insert_with(|| Part::of_key(key));
                }
            }
        }
    }
    // What the game could not put under an outfit leaves its bundle as a part of its own. Beside
    // the parts of the outfit it would only repeat them.
    let split: HashSet<String> =
        parts.values().filter(|part| part.kind.is_of_outfit()).map(|part| part.bundle.clone()).collect();
    parts.retain(|_, part| part.kind.is_of_outfit() || !split.contains(&part.bundle));
    for game_mod in source.mods {
        if game_mod.bundles.is_empty() && !game_mod.elsewhere {
            let part = Part::blocked(blocked_title(game_mod), if game_mod.voice { Kind::Voice } else { Kind::Other });
            parts.entry(part.key.clone()).or_insert(part).add(game_mod, None);
        }
        for holds in &game_mod.bundles {
            parts
                .entry(holds.key.clone())
                .or_insert_with(|| Part::of_key(&holds.key))
                .add(game_mod, Some(holds.clone()));
        }
    }
    let mut sections = IndexMap::<String, PartSection>::new();
    for mut part in parts.into_values() {
        let id = if part.kind.is_of_outfit() {
            part.owner = outfit_name(&part.skin, source.sections);
            format!("outfit:{}", part.skin)
        } else {
            part.owner = part.kind.section_name();
            part.owner.clone()
        };
        if !part.blocked {
            part.title =
                role_name(part_kind(part.kind), part.stage).unwrap_or_else(|| bundle_title(&part, source.names));
        }
        part.settle();
        let (title, kind, skin) = (part.owner.clone(), part.kind, part.skin.clone());
        let section =
            sections.entry(id.clone()).or_insert_with(|| PartSection { id, title, kind, skin, parts: Vec::new() });
        section.parts.push(Arc::new(part));
    }
    // The default look first, then the outfits as the game lists them, then what belongs to none.
    let rank = |section: &PartSection| match section.kind {
        kind if !kind.is_of_outfit() => (2, sort_place(kind)),
        _ if is_bare(&section.skin) => (0, 0),
        _ => (1, outfit_place(&section.skin, source.sections).unwrap_or(usize::MAX)),
    };
    let mut sections: Vec<_> = sections.into_values().collect();
    sections.sort_by(|left, right| {
        rank(left).cmp(&rank(right)).then_with(|| collate::compare_numeric(&left.title, &right.title))
    });
    for section in &mut sections {
        section.parts.sort_by(|left, right| {
            left.kind.cmp(&right.kind).then_with(|| collate::compare_numeric(&left.key, &right.key))
        });
    }
    Parts { sections }
}

/// Albums of backgrounds and the pictures with the titles of chapters are numbered files without
/// a name in the game. They are called what they are, with their number.
fn album_title(bundle: &str) -> Option<String> {
    let stem = listed::stem(bundle);
    let number = |text: &str| text.parse::<u32>().unwrap_or_default() + 1;
    if let Some(album) = pattern!(r"^avg_bkg_[a-z0-9]+?_(?:bg_)?([a-z0-9]+)_([0-9]+)$").captures(stem) {
        return Some(t!("arknights.parts.backgroundAlbum", name = &album[1], part = number(&album[2])));
    }
    let titles = pattern!(r"^avg_img_ep_([0-9]+)$").captures(stem)?;
    Some(t!("arknights.parts.chapterTitles", part = number(&titles[1])))
}

/// A story by part: every picture, background and portrait the game shows in it, with or without a
/// Mod. An album holds many pictures and each is a part; the album is named beside it.
pub fn of_story(story: &StoryGroup, book: &StoryBook, operators: &OperatorNames) -> Parts {
    let mut parts = IndexMap::<String, Part>::new();
    let of_key = |key: &str| {
        let part = Part::of_key(key);
        let is_background = part.bundle.starts_with("avg/bg/") || part.bundle.starts_with("avg/backgrounds/");
        Part { kind: if is_background { Kind::Background } else { part.kind }, ..part }
    };
    if book.story(&story.id).is_some() {
        for (bundle, picture, stories) in album_pictures(&book.catalogue) {
            if stories.contains(&story.id) {
                let key = picture_key(bundle, picture);
                parts.entry(key).or_insert_with_key(|key| of_key(key));
            }
        }
        for (key, shown) in &book.catalogue.refs {
            if shown.story_ids.contains(&story.id) && !book.catalogue.albums.contains_key(key) {
                parts.entry(key.clone()).or_insert_with_key(|key| of_key(key));
            }
        }
    }
    for entry in &story.mods {
        let game_mod = Arc::new(VersionMod::from_library(&entry.game_mod));
        let mut held = game_mod.bundles.iter().filter(|part| entry.keys.contains(&part.bundle)).peekable();
        if held.peek().is_none() {
            let is_portrait = entry.keys.iter().all(|key| key.contains("characters/"));
            let part = Part::blocked(blocked_title(&game_mod), if is_portrait { Kind::Story } else { Kind::Cg });
            parts.entry(part.key.clone()).or_insert(part).add(&game_mod, None);
        }
        for holds in held {
            parts.entry(holds.key.clone()).or_insert_with_key(|key| of_key(key)).add(&game_mod, Some(holds.clone()));
        }
    }
    let (background, episode) = (t!("arknights.parts.background"), t!("arknights.parts.titlePicture"));
    let mut sections = [Kind::Cg, Kind::Background, Kind::Story].map(|kind| PartSection {
        id: kind.section_name(),
        title: kind.section_name(),
        kind,
        skin: String::new(),
        parts: Vec::new(),
    });
    for mut part in parts.into_values() {
        if !matches!(part.kind, Kind::Cg | Kind::Background | Kind::Story) {
            part.kind = Kind::Cg;
        }
        part.owner = part.kind.section_name();
        if !part.blocked {
            let whole = album_title(&part.bundle).unwrap_or_else(|| match part.kind {
                Kind::Story => {
                    let operator = book.catalogue.refs.get(&part.bundle).and_then(|shown| shown.operator_id.as_deref());
                    listed::portrait_title(&part.bundle, operators, operator)
                }
                _ => listed::picture_bundle_title(&part.bundle),
            });
            match &part.picture {
                Some(picture) => {
                    part.title = art::picture_title_in(picture, &background, &episode);
                    part.note = whole;
                }
                None => part.title = whole,
            }
        }
        part.settle();
        if let Some(section) = sections.iter_mut().find(|section| section.kind == part.kind) {
            section.parts.push(Arc::new(part));
        }
    }
    for section in &mut sections {
        section.parts.sort_by(|left, right| {
            let order = collate::compare_numeric(&left.bundle, &right.bundle);
            order.then_with(|| match (&left.picture, &right.picture) {
                (Some(left), Some(right)) => collate::compare_numeric(left, right),
                (left, right) => left.is_some().cmp(&right.is_some()),
            })
        });
    }
    Parts { sections: sections.into_iter().filter(|section| !section.parts.is_empty()).collect() }
}

/// A thing that is listed by itself: one part with its versions.
pub fn of_item(item: &Item) -> Part {
    let blocked = item.key.starts_with('?');
    let mut part = Part {
        title: item.title.clone(),
        owner: item.section.name(),
        blocked,
        ..Part::new(&item.key, &item.key, Kind::Item(item.section))
    };
    for entry in &item.mods {
        let game_mod = Arc::new(VersionMod::from_library(entry));
        // Resources whose bundle is not known have no original to go back to.
        let holds =
            game_mod.bundles.iter().find(|holds| !blocked && holds.bundle.eq_ignore_ascii_case(&item.key)).cloned();
        part.add(&game_mod, holds);
    }
    part.settle();
    part
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::arknights::{appearance::Subject, story_index::GameNames as Names};

    const ART: &str = "chararts/char_377_gdglow.ab";
    const SKINS: &str = "skinpack/char_377_gdglow.ab";

    fn holds(key: &str, enabled: bool) -> BundlePart {
        BundlePart { key: key.into(), bundle: key.split("::").next().unwrap().into(), enabled, ..Default::default() }
    }
    fn version(name: &str, keys: &[&str], enabled: bool) -> Arc<VersionMod> {
        let name = ModName::new("澄闪", name);
        let title = layout::version_label(&name.mod_name).to_owned();
        Arc::new(VersionMod {
            name,
            title,
            enabled,
            bundles: keys.iter().map(|key| holds(key, enabled)).collect(),
            ..Default::default()
        })
    }

    #[test]
    fn a_click_switches_one_version_and_the_original_releases_all() {
        let bird = "skinpack/token_10003_cgbird_bird.ab";
        let make = |name: &str, enabled, target: &str| {
            let mut game_mod = (*version(name, &[bird], enabled)).clone();
            game_mod.bundles[0].targets = vec![target.into()];
            Arc::new(game_mod)
        };
        let mods = [
            make("挽歌", true, "witch_1.png"),
            make("流辉", false, "sightseer_1.png"),
            make("替换", false, "witch_1[alpha].png"),
        ];
        let part_of = |mods: &[Arc<VersionMod>]| {
            of_operator(OperatorSource { mods, ..Default::default() }).find(bird).unwrap().clone()
        };
        let part = part_of(&mods);
        let changed = |part: &Part, id: Option<&str>| -> Vec<(String, bool)> {
            part.changes(id).into_iter().map(|change| (change.owner.mod_name, change.enable)).collect()
        };
        assert_eq!(changed(&part, Some("澄闪/流辉")), [("流辉".into(), true)]);
        assert_eq!(changed(&part, Some("澄闪/替换")), [("挽歌".into(), false), ("替换".into(), true)]);
        let both = part_of(&[mods[0].clone(), make("流辉", true, "sightseer_1.png"), mods[2].clone()]);
        assert_eq!(both.summary(), "2 个版本使用中");
        let release = both.request(Some("澄闪/流辉")).unwrap();
        assert_eq!((release.choice, release.others), (None, vec![ModName::new("澄闪", "流辉")]));
        assert_eq!(changed(&both, None).len(), 2);
        assert!(both.request(Some("澄闪/gone")).is_err());
        assert_eq!((both.sides(None), both.sides(Some("澄闪/替换"))), ([0, 3], [0, 2]));
    }

    #[test]
    fn an_operator_lists_every_part_the_game_has_outfit_by_outfit() {
        let art = format!("{ART}::illustration::char_377_gdglow_2");
        let model = format!("{ART}::battle::char_377_gdglow");
        let snow = format!("{SKINS}::illustration::char_377_gdglow_snow#5");
        let live = "arts/dynchars/char_377_gdglow_summer#12.ab::dynamic::char_377_gdglow_summer#12";
        let portrait = "avg/characters/avg_377_gdglow_1.ab";
        let keys = [art.as_str(), &model, &snow, live, portrait, "audio/sound_beta_2/voice/char_377_gdglow.ab", ART];
        let mut listing = PreviewListing::default();
        for (at, key) in keys.iter().enumerate() {
            listing
                .items
                .push(crate::games::arknights::preview::PreviewItem { id: at.to_string(), ..Default::default() });
            listing.part_keys.insert(at.to_string(), key.to_string());
        }
        let raw = VersionMod { voice: true, ..(*version("语音 · 中文›Raw", &[], false)).clone() };
        let mods = [
            version("原皮 · 立绘›B art", &[&art], true),
            version("原皮 · 立绘›A art", &[&art], false),
            version("喜夜侍者 · 立绘›Snow", &[&snow], false),
            Arc::new(raw),
        ];
        let outfit = |name: &str, alias: &str| AppearanceSection {
            name_zh: name.into(),
            aliases: vec![alias.into()],
            ..Default::default()
        };
        let sections =
            [outfit("喜夜侍者", "char_377_gdglow_snow#5"), outfit("夏卉 FA394", "char_377_gdglow_summer@12")];
        let source = OperatorSource { listing: Some(&listing), mods: &mods, sections: &sections, ..Default::default() };
        let parts = of_operator(source);
        let shown: Vec<_> = parts
            .sections
            .iter()
            .map(|section| {
                (section.title.as_str(), section.parts.iter().map(|part| part.title.as_str()).collect::<Vec<_>>())
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("原皮", vec!["精二 · 立绘", "战斗小人"]),
                ("喜夜侍者", vec!["立绘"]),
                ("夏卉 FA394", vec!["动态立绘"]),
                ("剧情立绘", vec!["剧情立绘 1"]),
                ("语音", vec!["语音 · 中文"])
            ]
        );
        let artwork = parts.find(&art).unwrap();
        assert_eq!(artwork.summary(), "B art");
        let ids = ["澄闪/原皮 · 立绘›B art", "澄闪/原皮 · 立绘›A art"].map(str::to_owned);
        assert_eq!(artwork.cards(), [Some(ids[0].clone()), None, Some(ids[1].clone())]);
        let request = artwork.request(Some(&ids[1])).unwrap();
        assert_eq!(request.expected.unwrap(), [(ids[0].clone(), true), (ids[1].clone(), false)].into());
        assert_eq!(
            (parts.find(&model).unwrap().summary(), parts.find(&snow).unwrap().summary()),
            ("暂无 Mod".into(), "游戏原版".into())
        );
        // What the PC client cannot load is listed to look at and not to use.
        let voices = parts.sections[4].parts[0].clone();
        assert_eq!((voices.blocked, voices.cards()), (true, vec![Some("澄闪/语音 · 中文›Raw".into())]));
        // The same parts are known before the bundles were opened, and those of the Mods without a game.
        let known: Vec<_> = keys[..5].iter().map(|key| key.to_string()).collect();
        let early = of_operator(OperatorSource { listing: None, original_parts: &known, ..source });
        assert!(early.iter().map(|part| &part.key).eq(parts.iter().map(|part| &part.key)));
        assert_eq!(of_operator(OperatorSource { listing: None, original_parts: &[], ..source }).count(), 3);
    }

    #[test]
    fn a_story_lists_each_picture_background_and_portrait() {
        let (album, back, amiya) =
            ("avg/imgs/avg_img_1_0.ab", "avg/bg/avg_bkg_h1_bg_ch_0.ab", "avg/characters/char_002_amiya_1.ab");
        let catalogue = json!({
            "stories": { "main_1": { "id": "main_1", "kind": "main", "title": "一" } },
            "albums": {
                album: { "avg_1_1": ["main_1"], "bg_1_reflect": ["main_1", "main_3"], "avg_1_3": ["main_3"] },
                back: { "street": ["main_1"] },
                "avg/images/75_i02.ab": { "75_i02": ["main_1"] }
            },
            "refs": { amiya: { "storyIds": ["main_1"], "operatorId": "char_002_amiya" }, "avg/characters/avg_npc_012.ab": { "storyIds": ["main_1"] } }
        });
        let book = StoryBook::new(Arc::new(serde_json::from_value(catalogue).unwrap()));
        let picture = format!("{album}::picture::avg_1_1");
        let entry = |name: &str, enabled| {
            Arc::new(LibraryMod {
                character_name: "剧情图集".into(),
                mod_name: name.into(),
                enabled,
                subjects: vec![Subject {
                    key: album.into(),
                    category: crate::games::arknights::appearance::SubjectCategory::Cg,
                    ..Default::default()
                }],
                bundles: vec![BundlePart {
                    targets: vec!["avg_img_1_0__texture_avg_1_1.png".into()],
                    ..holds(&picture, enabled)
                }],
                ..Default::default()
            })
        };
        let operators = OperatorNames::from([("char_002_amiya".to_owned(), "阿米娅".to_owned())]);
        let groups = super::super::stories::group(&book, &[entry("Red", true), entry("Blue", false)], &operators);
        let parts = of_story(&groups[0], &book, &operators);
        let shown: Vec<_> = parts
            .sections
            .iter()
            .map(|section| {
                (section.title.as_str(), section.parts.iter().map(|part| part.title.as_str()).collect::<Vec<_>>())
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("剧情 CG", vec!["CG 02", "CG 1"]),
                ("剧情背景", vec!["street", "背景 1 · reflect"]),
                ("剧情立绘", vec!["NPC 012", "阿米娅 1"])
            ]
        );
        let red = parts.find(&picture).unwrap();
        assert_eq!((red.summary().as_str(), red.versions.len()), ("Red · 图集 1 · 1", 2));
    }

    #[test]
    fn a_thing_is_one_part_with_its_versions() {
        let key = "arts/ui/namecardskin/[uc]nc_b.ab";
        let mut item = Item::new(key, super::super::listed::Tab::Namecards, &Names::default(), None).unwrap();
        let entry = |name: &str, bundles| {
            Arc::new(LibraryMod {
                character_name: "名片".into(), mod_name: name.into(), bundles, ..Default::default()
            })
        };
        item.mods = vec![entry("Raw", vec![]), entry("B one", vec![holds(key, true)])];
        let part = of_item(&item);
        assert_eq!((part.title.as_str(), part.owner.as_str(), part.summary().as_str()), ("nc_b", "名片", "B one"));
        assert!(part.versions[1].is_blocked());
    }
}
