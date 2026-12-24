//! What a Mod is of: outfits, kinds of content, languages, and the subjects of a library.

use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, PoisonError, RwLock},
};

use indexmap::IndexSet;
use regex::Regex;

use super::{
    bundle_selection::{Loadable, describe_bundles, is_loadable},
    content_types::{ContentResource, classify_content_types, classify_subjects},
    files::{self, Listing, ReadOptions, WalkOptions},
    layout::version_label,
    library_cache::{self, Lane, Request},
    resource_groups::{BundlePart, loose_binding},
};
use crate::{
    characters::skins::{AppearanceSection, BASE_APPEARANCE_SECTION_ID, SectionKind},
    mods::{metadata::read_mod_metadata, store},
    prelude::*,
    support::js,
};

macro_rules! pattern {
    ($name:ident, $text:literal) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).expect("a valid pattern"));
    };
}

/// The section of resources several outfits use.
pub const SHARED_SECTION: &str = "arknights:shared";

/// The forms of Amiya. Every other operator has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Form {
    Caster,
    Warrior,
    Medic,
    /// One this version does not know.
    #[serde(other)]
    Other,
}

impl Form {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Caster => "caster",
            Self::Warrior => "warrior",
            Self::Medic => "medic",
            Self::Other => "other",
        }
    }
}

/// A kind of content, in the order kinds are listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ContentType {
    BaseIllustration,
    SkinIllustration,
    Illustration,
    Dynamic,
    BaseChibi,
    SkinChibi,
    Chibi,
    StoryPortrait,
    Avatar,
    Portrait,
    Cg,
    Background,
    Voice,
    Music,
    Sound,
    Effect,
    Enemy,
    Summon,
    BattleObject,
    Namecard,
    Ui,
    Map,
    Video,
    Other,
}

impl ContentType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BaseIllustration => "baseIllustration",
            Self::SkinIllustration => "skinIllustration",
            Self::Illustration => "illustration",
            Self::Dynamic => "dynamic",
            Self::BaseChibi => "baseChibi",
            Self::SkinChibi => "skinChibi",
            Self::Chibi => "chibi",
            Self::StoryPortrait => "storyPortrait",
            Self::Avatar => "avatar",
            Self::Portrait => "portrait",
            Self::Cg => "cg",
            Self::Background => "background",
            Self::Voice => "voice",
            Self::Music => "music",
            Self::Sound => "sound",
            Self::Effect => "effect",
            Self::Enemy => "enemy",
            Self::Summon => "summon",
            Self::BattleObject => "battleObject",
            Self::Namecard => "namecard",
            Self::Ui => "ui",
            Self::Map => "map",
            Self::Video => "video",
            Self::Other => "other",
        }
    }
}

/// The outfits some resources belong to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResourceScope {
    /// The one outfit, or [`SHARED_SECTION`].
    pub section_id: String,
    pub section_ids: Vec<String>,
    /// Some resources could not be told apart.
    pub uncertain: bool,
}

/// What one Mod holds, for its card.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppearanceScope {
    #[serde(flatten)]
    pub scope: ResourceScope,
    pub content_types: Vec<ContentType>,
    /// Some files name no game bundle.
    pub unbound: bool,
    /// `voice`, `voice_cn`, `voice_en`, `voice_kr`, `topolect`, …
    pub languages: Vec<String>,
    pub forms: Vec<Form>,
    /// Sections of outfits with recordings of their own.
    pub voice_skins: Vec<String>,
    pub bundles: Vec<BundlePart>,
    pub needs_conversion: bool,
}

/// A resource to classify: a file's name, and its route in the game where it is known.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScopedResource<'a> {
    pub resource: &'a str,
    pub bundle: &'a str,
    pub aliases: &'a [String],
}

/// The category a subject is listed under.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SubjectCategory {
    Operators,
    Story,
    Cg,
    /// Name cards are listed apart from the interface on the category pages only.
    Namecards,
    Interface,
    Audio,
    #[default]
    Other,
}

