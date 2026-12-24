//! The kinds of thing whose every object is one bundle of the game, and what the game calls each
//! of them. A page can list all of them whether or not a Mod holds one.

use indexmap::IndexMap;
use regex::Regex;

use crate::games::arknights::{
    appearance::SubjectCategory,
    library::Category,
    story_index::{GameNames, StoryRef},
};

macro_rules! pattern {
    ($text:literal) => {{
        static PATTERN: ::std::sync::LazyLock<::regex::Regex> =
            ::std::sync::LazyLock::new(|| ::regex::Regex::new($text).expect("a valid pattern"));
        &*PATTERN
    }};
}
pub(super) use pattern;

/// A tab of the library.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tab {
    #[default]
    All,
    Operators,
    Story,
    Namecards,
    Interface,
    Audio,
    Other,
}

impl Tab {
    /// Every one is offered, with or without Mods: an empty one shows what is still to be made.
    pub const EVERY: [Self; 7] =
        [Self::All, Self::Operators, Self::Story, Self::Namecards, Self::Interface, Self::Audio, Self::Other];
    /// Those whose things are listed one by one.
    pub const ITEMS: [Self; 4] = [Self::Namecards, Self::Interface, Self::Audio, Self::Other];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Operators => "operators",
            Self::Story => "story",
            Self::Namecards => "namecards",
            Self::Interface => "interface",
            Self::Audio => "audio",
            Self::Other => "other",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::EVERY.into_iter().find(|tab| tab.as_str() == text)
    }

    pub fn name(self) -> String {
        t!(&format!("arknights.categories.{}", self.as_str()))
    }

    /// The tab of what lies in a folder of the library: an operator's, or that of a category.
    pub fn of_folder(name: &str) -> Self {
        match Category::of_folder(name) {
            None | Some(Category::Operators) => Self::Operators,
            Some(Category::Npcs | Category::Albums | Category::Pictures) => Self::Story,
            Some(Category::Namecards) => Self::Namecards,
            Some(Category::Interface) => Self::Interface,
            Some(Category::Audio) => Self::Audio,
            Some(Category::Other) => Self::Other,
        }
    }

    pub fn has_items(self) -> bool {
        Self::ITEMS.contains(&self)
    }
}

/// A kind of thing within its tab, in the order kinds are listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    Namecards,
    Themes,
    HomeBackgrounds,
    PortraitsUi,
    Ui,
    Music,
    StorySounds,
    OperatorSounds,
    EnemySounds,
    ActivitySounds,
    GeneralSounds,
    Voice,
    Summons,
    Devices,
    Enemies,
    Characters,
    Battle,
    Effects,
    EnemyEffects,
    StageProps,
    Maps,
    MainScenes,
    EventScenes,
    RogueScenes,
    MemoryScenes,
    SandboxScenes,
    Lighting,
    Furniture,
    BaseRooms,
    Shop,
    Events,
    StoryEffects,
    StoryAssets,
    Loading,
    Guide,
    Items,
    Icons,
    Sprites,
    Shaders,
    Common,
    Misc,
}

