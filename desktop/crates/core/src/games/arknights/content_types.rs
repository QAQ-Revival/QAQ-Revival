//! What kinds of content a Mod has, from the names and bundles of its resources.

use std::{
    collections::{BTreeSet, HashSet},
    sync::LazyLock,
};

use regex::Regex;

use super::appearance::{ContentType, Subject, SubjectCategory};

macro_rules! matches_pattern {
    ($text:expr, $pattern:literal) => {{
        static PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).expect("a valid pattern"));
        PATTERN.is_match($text)
    }};
}

/// One resource of a Mod: its target or file name, its bundle if known, and its place.
#[derive(Clone, Copy, Debug, Default)]
pub struct ContentResource<'a> {
    pub resource: &'a str,
    pub bundle: &'a str,
    pub relative: &'a str,
    pub aliases: &'a [String],
}

struct Record {
    /// In lower case with slashes.
    bundle: String,
    name: String,
    /// The bundle, or the file's place in the Mod.
    location: String,
    group: String,
    stem: String,
}

impl Record {
    fn new(resource: &ContentResource<'_>) -> Self {
        let clean = |value: &str| value.replace('\\', "/").to_lowercase();
        let bundle = clean(resource.bundle);
        let relative = clean(if resource.relative.is_empty() { resource.resource } else { resource.relative });
        let full = clean(resource.resource);
        let name = full.rsplit('/').next().unwrap_or_default().to_owned();
        let folder = relative.rsplit_once('/').map_or(".", |(folder, _)| folder);
        Self {
            group: if bundle.is_empty() { folder.to_owned() } else { bundle.clone() },
            location: if bundle.is_empty() { relative.clone() } else { bundle.clone() },
            stem: stem(&name),
            bundle,
            name,
        }
    }
}

/// A resource's name without its kind, its mask and its page.
fn stem(name: &str) -> String {
    static KIND: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\.(?:png|skel|atlas|json)(?:\.txt)?$").expect("a valid pattern"));
    static MASK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[alph[ae]\]$|_alpha$").expect("a valid pattern"));
    static PAGE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"__(?:page|atlas)[0-9]+$").expect("a valid pattern"));
    let name = KIND.replace(name, "");
    let name = MASK.replace(&name, "");
    PAGE.replace(&name, "").into_owned()
}

/// Whether an outfit's own texture of a chibi, `<id>__texture_<id>[_<outfit>#<n>].png`.
fn is_chibi_sheet(name: &str) -> bool {
    let Some((owner, rest)) = name.split_once("__texture_") else { return false };
    matches_pattern!(owner, r"^char_[0-9]+_[a-z0-9]+$")
        && rest
            .strip_prefix(owner)
            .is_some_and(|rest| matches_pattern!(rest, r"^(?:[_@][a-z0-9]+[#_][0-9]+)?\.png$"))
}

#[derive(Clone, Copy)]
enum Look {
    Illustration,
    Chibi,
}