/// One thing of the game a Mod replaces: a bundle, or `?` and a file's name when the bundle is
/// not known. Empty for a Mod nothing is known of.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Subject {
    pub key: String,
    pub category: SubjectCategory,
    /// Known once the story index was read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub story_ids: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portrait_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operator_id: Option<String>,
}

/// What can be done with a Mod that has no parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PackageMode {
    /// It holds the author's bundles and has to be converted.
    Convert,
    /// It can only be used as a whole.
    Whole,
    /// Nothing in it can be loaded.
    Preview,
}

/// A Mod whose subjects are asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubjectEntry {
    pub directory: PathBuf,
    /// The character is an operator, not a category's folder.
    pub has_operator: bool,
    pub character_name: String,
    pub mod_name: String,
    pub enabled: bool,
}

/// A Mod of the library as the category pages list it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LibraryMod {
    pub character_name: String,
    pub mod_name: String,
    pub enabled: bool,
    pub display_name: String,
    /// The package a version was cut from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_name: Option<String>,
    pub subjects: Vec<Subject>,
    pub bundles: Vec<BundlePart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_mode: Option<PackageMode>,
    /// The number of subjects when `package_mode` is set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_count: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanStats {
    pub reused: usize,
    pub scanned: usize,
    /// Kept results were used without looking at the files. Ask again to verify them.
    pub provisional: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ScanOptions<'a> {
    /// The library when `entries` is all of it: what is kept of other folders in it is dropped.
    pub library: Option<&'a Path>,
    /// Takes kept results without looking at the files.
    pub fast: bool,
}

fn normalize(name: &str) -> String {
    name.to_lowercase().replace(['@', '#'], "_")
}

/// Official outfits with the names their resources go by.
struct Outfits<'a>(Vec<(&'a str, Vec<String>)>);

impl<'a> Outfits<'a> {
    fn new(sections: &'a [AppearanceSection]) -> Self {
        pattern!(NAMED, r"char_[0-9]+_");
        let official = sections
            .iter()
            .filter(|section| section.kind == SectionKind::OfficialSkin || section.section_id.starts_with("skin:"));
        let outfits = official.map(|section| {
            let aliases = section.aliases.iter().filter(|alias| NAMED.is_match(alias)).map(|alias| normalize(alias));
            (section.section_id.as_str(), aliases.collect())
        });
        Self(outfits.collect())
    }