impl Section {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Namecards => "namecards",
            Self::Themes => "themes",
            Self::HomeBackgrounds => "homeBackgrounds",
            Self::PortraitsUi => "portraitsUI",
            Self::Ui => "ui",
            Self::Music => "music",
            Self::StorySounds => "storySounds",
            Self::OperatorSounds => "operatorSounds",
            Self::EnemySounds => "enemySounds",
            Self::ActivitySounds => "activitySounds",
            Self::GeneralSounds => "generalSounds",
            Self::Voice => "voice",
            Self::Summons => "summons",
            Self::Devices => "devices",
            Self::Enemies => "enemies",
            Self::Characters => "characters",
            Self::Battle => "battle",
            Self::Effects => "effects",
            Self::EnemyEffects => "enemyEffects",
            Self::StageProps => "stageProps",
            Self::Maps => "maps",
            Self::MainScenes => "mainScenes",
            Self::EventScenes => "eventScenes",
            Self::RogueScenes => "rogueScenes",
            Self::MemoryScenes => "memoryScenes",
            Self::SandboxScenes => "sandboxScenes",
            Self::Lighting => "lighting",
            Self::Furniture => "furniture",
            Self::BaseRooms => "baseRooms",
            Self::Shop => "shop",
            Self::Events => "events",
            Self::StoryEffects => "storyEffects",
            Self::StoryAssets => "storyAssets",
            Self::Loading => "loading",
            Self::Guide => "guide",
            Self::Items => "items",
            Self::Icons => "icons",
            Self::Sprites => "sprites",
            Self::Shaders => "shaders",
            Self::Common => "common",
            Self::Misc => "misc",
        }
    }

    pub fn name(self) -> String {
        let sound = matches!(
            self,
            Self::StorySounds | Self::OperatorSounds | Self::EnemySounds | Self::ActivitySounds | Self::GeneralSounds
        );
        let group = if sound { "parts.sections" } else { "categories.groups" };
        t!(&format!("arknights.{group}.{}", self.as_str()))
    }

    /// Whether its things are pictures that are shown as tiles, like operators.
    pub fn has_tiles(self) -> bool {
        matches!(self, Self::Namecards | Self::Summons)
    }
}

fn is_name_card(key: &str) -> bool {
    pattern!(r"^arts/ui/namecardskin/(?:\[uc\])?nc_[^/]+\.ab$").is_match(key)
}
fn is_theme(key: &str) -> bool {
    pattern!(r"^arts/ui/hometheme/(?:\[uc\])?tm_[^/]+\.ab$").is_match(key)
}
fn is_home_background(key: &str) -> bool {
    pattern!(r"^arts/ui/homebackground/wrapper/[^/]+\.ab$").is_match(key)
}

const MUSIC: &str = "audio/sound_beta_2/music/";

/// Which kind a sound is of, by where the game keeps it.
fn sound_kind(key: &str) -> Section {
    if key.contains("/avg_se_") {
        Section::StorySounds
    } else if key.contains("/enmy_") || key.contains("/enemy/") {
        Section::EnemySounds
    } else if key.contains("/player/") {
        Section::OperatorSounds
    } else if key.starts_with("audio/custom_se/") {
        Section::ActivitySounds
    } else {
        Section::GeneralSounds
    }
}

fn scene_section(key: &str, scene: &str) -> Section {
    if key.ends_with("/lightingdata.ab") || key.contains("/lightingsettings") {
        Section::Lighting
    } else if scene.starts_with("activities/") {
        Section::EventScenes
    } else if scene.starts_with("obt/roguelike/") {
        Section::RogueScenes
    } else if scene.starts_with("obt/memory/") {
        Section::MemoryScenes
    } else if scene.starts_with("obt/sandbox/") {
        Section::SandboxScenes
    } else {
        Section::MainScenes
    }
}