/// The kind of one resource, nothing for notes and settings.
fn classify(record: &Record, models: &HashSet<String>, look: impl Fn(Look) -> ContentType) -> Option<ContentType> {
    use ContentType::*;
    let Record { bundle, name, location, group, stem } = record;
    let bound = !bundle.is_empty();
    let texture = name.rsplit("__texture_").next().unwrap_or_default();
    let model = matches_pattern!(name, r"^(?:(?:sp_|entry_)?dyn_|illust_|front_|back_|build_)");
    if matches_pattern!(name, r"\.(?:ini|json|txt)$") && !bound && !model {
        return None;
    }
    // Where a bundle lies takes precedence over the names of single textures.
    if matches_pattern!(location, r"(?:^|/)avg/characters/") {
        return Some(StoryPortrait);
    }
    if matches_pattern!(location, r"(?:^|/)avg/(?:bg|backgrounds)/") {
        return Some(Background);
    }
    if matches_pattern!(location, r"(?:^|/)avg/(?:imgs|images)/") {
        return Some(if texture.starts_with("bg_") { Background } else { Cg });
    }
    if matches_pattern!(name, r"\.(?:mp4|webm|usm|avi)$") {
        return Some(Video);
    }
    if matches_pattern!(name, r"\.(?:wav|ogg|mp3|flac)$")
        || matches_pattern!(location, r"(?:^|/)(?:audio|voice(?:_[a-z]+)?|music|bgm)/")
    {
        let music = matches_pattern!(location, r"(?:^|/)(?:music|bgm)(?:/|[_.])");
        return Some(if music || matches_pattern!(name, r"^(?:music|bgm)_") {
            Music
        } else if matches_pattern!(location, r"(?:^|/)voice(?:_[a-z]+)?/") {
            Voice
        } else if matches_pattern!(location, r"(?:^|/)audio/") || matches_pattern!(name, r"^(?:sfx|se|sound)_") {
            Sound
        } else {
            Voice
        });
    }
    // Text belongs to a model only when it names one or is bound to a game bundle.
    if !matches_pattern!(name, r"\.(?:png|skel|atlas|ab|bundle|unity3d)$")
        && !(matches_pattern!(name, r"\.(?:json|txt)$") && (bound || model))
    {
        return None;
    }
    // A portrait's effect and background textures are part of that portrait.
    if matches_pattern!(location, r"(?:^|/)arts/dynchars/effect") {
        return Some(Effect);
    }
    if matches_pattern!(name, r"^(?:(?:sp_|entry_)?dyn_(?:illust|portrait|entrance)_)")
        || matches_pattern!(location, r"(?:^|/)arts/dynchars/")
    {
        return Some(Dynamic);
    }
    if matches_pattern!(name, r"^avg_(?:npc_[0-9]+(?:_|\.|$)|(?:char_)?[0-9]+_[a-z][a-z0-9]*_)") {
        return Some(StoryPortrait);
    }
    if matches_pattern!(location, r"(?:^|/)arts/charavatars/") || name.starts_with("charavatars_") {
        return Some(Avatar);
    }
    if matches_pattern!(location, r"(?:^|/)arts/charportraits/") || name.starts_with("charportraits_") {
        return Some(Portrait);
    }
    if matches_pattern!(location, r"(?:^|/)arts/ui/namecardskin/") {
        return Some(Namecard);
    }
    if matches_pattern!(location, r"(?:^|/)(?:arts/ui|ui|activity|spritepack)/") {
        return Some(Ui);
    }
    if matches_pattern!(location, r"(?:^|/)(?:arts|battle)/maps/") {
        return Some(Map);
    }
    if matches_pattern!(location, r"(?:^|/)(?:avg/effects|battle/prefabs/effects|refs/fx)/")
        || matches_pattern!(name, r"^(?:fx_|effect_)")
    {
        return Some(Effect);
    }
    if matches_pattern!(location, r"(?:^|/)battle/prefabs/enemies/")
        || matches_pattern!(name, r"^(?:(?:front|back)_)?enemy_")
    {
        return Some(Enemy);
    }
    if matches_pattern!(name, r"^(?:(?:front|back|build)_)?token_") || location.ends_with("/[uc]tokens.ab") {
        return Some(Summon);
    }
    if matches_pattern!(name, r"^(?:(?:front|back|build)_)?trap_") {
        return Some(BattleObject);
    }
    if matches_pattern!(name, r"^(?:bg|background)_") {
        return Some(Background);
    }
    if matches_pattern!(name, r"^(?:cg_|avg_[0-9]+_[0-9]+)") {
        return Some(Cg);
    }
    if name.ends_with(".ab") {
        if matches_pattern!(location, r"(?:^|/)chararts/") {
            return Some(BaseIllustration);
        }
        if matches_pattern!(location, r"(?:^|/)skinpack/") {
            return Some(SkinIllustration);
        }
    }
    if matches_pattern!(location, r"(?:^|/)(?:charpack|npcpack)/") {
        return Some(Chibi);
    }
    if is_chibi_sheet(name) && (location.starts_with("chararts/") || location.starts_with("skinpack/")) {
        return Some(look(Look::Chibi));
    }
    if matches_pattern!(name, r"^(?:front|back|build)_char_") {
        return Some(look(Look::Chibi));
    }
    if matches_pattern!(name, r"^(?:sp_)?illust_char_") {
        return Some(look(Look::Illustration));
    }
    if matches_pattern!(name, r"^char_[0-9]+_[a-z0-9]+")
        && !name.contains("__texture_")
        && matches_pattern!(name, r"\.(?:png|skel|atlas|json)(?:\.txt)?$")
    {
        let model = models.contains(&format!("{group}/{stem}"));
        return Some(look(if model { Look::Chibi } else { Look::Illustration }));
    }
    Some(Other)
}