    /// The outfits a normalized name belongs to. With `token` their looks of a summon.
    fn matching(&self, name: &str, token: Option<&str>) -> Vec<&'a str> {
        pattern!(OPERATOR, r"^char_[0-9]+_[a-z0-9]+");
        let holds = |alias: &str| {
            // `…_1` is no part of `…_10`.
            name.find(alias).is_some_and(|at| !name[at + alias.len()..].starts_with(|next: char| next.is_ascii_digit()))
        };
        let wears = |alias: &String| match token {
            Some(token) => holds(&OPERATOR.replace(alias, token)),
            None => holds(alias),
        };
        self.0.iter().filter(|(_, aliases)| aliases.iter().any(wears)).map(|(section, _)| *section).collect()
    }

    /// The outfit of one resource, `base`, or [`SHARED_SECTION`].
    fn of(&self, resource: &ScopedResource<'_>) -> &'a str {
        pattern!(BASE_DYNAMIC, r"^arts/dynchars/char_[0-9]+_[a-z0-9]+_[12]\.ab$");
        pattern!(TOKEN, r"^(?:skinpack|chararts)/(token_[a-z0-9_]+)\.ab$");
        pattern!(TOKEN_REST, r"^(?:_[12])?(?:__atlas[0-9]+)?(?:__page[0-9]+)?\.(png|skel|atlas|json)$");
        pattern!(BUNDLE, r"\.(ab|bundle|unity3d)$");
        pattern!(CHARACTER, r"char_[0-9]+_[a-z0-9]+");
        pattern!(REST, r"^(?:_[12](?:b|\+)?)?(?:_start)?(?:__atlas[0-9]+)?(?:__page[0-9]+)?\.(png|skel|atlas|json)$");
        let bundle = normalize(resource.bundle);
        if bundle.starts_with("chararts/") || BASE_DYNAMIC.is_match(&bundle) {
            return BASE_APPEARANCE_SECTION_ID;
        }
        // A bound moving artwork belongs to one outfit. Its effects can keep the name of another.
        if bundle.starts_with("arts/dynchars/")
            && let [only] = self.matching(&bundle, None)[..]
        {
            return only;
        }
        // The prefabs that use a texture tell more than a name that only says the material.
        if !resource.aliases.is_empty() {
            let names = resource.aliases.iter().map(|alias| normalize(alias)).collect::<Vec<_>>().join(" ");
            match self.matching(&names, None)[..] {
                [] => {}
                [only] => return only,
                _ => return SHARED_SECTION,
            }
        }
        let name = normalize(resource.resource);
        let without_mask = |rest: &str| match rest.find("[alpha].") {
            Some(at) => format!("{}{}", &rest[..at], &rest[at + "[alpha]".len()..]),
            None => rest.to_owned(),
        };
        let token = TOKEN.captures(&bundle).map(|found| found[1].to_owned());
        let matches = self.matching(&name, token.as_deref());
        if let (Some(token), []) = (&token, &matches[..])
            && let Some(at) = name.find(token.as_str())
            && TOKEN_REST.is_match(&without_mask(&name[at + token.len()..]))
        {
            return BASE_APPEARANCE_SECTION_ID;
        }
        match matches[..] {
            [only] => return only,
            [] if !BUNDLE.is_match(&name) && !name.contains("__texture_") => {}
            _ => return SHARED_SECTION,
        }
        let Some(character) = CHARACTER.find(&name) else { return SHARED_SECTION };
        let own = REST.is_match(&without_mask(&name[character.end()..]));
        if own { BASE_APPEARANCE_SECTION_ID } else { SHARED_SECTION }
    }

    fn scope<'r>(&self, resources: impl IntoIterator<Item = ScopedResource<'r>>) -> ResourceScope {
        let affected: IndexSet<&str> = resources.into_iter().map(|resource| self.of(&resource)).collect();
        ResourceScope {
            section_id: if affected.len() == 1 { affected[0] } else { SHARED_SECTION }.to_owned(),
            uncertain: affected.contains(SHARED_SECTION),
            section_ids: affected.into_iter().map(str::to_owned).collect(),
        }
    }
}

/// The outfits resources belong to, by their names and routes.
pub fn classify_resources(resources: &[ScopedResource<'_>], sections: &[AppearanceSection]) -> ResourceScope {
    Outfits::new(sections).scope(resources.iter().copied())
}

/// A file with what it is in the game.
struct Resource {
    /// The binding's target, or the file's name.
    name: String,
    bundle: String,
    relative: String,
    extension: String,
    aliases: Vec<String>,
}

impl Resource {
    fn scoped(&self) -> ScopedResource<'_> {
        ScopedResource { resource: &self.name, bundle: &self.bundle, aliases: &self.aliases }
    }

    /// Something of the game rather than a note or a setting.
    fn is_content(&self) -> bool {
        files::is_bundle(&self.extension)
            || (files::is_resource(&self.extension) && !matches!(self.extension.as_str(), ".txt" | ".ini"))
    }
}