fn other_section(key: &str) -> Section {
    // A summon's or a device's pack decides before the folder it lies in.
    let things: [(&Regex, Section); 4] = [
        (pattern!(r"^(?:chararts|skinpack)/(?:\[uc\])?token_|/\[uc\]tokens\.ab$"), Section::Summons),
        (pattern!(r"(?:^|/)(?:\[uc\])?trap_|/trap/"), Section::Devices),
        (pattern!(r"^pkgrps/btl_pfb_fx_enemy"), Section::EnemyEffects),
        (pattern!(r"^battle/(?:enm_pfb|prefabs/enemies)|/enemy_[0-9]"), Section::Enemies),
    ];
    if let Some((_, section)) = things.into_iter().find(|(rule, _)| rule.is_match(key)) {
        return section;
    }
    if let Some(scene) = key.strip_prefix("scenes/") {
        return scene_section(key, scene);
    }
    let places: [(&Regex, Section); 19] = [
        (pattern!(r"^(?:building/diy|arts/shop/furngroup)/|^spritepack/fur_"), Section::Furniture),
        (pattern!(r"^(?:arts/)?building/"), Section::BaseRooms),
        (pattern!(r"^arts/(?:shop|.*gacha)"), Section::Shop),
        (pattern!(r"^arts/maps/|maptestassets"), Section::Maps),
        (pattern!(r"^arts/rglktopic\.ab$"), Section::RogueScenes),
        (pattern!(r"^(?:activity|retro|arkvent|akvt|crisisv2longterm)/"), Section::Events),
        (pattern!(r"^avg/(?:effects|fx)/"), Section::StoryEffects),
        (pattern!(r"^(?:arts/)?avg/|^cutin/"), Section::StoryAssets),
        (pattern!(r"^arts/loading"), Section::Loading),
        (pattern!(r"^arts/guidebook"), Section::Guide),
        (pattern!(r"^arts/(?:items/|ui_item_icons_)"), Section::Items),
        (
            pattern!(r"^arts/(?:camplogo|enemies|skills|teamicon|dynavatars|misc)/|^arts/(?:dynavatars_|.*_hub\.ab)"),
            Section::Icons,
        ),
        (pattern!(r"^battle/prefabs/levelprefabs/"), Section::StageProps),
        (pattern!(r"^pkgrps/.*fx_|/(?:effects?|fx)[_/.]"), Section::Effects),
        (pattern!(r"^(?:chararts|skinpack|charpack|npcpack|arts/dynchars)/"), Section::Characters),
        (pattern!(r"^(?:battle|pkgrps)/"), Section::Battle),
        (pattern!(r"^spritepack/"), Section::Sprites),
        (pattern!(r"^(?:shaders|graphics)/|shaders\.ab$|_shader_"), Section::Shaders),
        (pattern!(r"^(?:refs|prefabs|config)/|common|lipsync\.ab$"), Section::Common),
    ];
    places.into_iter().find(|(rule, _)| rule.is_match(key)).map_or(Section::Misc, |(_, section)| section)
}

/// Which kind a file belongs to, by where the game keeps it. Nothing for operators and stories.
pub fn item_section(key: &str, tab: Tab) -> Option<Section> {
    Some(match tab {
        Tab::Other => other_section(key),
        Tab::Namecards => Section::Namecards,
        Tab::Interface | Tab::Audio if key.contains("/namecardskin/") => Section::Namecards,
        Tab::Interface if key.starts_with("arts/ui/hometheme/") => Section::Themes,
        Tab::Interface if key.starts_with("arts/ui/homebackground/") => Section::HomeBackgrounds,
        Tab::Interface if pattern!(r"char(?:portraits|avatars)|spritepack/(?:portraits|avatars)").is_match(key) => {
            Section::PortraitsUi
        }
        Tab::Interface => Section::Ui,
        Tab::Audio if key.starts_with(MUSIC) || pattern!(r"(?:^|/)(?:bgm|music)[/_.]").is_match(key) => Section::Music,
        Tab::Audio if pattern!(r"(?:^|/)voice(?:_\w+)?/").is_match(key) => Section::Voice,
        Tab::Audio => sound_kind(key),
        Tab::All | Tab::Operators | Tab::Story => return None,
    })
}