fn classify_all(
    resources: &[ContentResource<'_>],
    appearance: impl Fn(&ContentResource<'_>) -> String,
) -> Vec<(Record, Option<ContentType>)> {
    let records: Vec<_> = resources.iter().map(Record::new).collect();
    let models: HashSet<_> = records
        .iter()
        .filter(|record| matches_pattern!(&record.name, r"\.(?:skel|atlas)(?:\.txt)?$"))
        .map(|record| format!("{}/{}", record.group, record.stem))
        .collect();
    let kinds: Vec<_> = records
        .iter()
        .zip(resources)
        .map(|(record, resource)| {
            classify(record, &models, |look| {
                let scope = appearance(resource);
                let outfit = scope.starts_with("skin:")
                    || matches_pattern!(
                        &record.name,
                        r"(?:char_[0-9]+_[a-z0-9]+|token_[0-9]+_[a-z0-9_]+)_[a-z][a-z0-9]*[#@_][0-9]+"
                    );
                match (look, scope == "base", outfit) {
                    (Look::Illustration, true, _) => ContentType::BaseIllustration,
                    (Look::Illustration, _, true) => ContentType::SkinIllustration,
                    (Look::Illustration, ..) => ContentType::Illustration,
                    (Look::Chibi, true, _) => ContentType::BaseChibi,
                    (Look::Chibi, _, true) => ContentType::SkinChibi,
                    (Look::Chibi, ..) => ContentType::Chibi,
                }
            })
        })
        .collect();
    records.into_iter().zip(kinds).collect()
}

/// The kinds a Mod has, in the order they are listed. `appearance` gives the section id of one
/// resource, `base` or `skin:…` when it is one outfit's.
pub fn classify_content_types(
    resources: &[ContentResource<'_>],
    appearance: impl Fn(&ContentResource<'_>) -> String,
) -> Vec<ContentType> {
    let mut groups: Vec<(String, BTreeSet<ContentType>)> = Vec::new();
    let mut unknown_file = false;
    for (record, kind) in classify_all(resources, appearance) {
        let Some(kind) = kind else { continue };
        if kind == ContentType::Other
            && record.bundle.is_empty()
            && !matches_pattern!(&record.name, r"__(?:texture|page|atlas)")
        {
            unknown_file = true;
        }
        match groups.iter_mut().find(|(group, _)| *group == record.group) {
            Some((_, kinds)) => {
                kinds.insert(kind);
            }
            None => groups.push((record.group, BTreeSet::from([kind]))),
        }
    }
    let mut found = BTreeSet::new();
    for (_, mut kinds) in groups {
        // Generic material textures in a classified bundle support its named resources.
        if kinds.len() > 1 {
            kinds.remove(&ContentType::Other);
        }
        found.extend(kinds);
    }
    if unknown_file {
        found.insert(ContentType::Other);
    }
    found.into_iter().collect()
}

/// The bundle a resource is of. An unconverted bundle says it by the folders it was packed in.
fn logical_bundle(record: &Record) -> String {
    static KNOWN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:^|/)((?:avg|arts|chararts|skinpack|charpack|npcpack|audio|ui|spritepack|activity|battle|refs)/.+)$")
            .expect("a valid pattern")
    });
    static CONTENT_MARK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\.[a-f0-9]{6}\.ab$").expect("a valid pattern"));
    let bundle = if record.bundle.is_empty() && matches_pattern!(&record.name, r"\.(?:ab|bundle|unity3d)$") {
        KNOWN.captures(&record.location).map_or(record.name.as_str(), |found| found.get(1).map_or("", |at| at.as_str()))
    } else {
        &record.bundle
    };
    CONTENT_MARK.replace(bundle, ".ab").into_owned()
}

fn subject_category(bundle: &str, kind: ContentType) -> SubjectCategory {
    use ContentType::*;
    if bundle.starts_with("avg/characters/") {
        return SubjectCategory::Story;
    }
    if matches_pattern!(bundle, r"^avg/(?:imgs|images|bg|backgrounds)/") {
        return SubjectCategory::Cg;
    }
    if bundle.starts_with("arts/dynchars/effect") {
        return SubjectCategory::Other;
    }
    if matches_pattern!(bundle, r"^(?:chararts|skinpack|arts/dynchars)/|^char_[0-9]+_[a-z0-9]+(?:_[^/]*)?\.ab$") {
        return SubjectCategory::Operators;
    }
    if bundle.starts_with("audio/") {
        return if bundle.contains("/voice") { SubjectCategory::Operators } else { SubjectCategory::Audio };
    }
    if matches_pattern!(bundle, r"^(?:arts/(?:ui|charavatars|charportraits)|ui|spritepack|activity)/") {
        return SubjectCategory::Interface;
    }
    if matches_pattern!(bundle, r"^(?:avg|charpack|npcpack|battle|refs)/") {
        return SubjectCategory::Other;
    }
    match kind {
        StoryPortrait => SubjectCategory::Story,
        Cg | Background => SubjectCategory::Cg,
        Music | Sound => SubjectCategory::Audio,
        Ui | Namecard | Avatar | Portrait => SubjectCategory::Interface,
        BaseIllustration | SkinIllustration | Illustration | Dynamic | Voice | Chibi => SubjectCategory::Operators,
        _ => SubjectCategory::Other,
    }
}

/// The things a Mod changes: a subject is a game bundle, or a loose file without one. Several
/// resources can belong to one subject.
pub fn classify_subjects(resources: &[ContentResource<'_>], has_operator: bool) -> Vec<Subject> {
    let mut seen = HashSet::new();
    let mut subjects = Vec::new();
    for (record, kind) in classify_all(resources, |_| String::new()) {
        let Some(kind) = kind else { continue };
        let bundle = logical_bundle(&record);
        let key = if bundle.is_empty() { format!("?{}", record.name) } else { bundle.clone() };
        if !seen.insert(key.clone()) {
            continue;
        }
        let category = match subject_category(&bundle, kind) {
            SubjectCategory::Operators if !has_operator => SubjectCategory::Other,
            category => category,
        };
        subjects.push(Subject { key, category, ..Subject::default() });
    }
    subjects
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resource<'a>(bundle: &'a str, resource: &'a str) -> ContentResource<'a> {
        ContentResource { bundle, resource, ..ContentResource::default() }
    }

    #[test]
    fn where_a_bundle_lies_counts_before_the_names_of_its_textures() {
        use ContentType::*;
        for (bundle, name, kind, category) in [
            ("avg/characters/avg_npc_083_1.ab", "bg_cloud.png", StoryPortrait, SubjectCategory::Story),
            ("", "avg_npc_083.png", StoryPortrait, SubjectCategory::Story),
            ("avg/imgs/event.ab", "avg_npc_083.png", Cg, SubjectCategory::Cg),
            ("avg/images/event.ab", "event__texture_bg_sky.png", Background, SubjectCategory::Cg),
            ("avg/backgrounds/scene.ab", "texture.png", Background, SubjectCategory::Cg),
            ("audio/sound_beta_2/bgm/scene.ab", "track.wav", Music, SubjectCategory::Audio),
            ("audio/sound_beta_2/player/scene.ab", "effect.wav", Sound, SubjectCategory::Audio),
            ("arts/ui/homebackground/home.ab", "bg_sky.png", Ui, SubjectCategory::Interface),
            ("arts/charavatars/avatar.ab", "avatar.png", Avatar, SubjectCategory::Interface),
            ("arts/dynchars/effect_1.ab", "fx.png", Effect, SubjectCategory::Other),
            ("battle/prefabs/enemies/boss.ab", "enemy_boss.png", Enemy, SubjectCategory::Other),
        ] {
            let resources = [resource(bundle, name)];
            assert_eq!(classify_content_types(&resources, |_| String::new()), [kind], "{bundle} {name}");
            assert_eq!(classify_subjects(&resources, true)[0].category, category, "{bundle} {name}");
        }
        for bundle in ["chararts/char_002_amiya.ab", "audio/sound_beta_2/voice_cn/char_002_amiya.ab"] {
            let resources = [resource(bundle, "image.png")];
            assert_eq!(classify_subjects(&resources, true)[0].category, SubjectCategory::Operators);
            assert_eq!(classify_subjects(&resources, false)[0].category, SubjectCategory::Other);
        }
    }

    #[test]
    fn an_unconverted_bundle_is_the_file_its_folders_name() {
        let packed = r"copy\AVG\Characters\avg_npc_083_1.FB6D92.ab";
        let raw = [
            ContentResource { relative: packed, ..resource("", "avg_npc_083_1.FB6D92.ab") },
            ContentResource { relative: "arts/ui/home.ab", ..resource("", "home.ab") },
            resource("", "mod.ini"),
        ];
        let found: Vec<_> = classify_subjects(&raw, false).into_iter().map(|it| (it.key, it.category)).collect();
        let expected = [
            ("avg/characters/avg_npc_083_1.ab", SubjectCategory::Story),
            ("arts/ui/home.ab", SubjectCategory::Interface),
        ];
        assert_eq!(found, expected.map(|(key, category)| (key.to_owned(), category)));
    }
}