/// Names and bindings only: no file is opened but manifests.
fn read_resources(folder: &Path) -> Result<(Vec<Resource>, Listing)> {
    let walked = files::walk(folder, WalkOptions::names(), None)?;
    let read = files::read_bindings(folder, ReadOptions { listing: Some(&walked.listing), ..Default::default() })?;
    let resources = walked.files.into_iter().map(|file| {
        let (bundle, target, aliases) = match read.bindings.get(&file.path) {
            Some(own) => (own.bundle.clone(), own.target.clone(), own.appearance_aliases.clone()),
            None => match loose_binding(&file.name) {
                Some(own) => (own.bundle, own.target, Vec::new()),
                None => Default::default(),
            },
        };
        let name = if target.is_empty() { file.name } else { target };
        Resource { name, bundle, relative: file.relative, extension: file.extension, aliases }
    });
    Ok((resources.collect(), walked.listing))
}

fn contents(resources: &[Resource]) -> Vec<ContentResource<'_>> {
    resources
        .iter()
        .map(|Resource { name, bundle, relative, aliases, .. }| ContentResource {
            resource: name,
            bundle,
            relative,
            aliases,
        })
        .collect()
}

fn parts(resources: &[Resource], enabled: bool) -> Vec<BundlePart> {
    let loadable: Vec<_> = resources
        .iter()
        .map(|own| Loadable {
            bundle: &own.bundle,
            target: &own.name,
            extension: &own.extension,
            appearance_aliases: &own.aliases,
        })
        .collect();
    describe_bundles(&loadable, enabled)
}

fn inspect(folder: &Path, outfits: &Outfits<'_>) -> Result<(AppearanceScope, Listing)> {
    pattern!(VOICE, r"(?:^|/)(voice(?:_[a-z]+)?)/");
    pattern!(CASTER, r"(?:char|avg)_002_amiya(?:[_.@]|$)");
    pattern!(WARRIOR, r"(?:char|avg)_1001_amiya2(?:[_.@]|$)");
    pattern!(MEDIC, r"(?:char|avg)_1037_amiya3(?:[_.@]|$)");
    let (resources, listing) = read_resources(folder)?;
    let content_types = classify_content_types(&contents(&resources), |own| {
        let own = ScopedResource { resource: own.resource, bundle: own.bundle, aliases: own.aliases };
        outfits.of(&own).to_owned()
    });
    let named: Vec<&Resource> = resources.iter().filter(|own| own.is_content()).collect();
    let (mut languages, mut forms, mut voice_skins) = (IndexSet::new(), IndexSet::new(), IndexSet::new());
    for own in &named {
        let identity = if own.bundle.is_empty() { &own.relative } else { &own.bundle };
        let identity = identity.replace('\\', "/").to_lowercase();
        if let Some(voice) = VOICE.captures(&identity) {
            languages.insert(if identity.contains("topolect") { "topolect".to_owned() } else { voice[1].to_owned() });
            voice_skins.extend(outfits.matching(&normalize(&identity), None));
        }
        let subject = format!("{identity}/{}", own.name.to_lowercase());
        for (pattern, form) in [(&*CASTER, Form::Caster), (&*WARRIOR, Form::Warrior), (&*MEDIC, Form::Medic)] {
            if pattern.is_match(&subject) {
                forms.insert(form);
            }
        }
    }
    let enabled = !files::is_disabled(&files::file_name(folder));
    let scope = AppearanceScope {
        scope: outfits.scope(named.iter().map(|own| own.scoped())),
        content_types,
        unbound: named.iter().any(|own| own.bundle.is_empty()),
        languages: languages.into_iter().collect(),
        forms: forms.into_iter().collect(),
        voice_skins: voice_skins.into_iter().map(str::to_owned).collect(),
        bundles: parts(&resources, enabled),
        needs_conversion: named.iter().any(|own| files::is_bundle(&own.extension))
            || !named.iter().any(|own| is_loadable(&own.extension)),
    };
    Ok((scope, listing))
}