/// The tab a file is listed on. `found` is what a Mod's index says of it, nothing for a file only
/// the game lists.
pub fn file_tab(key: &str, found: Option<SubjectCategory>, refs: Option<&IndexMap<String, StoryRef>>) -> Tab {
    use SubjectCategory as Found;
    // An import that is still raw can be filed as characters/avg_….ab without its folder. Its
    // detected kind counts even before it is bound to a bundle.
    if matches!(found, Some(Found::Story | Found::Cg)) {
        return Tab::Story;
    }
    if is_name_card(key) {
        return Tab::Namecards;
    }
    if key.starts_with("audio/") {
        return Tab::Audio;
    }
    if pattern!(r"^(?:ui/|arts/(?:ui|charportraits|charavatars)/|spritepack/(?:ui_|char_))").is_match(key) {
        return Tab::Interface;
    }
    if pattern!(r"^(?:skinpack|chararts|arts/dynchars)/char_[0-9]+_").is_match(key) {
        return if found == Some(Found::Other) { Tab::Other } else { Tab::Operators };
    }
    if pattern!(r"^avg/(?:characters|images|imgs|bg|backgrounds)/").is_match(key) {
        let shown = refs.and_then(|refs| refs.get(key)).is_some_and(|found| !found.story_ids.is_empty());
        return if shown { Tab::Story } else { Tab::Other };
    }
    match found {
        Some(Found::Namecards) if key.starts_with('?') => Tab::Namecards,
        Some(Found::Interface) if key.starts_with('?') => Tab::Interface,
        Some(Found::Audio) if key.starts_with('?') => Tab::Audio,
        _ => Tab::Other,
    }
}

/// A file's name without its folder, its ending and the mark some files begin with.
pub fn stem(key: &str) -> &str {
    let name = key.rsplit('/').next().unwrap_or_default();
    let name = name.strip_prefix('?').unwrap_or(name);
    let name = name.rfind('.').map_or(name, |dot| &name[..dot]);
    let mark = pattern!(r"^\[[a-zA-Z]+\]").find(name).map_or(0, |mark| mark.end());
    &name[mark..]
}

/// The game's own name of a thing a Mod replaces, from its tables: a name card, a theme and a
/// background by its file, a piece of music by where it is kept, a summon, device or enemy by its
/// id. Empty where the game names none.
pub fn listed_name(names: &GameNames, key: &str) -> String {
    let path = key.to_lowercase();
    let path = pattern!(r"(?:\.[a-f0-9]{6})?\.ab$").replace(&path, "");
    let bundle = format!("{path}.ab");
    let get = |table: &IndexMap<String, String>, id: &str| table.get(id).cloned().unwrap_or_default();
    if path.starts_with(MUSIC) {
        let whole = path.strip_suffix("_intro").or_else(|| path.strip_suffix("_loop")).unwrap_or(&path);
        return names
            .music
            .get(&*path)
            .filter(|name| !name.is_empty())
            .cloned()
            .unwrap_or_else(|| get(&names.music, whole));
    }
    let stem = stem(&bundle);
    if is_name_card(&bundle) {
        return get(&names.namecards, stem);
    }
    if is_theme(&bundle) {
        return get(&names.themes, stem);
    }
    if is_home_background(&bundle) {
        return get(&names.home_backgrounds, stem);
    }
    if let Some(pack) = pattern!(r"(?:^|/)(?:btl_pfb_tokens|enm_pfb|trap)_([0-9]+)$").captures(&path)
        && names.members.get(&bundle).is_some_and(|members| members.len() > 1)
    {
        let number = pack[1].parse::<u32>().unwrap_or_default() + 1;
        return t!("arknights.categories.resourcePack", number = number);
    }
    let name = names.bundles.get(&bundle).filter(|name| !name.is_empty());
    if stem == "lightingdata" {
        let scene = name.map_or_else(|| path.rsplit('/').nth(1).unwrap_or_default(), String::as_str);
        return format!("{scene} · {}", Section::Lighting.name());
    }
    if let Some(name) = name {
        return match pattern!(r"/voice(?:_(\w+))?/").captures(&path) {
            Some(voice) => {
                format!("{name} · {}", voice.get(1).map_or("JP".into(), |language| language.as_str().to_uppercase()))
            }
            None => name.clone(),
        };
    }
    if stem.starts_with("token_") || stem.starts_with("trap_") {
        return get(&names.tokens, stem);
    }
    if pattern!(r"^enemy_[0-9]").is_match(stem) {
        return get(&names.enemies, stem);
    }
    if pattern!(r"^char_[0-9]+_[a-z0-9]+$").is_match(stem) {
        return names.operators.get(stem).map(|operator| operator.name.clone()).unwrap_or_default();
    }
    String::new()
}

/// [`listed_name`], or the file's name where the game has none.
pub fn item_title(names: Option<&GameNames>, key: &str) -> String {
    let name = names.map(|names| listed_name(names, key)).unwrap_or_default();
    if name.is_empty() { stem(key).to_owned() } else { name }
}

/// Names shown of operators, by their `char_…` id.
pub type OperatorNames = IndexMap<String, String>;

/// What a bundle of a story's pictures is called.
pub fn picture_bundle_title(key: &str) -> String {
    let stem = stem(key);
    if let Some(number) = pattern!(r"^(?:pic_rogue_[0-9]+_|[0-9]+_(?:i|mini))([0-9]+)(?:_([0-9]+))?$").captures(stem) {
        return match number.get(2) {
            Some(part) => format!("CG {} · {}", &number[1], part.as_str()),
            None => format!("CG {}", &number[1]),
        };
    }
    if let Some(atlas) = pattern!(r"^(?:avg_img|asp)_([0-9]+)_([0-9]+)$").captures(stem) {
        let part = atlas[2].parse::<u32>().unwrap_or_default() + 1;
        return t!("arknights.stories.atlas", number = &atlas[1], part = part);
    }
    stem.to_owned()
}

/// What a story portrait is called: whose it is, with its number.
pub fn portrait_title(key: &str, operators: &OperatorNames, operator_id: Option<&str>) -> String {
    let stem = stem(key);
    let numbered =
        |name: &str, number: Option<&str>| number.map_or(name.to_owned(), |number| format!("{name} {number}"));
    if let Some(name) = operator_id.and_then(|id| operators.get(id)) {
        let number = pattern!(r"_([0-9]+)$").captures(stem).and_then(|found| found.get(1));
        return numbered(name, number.map(|found| found.as_str()));
    }
    if let Some(npc) = pattern!(r"^avg_npc_([0-9]+)(?:_([0-9]+))?").captures(stem) {
        return npc
            .get(2)
            .map_or(format!("NPC {}", &npc[1]), |variant| format!("NPC {} · {}", &npc[1], variant.as_str()));
    }
    if stem == "char_empty" {
        return t!("arknights.categories.blank");
    }
    let Some(portrait) = pattern!(r"^(?:avg(?:new)?_(?:char_)?|char_)([0-9]+_[a-z0-9]+)(?:_([0-9]+))?").captures(stem)
    else {
        return stem.to_owned();
    };
    let number = portrait.get(2).map(|number| number.as_str());
    if let Some(name) = operators.get(&format!("char_{}", &portrait[1])) {
        return numbered(name, number);
    }
    let person = t!("arknights.stories.person", number = portrait[1].split('_').next().unwrap_or_default());
    number.map_or(person.clone(), |number| format!("{person} · {number}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::*;

    #[test]
    fn files_are_listed_where_they_belong() {
        for (key, tab, section) in [
            ("arts/ui/namecardskin/[uc]nc_a.ab", Tab::Namecards, Some(Section::Namecards)),
            ("arts/ui/hometheme/[uc]tm_rhodes.ab", Tab::Interface, Some(Section::Themes)),
            ("arts/charportraits/pack_1.ab", Tab::Interface, Some(Section::PortraitsUi)),
            ("audio/sound_beta_2/music/act1/m_bat_x.ab", Tab::Audio, Some(Section::Music)),
            ("audio/sound_beta_2/voice_cn/char_002_amiya.ab", Tab::Audio, Some(Section::Voice)),
            ("audio/sound_beta_2/enemy/e_1.ab", Tab::Audio, Some(Section::EnemySounds)),
            ("skinpack/token_10003_cgbird_bird.ab", Tab::Other, Some(Section::Summons)),
            ("battle/prefabs/[uc]tokens.ab", Tab::Other, Some(Section::Summons)),
            ("scenes/obt/roguelike/ro1/lightingdata.ab", Tab::Other, Some(Section::Lighting)),
            ("scenes/obt/roguelike/ro1.ab", Tab::Other, Some(Section::RogueScenes)),
            ("arts/rglktopic.ab", Tab::Other, Some(Section::RogueScenes)),
            ("chararts/char_002_amiya.ab", Tab::Operators, None),
            ("avg/imgs/avg_img_1_0.ab", Tab::Other, Some(Section::StoryAssets)),
            ("something/new.ab", Tab::Other, Some(Section::Misc)),
        ] {
            assert_eq!((file_tab(key, None, None), item_section(key, tab)), (tab, section), "{key}");
        }
        assert_eq!(file_tab("chararts/char_1_a.ab", Some(SubjectCategory::Other), None), Tab::Other);
        assert_eq!(file_tab("characters/avg_1.ab", Some(SubjectCategory::Story), None), Tab::Story);
        assert_eq!(file_tab("?x.png", Some(SubjectCategory::Interface), None), Tab::Interface);
    }

    #[test]
    fn things_have_the_names_the_game_gives_them() {
        let names: GameNames = serde_json::from_value(json!({
            "namecards": { "nc_as2024_dreamer": "造梦者" },
            "music": { "audio/sound_beta_2/music/act1/m_bat_x": "战斗" },
            "bundles": { "audio/sound_beta_2/voice_cn/char_1.ab": "阿米娅", "audio/sound_beta_2/voice/char_1.ab": "阿米娅" },
            "members": { "battle/trap_4.ab": ["a", "b"] },
            "enemies": { "enemy_1007_slime": "源石虫" }
        }))
        .unwrap();
        for (key, name) in [
            ("arts/ui/namecardskin/[uc]nc_as2024_dreamer.0a1b2c.ab", "造梦者"),
            ("arts/ui/namecardskin/[uc]nc_unknown.ab", ""),
            ("audio/sound_beta_2/music/act1/m_bat_x_intro.ab", "战斗"),
            ("audio/sound_beta_2/voice_cn/char_1.ab", "阿米娅 · CN"),
            ("audio/sound_beta_2/voice/char_1.ab", "阿米娅 · JP"),
            ("battle/trap_4.ab", "游戏资源 5"),
            ("battle/prefabs/enemy_1007_slime.ab", "源石虫"),
        ] {
            assert_eq!(listed_name(&names, key), name, "{key}");
        }
        assert_eq!(item_title(Some(&names), "arts/ui/namecardskin/[uc]nc_unknown.ab"), "nc_unknown");
    }

    #[test]
    fn story_files_are_called_by_what_they_show() {
        let operators = IndexMap::from([("char_002_amiya".to_owned(), "阿米娅".to_owned())]);
        assert_eq!(picture_bundle_title("avg/images/75_i02.ab"), "CG 02");
        assert_eq!(picture_bundle_title("avg/imgs/avg_img_1_0.ab"), "图集 1 · 1");
        let title = |key: &str| portrait_title(key, &operators, None);
        assert_eq!(title("avg/characters/avg_npc_012_1.ab"), "NPC 012 · 1");
        assert_eq!(title("avg/characters/avgnew_002_amiya_1.ab"), "阿米娅 1");
        assert_eq!(title("avg/characters/avg_1500_skadiz_2.ab"), "剧情人物 1500 · 2");
        assert_eq!(portrait_title("avg/characters/avg_x_3.ab", &operators, Some("char_002_amiya")), "阿米娅 3");
    }
}