/// What each folder holds, in their order. Kept until something in a folder changes.
pub fn inspect_appearances(folders: &[PathBuf], sections: &[AppearanceSection]) -> Result<Vec<AppearanceScope>> {
    let variant: Vec<_> = sections.iter().map(|section| (&section.section_id, section.kind, &section.aliases)).collect();
    let variant = js::stringify(&variant);
    let request = |folder: &PathBuf| Request { directory: folder.clone(), variant: variant.clone() };
    let requests: Vec<_> = folders.iter().map(request).collect();
    let outfits = Outfits::new(sections);
    let scan = |at: usize| inspect(&folders[at], &outfits);
    library_cache::batch(Lane::Detail, ScanOptions::default(), &requests, scan, |_| true).results.into_iter().collect()
}

/// What is kept of a Mod of the library.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Row {
    subjects: Vec<Subject>,
    bundles: Vec<BundlePart>,
    /// The bundles an enabled Mod replaces, when every file names its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    routes: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    package_mode: Option<PackageMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subject_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    package_name: Option<String>,
}

fn unknown_subject() -> Subject {
    Subject { category: SubjectCategory::Other, ..Default::default() }
}

fn read_row(entry: &SubjectEntry) -> Result<(Row, Listing)> {
    let (resources, listing) = read_resources(&entry.directory)?;
    let mut subjects = classify_subjects(&contents(&resources), entry.has_operator);
    if subjects.is_empty() {
        subjects.push(unknown_subject());
    }
    let count = subjects.len();
    subjects.retain(|subject| subject.category != SubjectCategory::Operators);
    let mut row = Row { subjects, ..Default::default() };
    if entry.enabled && !resources.is_empty() && resources.iter().all(|own| !own.bundle.is_empty()) {
        let bundles: IndexSet<&String> = resources.iter().map(|own| &own.bundle).collect();
        row.routes = Some(bundles.into_iter().cloned().collect());
    }
    if row.subjects.is_empty() {
        return Ok((row, listing));
    }
    row.bundles = parts(&resources, entry.enabled);
    if row.bundles.is_empty() {
        row.subject_count = Some(count);
        row.package_mode = Some(if resources.iter().any(|own| files::is_bundle(&own.extension)) {
            PackageMode::Convert
        } else if resources.iter().any(|own| is_loadable(&own.extension)) {
            PackageMode::Whole
        } else {
            PackageMode::Preview
        });
    }
    let metadata = read_mod_metadata(&entry.directory);
    let title = metadata.display_name();
    row.display_name = Some(if title.trim().is_empty() { version_label(&entry.mod_name) } else { title }.to_owned());
    let split: Option<Value> = store::json(&store::owner(&entry.directory), "arknights-split");
    row.package_name = split.and_then(|split| split["source"].as_str().map(str::to_owned));
    Ok((row, listing))
}

type Routes = HashMap<PathBuf, HashSet<String>>;

/// The bundles each enabled Mod replaces, as of the last scan. What earlier scans left is enough
/// before the first one: an operator can be opened while the library is still being read.
fn routes() -> &'static RwLock<Routes> {
    static ROUTES: LazyLock<RwLock<Routes>> = LazyLock::new(|| {
        let kept = library_cache::routes().into_iter();
        RwLock::new(kept.map(|(folder, bundles)| (folder, bundles.into_iter().collect())).collect())
    });
    &ROUTES
}

/// The subjects of every Mod that has any besides an operator's own.
pub fn inspect_library_subjects(entries: &[SubjectEntry], options: ScanOptions<'_>) -> Result<(Vec<LibraryMod>, ScanStats)> {
    let request = |entry: &SubjectEntry| Request {
        directory: entry.directory.clone(),
        variant: js::stringify(&(entry.has_operator, entry.enabled)),
    };
    let requests: Vec<_> = entries.iter().map(request).collect();
    // Rows kept by older managers lack the parts of what they could not place.
    let usable = |row: &Row| row.subjects.is_empty() || !row.bundles.is_empty() || row.package_mode.is_some();
    let batch = library_cache::batch(Lane::Library, options, &requests, |at| read_row(&entries[at]), usable);
    let mut known = routes().write().unwrap_or_else(PoisonError::into_inner);
    if options.library.is_some() {
        known.clear();
    }
    let mut mods = Vec::new();
    for (entry, row) in entries.iter().zip(batch.results) {
        known.remove(&entry.directory);
        let row = match row {
            Ok(row) => row,
            // A Mod with a broken manifest is still listed. One that is gone is not.
            Err(_) if entry.directory.exists() => Row { subjects: vec![unknown_subject()], ..Default::default() },
            Err(_) => continue,
        };
        if let Some(bundles) = row.routes {
            known.insert(entry.directory.clone(), bundles.into_iter().collect());
        }
        if !row.subjects.is_empty() {
            mods.push(LibraryMod {
                character_name: entry.character_name.clone(),
                mod_name: entry.mod_name.clone(),
                enabled: entry.enabled,
                display_name: row.display_name.unwrap_or_default(),
                package_name: row.package_name,
                subjects: row.subjects,
                bundles: row.bundles,
                package_mode: row.package_mode,
                subject_count: row.subject_count,
            });
        }
    }
    Ok((mods, batch.stats))
}

/// Whether a Mod may hold one of these bundles. False only when the last scan says it does not,
/// so it narrows what is shown and never what is deployed.
pub fn may_hold(folder: &Path, bundles: &HashSet<String>) -> bool {
    let known = routes().read().unwrap_or_else(PoisonError::into_inner);
    known.get(folder).is_none_or(|own| !own.is_disjoint(bundles))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(id: &str, alias: &str) -> AppearanceSection {
        AppearanceSection {
            section_id: format!("skin:{id}"),
            kind: SectionKind::OfficialSkin,
            aliases: vec![alias.to_owned()],
            ..Default::default()
        }
    }

    fn scope(resources: &[(&str, &str)]) -> ResourceScope {
        let sections =
            [section("snow", "char_377_gdglow@snow#1"), section("ten", "char_377_gdglow_snow#10"), section("sea", "char_377_gdglow_sea#3")];
        let resources: Vec<_> =
            resources.iter().map(|(resource, bundle)| ScopedResource { resource, bundle, aliases: &[] }).collect();
        classify_resources(&resources, &sections)
    }

    #[test]
    fn resources_follow_their_outfit_and_numbers_are_read_whole() {
        assert_eq!(scope(&[("illust_char_377_gdglow_snow#1.png", "")]).section_id, "skin:snow");
        assert_eq!(scope(&[("front_char_377_gdglow_snow#10.skel", "")]).section_id, "skin:ten");
        assert_eq!(scope(&[("build_char_377_gdglow.png", ""), ("char_377_gdglow_2b.png", "")]).section_id, "base");
        let both = scope(&[("build_char_377_gdglow.png", ""), ("illust_char_377_gdglow_sea#3.png", "")]);
        assert_eq!((both.section_id.as_str(), both.section_ids.len(), both.uncertain), (SHARED_SECTION, 2, false));
        assert!(scope(&[("cover.png", "")]).uncertain);
    }

    #[test]
    fn a_bundle_says_more_than_the_names_of_its_textures() {
        let effect = "char_377_gdglow_sea#3__texture_glow.png";
        assert_eq!(scope(&[(effect, "arts/dynchars/char_377_gdglow_snow#1.ab")]).section_id, "skin:snow");
        assert_eq!(scope(&[(effect, "chararts/char_377_gdglow.ab")]).section_id, "base");
        // A summon's looks end like the outfits of its operator.
        let summon = "skinpack/token_10009_gdglow_orb.ab";
        assert_eq!(scope(&[("token_10009_gdglow_orb_sea#3.png", summon)]).section_id, "skin:sea");
        assert_eq!(scope(&[("token_10009_gdglow_orb[alpha].png", summon)]).section_id, "base");
    }
}
