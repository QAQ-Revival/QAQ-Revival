//! Where one version of one part is kept: category / item / part / version. Folder names are the
//! game's own names, so that the library can be read and tidied in Explorer. A name is only chosen
//! when its folder is made; after that the folder is found by what its versions hold.

use std::sync::LazyLock;

use icu_normalizer::ComposingNormalizerBorrowed;
use indexmap::IndexMap;
use regex::{Captures, Regex};

use super::{
    art,
    bundle_selection::is_loadable,
    files::{Bindings, FileEntry, is_bundle},
    library::{Category, SEPARATOR},
    names::Names,
    resource_groups::{Resource, bundle_of, group_resources, logical_key, loose_binding},
};

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).expect("a valid pattern"));
    };
}

/// Whitespace as JavaScript's `\s` and `trim` see it.
const fn is_space(character: char) -> bool {
    character.is_whitespace() || character == '\u{feff}'
}

fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

fn starts_disabled(name: &str) -> bool {
    pattern!(PREFIX, r"(?i)^DISABLED?_");
    PREFIX.is_match(name)
}

/// A name as a folder can have it, or `fallback` when nothing of it is left.
pub fn safe_name(name: &str, fallback: &str) -> String {
    pattern!(SPACES, r"[\s\x{feff}]+");
    pattern!(RESERVED, r"(?i)^(?:con|prn|aux|nul|com[0-9]|lpt[0-9])(?:\.|$)");
    let composed = ComposingNormalizerBorrowed::new_nfc().normalize(name);
    let clean: String = composed
        .chars()
        .map(|letter| match letter {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'..='\x1f' | SEPARATOR => '_',
            letter => letter,
        })
        .collect();
    let clean = SPACES.replace_all(&clean, " ");
    let mut units = 0;
    let short: String = trim(&clean)
        .chars()
        .take_while(|letter| {
            units += letter.len_utf16();
            units <= 90
        })
        .collect();
    let clean = trim(&short).trim_end_matches(['.', ' ']).trim_start_matches('.');
    if clean.is_empty() {
        fallback.to_owned()
    } else if RESERVED.is_match(clean) || starts_disabled(clean) {
        format!("_{clean}")
    } else {
        clean.to_owned()
    }
}

fn named(name: &str) -> String {
    safe_name(name, "未命名")
}

/// The last part of a bundle's path without its extension and the mark of an update.
fn stem_of(bundle: &str) -> &str {
    pattern!(MARK, r"^\[[a-z]+\]");
    let name = bundle.rsplit('/').next().unwrap_or_default();
    let name = name.strip_suffix(".ab").unwrap_or(name);
    MARK.find(name).map_or(name, |mark| &name[mark.end()..])
}

pub struct Operator {
    pub id: String,
    /// Empty when the operator is not known by name.
    pub name: String,
}

/// The operator a bundle belongs to.
pub fn operator_of(bundle: &str, names: &Names) -> Option<Operator> {
    pattern!(
        OWN,
        r"^(?:(?:chararts|skinpack|charpack|arts/dynchars)/|audio/.*/voice(?:_[a-z]+)?/)(char_[0-9]+_[a-z0-9]+)"
    );
    pattern!(PORTRAIT, r"^(?:avg(?:new)?|char)_([0-9]+_[a-z0-9]+?)(?:_[a-z0-9]+)*$");
    let known = |id: &str| names.operators.get(id).filter(|name| !name.is_empty());
    if let Some(own) = OWN.captures(bundle) {
        return Some(Operator { id: own[1].to_owned(), name: known(&own[1]).cloned().unwrap_or_default() });
    }
    if !bundle.starts_with("avg/characters/") {
        return None;
    }
    // The game's scripts say whose portrait it is; without them a portrait named after an operator
    // shows that one.
    let told = names.index.as_ref().and_then(|index| index.refs.get(bundle)?.operator_id.clone());
    let own = PORTRAIT.captures(stem_of(bundle)).map(|found| format!("char_{}", &found[1]));
    [told, own].into_iter().flatten().find_map(|id| known(&id).cloned().map(|name| Operator { id, name }))
}

fn is_operator_id(text: &str) -> bool {
    pattern!(ID, r"^char_[0-9]+_[a-z0-9]+$");
    ID.is_match(text)
}

fn outfit_name(skin: &str, operator: &str, names: &Names) -> String {
    match skin {
        "char_002_amiya" => return "术师原皮".into(),
        "char_1001_amiya2" => return "近卫原皮".into(),
        "char_1037_amiya3" => return "医疗原皮".into(),
        skin if is_operator_id(skin) => return "原皮".into(),
        _ => {}
    }
    let plain = |value: &str| value.to_lowercase().replace(['@', '#'], "_");
    let outfit = names.sections.get(operator).and_then(|all| {
        all.iter().find(|outfit| outfit.aliases.iter().any(|alias| plain(alias) == plain(skin)))
    });
    let name = outfit.and_then(|outfit| [&outfit.name_zh, &outfit.name].into_iter().find(|name| !name.is_empty()));
    pattern!(OPERATOR, r"^char_[0-9]+_[a-z0-9]+_");
    name.cloned().unwrap_or_else(|| OPERATOR.replace(skin, "").into_owned())
}

/// The story a bundle's pictures are from. Shared backgrounds are reused across stories; none of
/// them names the picture.
fn story_title(names: &Names, bundle: &str) -> String {
    let Some(index) = &names.index else { return String::new() };
    let mut counts: IndexMap<&str, usize> = IndexMap::new();
    let mut add = |id: &String| {
        if let Some(story) = index.stories.get(id).filter(|story| !story.title.is_empty()) {
            *counts.entry(&story.title).or_default() += 1;
        }
    };
    match index.albums.get(bundle) {
        Some(images) => images.values().flatten().for_each(&mut add),
        None => index.refs.get(bundle).into_iter().flat_map(|found| &found.story_ids).for_each(&mut add),
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    match counts.as_slice() {
        [(title, _)] => (*title).to_owned(),
        [(title, first), (_, next), ..] if *first >= next * 2 => (*title).to_owned(),
        _ => String::new(),
    }
}

fn titled(name: String, story: &str) -> String {
    if story.is_empty() { name } else { format!("{name}（{story}）") }
}

/// The game counts from zero.
fn page(number: &str) -> u64 {
    number.parse::<u64>().unwrap_or_default() + 1
}

fn album_name(bundle: &str, names: &Names) -> String {
    pattern!(CHAPTER, r"^avg_img_ep_([0-9]+)$");
    pattern!(BACKGROUND, r"^avg_bkg_[a-z0-9]+?_(?:bg_)?([a-z0-9]+)_([0-9]+)$");
    pattern!(ALBUM, r"^(ac|rogue_|rl|)([0-9]+(?:p[0-9]+|_[0-9]+)*?)_([0-9]+)$");
    let stem = stem_of(bundle);
    if let Some(found) = CHAPTER.captures(stem) {
        return format!("章节标题图 · {}", page(&found[1]));
    }
    let story = story_title(names, bundle);
    if let Some(found) = BACKGROUND.captures(stem) {
        return titled(format!("背景图集 {} · {}", &found[1], page(&found[2])), &story);
    }
    let name = stem.strip_prefix("avg_img_").or_else(|| stem.strip_prefix("asp_")).unwrap_or(stem);
    let name = ALBUM.captures(name).map_or_else(
        || name.to_owned(),
        |found| {
            let kind = match &found[1] {
                "ac" => "活动图集 ",
                "" => "图集 ",
                _ => "集成战略图集 ",
            };
            format!("{kind}{} · {}", found[2].replacen('_', "-", 1), page(&found[3]))
        },
    );
    titled(name, &story)
}

/// The game's own name of a thing that is one bundle, from its tables.
fn listed_name(bundle: &str, names: &Names) -> Option<String> {
    let names = &names.index.as_ref()?.names;
    let stem = stem_of(bundle);
    let own = names.bundles.get(bundle);
    let candidates = if bundle.starts_with("audio/") {
        vec![names.music.get(bundle.strip_suffix(".ab").unwrap_or(bundle)), own]
    } else {
        let tables = [&names.namecards, &names.themes, &names.home_backgrounds];
        let first = tables.iter().map(|table| table.get(stem));
        first.chain([own, names.tokens.get(stem), names.enemies.get(stem)]).collect()
    };
    candidates.into_iter().flatten().find(|name| !name.is_empty()).cloned()
}

/// Where a part belongs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub category: Category,
    /// The folder's name for the item.
    pub item: String,
    /// The same for every part of the item, whatever its folder is called.
    pub item_id: String,
    /// The part's folder. Nothing where the item is one piece.
    pub part: Option<String>,
}

/// `key` is a part as the switches know it ([`super::resource_groups`]), or `?` and a name for
/// resources the game's files could not be told for.
pub fn place(key: &str, names: &Names, hint: &str) -> Place {
    pattern!(PORTRAIT, r"^(?:(?:avg(?:new)?|char)_(?:npc_)?)(.+?)(?:_([0-9]+))?$");
    pattern!(PERSON, r"^([0-9]+_[a-z0-9]+)_?(.*)$");
    pattern!(NPC, r"^avg(?:new)?_npc_([0-9]+)(?:_(.+))?$");
    pattern!(VOICE, r"/(voice(?:_[a-z]+)?)/");
    pattern!(STAGED, r"^(char_[0-9]+_[a-z0-9]+)_(1\+?|2)$");
    if let Some(name) = key.strip_prefix('?') {
        if !hint.is_empty() && names.operators.values().any(|known| known == hint) {
            let item_id = format!("operator:{hint}");
            return Place { category: Category::Operators, item: hint.into(), item_id, part: Some("未识别".into()) };
        }
        return Place { category: Category::Other, item: named(name), item_id: key.into(), part: None };
    }
    let bundle = bundle_of(key).unwrap_or_default();
    let bundle = bundle.as_str();
    let mut parts = key.split("::").skip(1);
    let (role, name) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let stem = stem_of(bundle);
    let operator = operator_of(bundle, names);
    let owned = |operator: &Operator, part: &str| {
        let name = if operator.name.is_empty() { &operator.id } else { &operator.name };
        Place {
            category: Category::Operators,
            item: named(name),
            item_id: format!("operator:{name}"),
            part: Some(named(part)),
        }
    };
    let thing = |category: Category, item: &str, item_id: &str, part: Option<&str>| Place {
        category,
        item: named(item),
        item_id: item_id.to_owned(),
        part: part.map(named),
    };
    if bundle.starts_with("avg/characters/") {
        let renewed = if stem.starts_with("avgnew_") {
            "（新版）"
        } else if stem.starts_with("char_") {
            "（早期）"
        } else {
            ""
        };
        let portrait = PORTRAIT.captures(stem);
        let person = portrait.as_ref().and_then(|found| found.get(1)).map(|name| name.as_str());
        let number = portrait.as_ref().and_then(|found| found.get(2)).map_or("1", |number| number.as_str());
        if let Some(operator) = operator {
            // The rest of the file's name tells an operator's other forms and seasonal portraits apart.
            let found = person.and_then(|person| PERSON.captures(person));
            let (id, more) = found.as_ref().map_or(("", ""), |found| {
                (found.get(1).map_or("", |id| id.as_str()), found.get(2).map_or("", |more| more.as_str()))
            });
            let own = operator.id.strip_prefix("char_").unwrap_or(&operator.id);
            let form = match id {
                "1001_amiya2" => "近卫",
                "1037_amiya3" => "医疗",
                id => id.strip_prefix(own).unwrap_or_default(),
            };
            let more = more.replace('_', " ");
            let words: Vec<_> = ["剧情立绘", form, &more, number].into_iter().filter(|word| !word.is_empty()).collect();
            return owned(&operator, &(words.join(" ") + renewed));
        }
        if let Some(npc) = NPC.captures(stem) {
            let part = npc.get(2).map_or("1", |part| part.as_str()).replace('_', " ");
            let (item, id) = (format!("NPC {}", &npc[1]), format!("npc:{}", &npc[1]));
            return thing(Category::Npcs, &item, &id, Some(&format!("立绘 {part}{renewed}")));
        }
        let person = person.unwrap_or(stem);
        // Some people of the story are only named where they are fought.
        let fought = names.index.as_ref().and_then(|index| index.names.enemies.get(&format!("enemy_{person}")));
        let name = fought.map_or(person, String::as_str);
        return thing(Category::Npcs, name, &format!("npc:{person}"), Some(&format!("立绘 {number}{renewed}")));
    }
    if let Some(operator) = &operator {
        if bundle.starts_with("audio/") {
            let folder = VOICE.captures(bundle).map_or(String::new(), |found| found[1].to_owned());
            let language = match folder.as_str() {
                "voice" => "日语",
                "voice_cn" => "中文",
                "voice_en" => "英语",
                "voice_kr" => "韩语",
                _ => "其他",
            };
            let rest = stem.get(operator.id.len()..).unwrap_or_default();
            let rest = rest.strip_prefix('_').unwrap_or(rest).replace('_', " ");
            return owned(operator, &titled(format!("语音 · {language}"), &rest));
        }
        if role.is_empty() {
            let part = match bundle.split('/').next() {
                Some("chararts") => "原皮 · 整套资源",
                Some("skinpack") => "时装 · 整套资源",
                _ => stem,
            };
            return owned(operator, part);
        }
        let staged = STAGED.captures(name).filter(|_| role == "illustration");
        let outfit = staged.as_ref().and_then(|found| found.get(1)).map_or(name, |outfit| outfit.as_str());
        let role = match role {
            "illustration" => "立绘",
            "battle" => "战斗小人",
            "base" => "基建小人",
            "dynamic" => "动态立绘",
            role => role,
        };
        let stage = staged.as_ref().map_or("", |found| match &found[2] {
            "1" => " · 默认",
            "1+" => " · 精一",
            _ => " · 精二",
        });
        return owned(operator, &format!("{} · {role}{stage}", outfit_name(outfit, &operator.name, names)));
    }
    if role == "picture" {
        return thing(Category::Albums, &album_name(bundle, names), bundle, Some(&art::picture_title(name)));
    }
    if bundle.starts_with("avg/imgs/") || bundle.starts_with("avg/bg/") {
        return thing(Category::Albums, &album_name(bundle, names), bundle, Some("整个图集"));
    }
    if bundle.starts_with("avg/images/") || bundle.starts_with("avg/backgrounds/") {
        pattern!(SERIES, r"^([0-9]+)_(?:i|mini|g)[0-9]");
        pattern!(ROGUE, r"^pic_rogue_([0-9]+)_");
        let series = if let Some(found) = SERIES.captures(stem) {
            format!("{} · ", &found[1])
        } else if let Some(found) = ROGUE.captures(stem) {
            format!("集成战略 {} · ", &found[1])
        } else {
            String::new()
        };
        let item = titled(series + &art::picture_title(stem), &story_title(names, bundle));
        return thing(Category::Pictures, &item, bundle, None);
    }
    pattern!(INTERFACE, r"^(?:ui/|arts/(?:ui|charportraits|charavatars)/|spritepack/(?:ui_|char_))");
    let category = if bundle.starts_with("arts/ui/namecardskin/") {
        Category::Namecards
    } else if bundle.starts_with("audio/") {
        Category::Audio
    } else if INTERFACE.is_match(bundle) {
        Category::Interface
    } else {
        Category::Other
    };
    thing(category, &listed_name(bundle, names).unwrap_or_else(|| stem.to_owned()), bundle, None)
}

/// The game file a loose bundle stands for, from the folders it was packed in.
pub fn raw_key(relative: &str) -> Option<String> {
    pattern!(
        KNOWN,
        r"(?:^|/)((?:avg|arts|chararts|skinpack|charpack|npcpack|audio|ui|spritepack|activity|battle|refs|building|scenes)/.+\.ab)$"
    );
    pattern!(VOICE, r"(?:^|/)(voice(?:_[a-z]+)?/[^/]+\.ab)$");
    pattern!(PORTRAIT, r"^avg(?:new)?_(?:npc_)?[0-9]+");
    pattern!(PORTRAITS, r"(?:^|/)characters/[^/]+$");
    pattern!(DYNAMIC, r"^char_[0-9]+_[a-z0-9]+_(?:[12]|[a-z0-9]+[#@_][0-9]+)\.ab$");
    let lower = relative.replace('\\', "/").to_lowercase();
    let file = match lower.strip_suffix(".bundle").or_else(|| lower.strip_suffix(".unity3d")) {
        Some(stem) => format!("{stem}.ab"),
        None => lower,
    };
    if let Some(found) = KNOWN.captures(&file) {
        return logical_key(&found[1]);
    }
    if let Some(found) = VOICE.captures(&file) {
        return logical_key(&format!("audio/sound_beta_2/{}", &found[1]));
    }
    let name = file.rsplit('/').next().unwrap_or_default();
    if PORTRAIT.is_match(name) || PORTRAITS.is_match(&file) {
        return logical_key(&format!("avg/characters/{name}"));
    }
    DYNAMIC.is_match(name).then(|| logical_key(&format!("arts/dynchars/{name}"))).flatten()
}

/// What tells a version from the others of its part: what is left of the package's name once the
/// words that say what it is for are gone. `known` are the names of the item and its part. Empty
/// when nothing is left.
pub fn version_name(source: &str, known: &[&str]) -> String {
    pattern!(WORDS, r"[\s\x{feff}]*[·（）()][\s\x{feff}]*");
    pattern!(NOTE, r"[（(]([^（）()]*)[）)]");
    pattern!(TOKENS, r"[\s\x{feff}]*·[\s\x{feff}]*|[\s\x{feff}]{2,}");
    pattern!(
        KIND,
        concat!(
            r"^((?:动态|静态|剧情)?立绘(?:[＋+]小人)?|小人|剧情[\s\x{feff}]*CG|剧情背景|召唤物|名片|主题|主页背景|音乐|",
            r"音效|整合包|(?:中|日|英|韩)文语音|语音)(?:$|[（(·\s\x{feff}])"
        )
    );
    pattern!(NUMBER, r"(?i)^(?:NPC\s*)?[0-9]{1,4}(?:～[0-9]+)?$");
    pattern!(SERIES, r"(?i)^(?:图集\s*\S+|集成战略\s*[0-9]+|[a-z]+[0-9]+_[0-9]+)$");
    pattern!(FILE, r"(?i)^avg(?:new)?_|^[0-9]+[a-z]*_[a-z0-9_]+$|^npc_");
    let digits = |text: &str| text.chars().all(|letter| letter.is_ascii_digit());
    let mut words: Vec<&str> = known
        .iter()
        .flat_map(|name| std::iter::once(*name).chain(WORDS.split(name)))
        .filter(|word| word.encode_utf16().count() > 1 || !digits(word))
        .collect();
    words.sort_by_key(|word| std::cmp::Reverse(word.encode_utf16().count()));
    let source = if starts_disabled(source) { &source[source.find('_').map_or(0, |at| at + 1)..] } else { source };
    // Notes in brackets are what an author or an importer added.
    let mut notes: Vec<String> = Vec::new();
    let rest = NOTE.replace_all(trim(source), |found: &Captures<'_>| {
        let note = trim(&found[1]);
        if !note.is_empty() && digits(note) {
            return " ";
        }
        for part in found[1].split('·').map(trim).filter(|part| !part.is_empty()) {
            if !notes.iter().any(|note| note == part) {
                notes.push(part.to_owned());
            }
        }
        " · "
    });
    let mut shown: Vec<&str> = Vec::new();
    for token in TOKENS.split(&rest) {
        let mut token = trim(token);
        loop {
            let before = token;
            if let Some(kind) = KIND.captures(token).and_then(|found| found.get(1)) {
                token = trim(&token[kind.end()..]);
            }
            if words.contains(&token) {
                token = "";
            }
            if token.is_empty() || token == before {
                break;
            }
        }
        let says_nothing = token.is_empty()
            || token == "PC"
            || token.ends_with("原皮")
            || NUMBER.is_match(token)
            || SERIES.is_match(token)
            || FILE.is_match(token);
        if !says_nothing && !shown.contains(&token) {
            shown.push(token);
        }
    }
    // Marks an importer left say nothing about the version once something else does.
    let imported = "本地导入";
    let marks = notes.iter().map(String::as_str).filter(|note| ![imported, "待转换", "待支持"].contains(note));
    shown.extend(marks);
    if shown.is_empty() && notes.iter().any(|note| note == imported) {
        shown.push(imported);
    }
    safe_name(&shown.join(" · "), "")
}

/// One piece of a package: the resources of a part.
#[derive(Debug)]
pub struct Piece<'a> {
    /// Empty when the resources cannot be told apart.
    pub key: String,
    pub bundle: String,
    pub files: Vec<&'a FileEntry>,
}

/// The resources of one package by part.
#[derive(Debug, Default)]
pub struct Partition<'a> {
    pub parts: Vec<Piece<'a>>,
    /// Unconverted bundles, each a part by the file it replaces.
    pub raw: Vec<&'a FileEntry>,
}

pub fn partition<'a>(entries: &'a [FileEntry], bindings: &Bindings) -> Partition<'a> {
    let (mut bound, mut raw, mut loose) = (Vec::new(), Vec::new(), Vec::new());
    for file in entries {
        if let Some(binding) = bindings.get(&file.path) {
            bound.push((binding.bundle.clone(), binding.target.as_str(), binding.appearance_aliases.as_slice(), file));
        } else if is_bundle(&file.extension) {
            raw.push(file);
        } else if is_loadable(&file.extension) {
            match loose_binding(&file.name) {
                Some(binding) => bound.push((binding.bundle, file.name.as_str(), &[], file)),
                None => loose.push(file),
            }
        }
    }
    // A resource nothing is known about may belong to any of the parts: such a package stays in one piece.
    if !loose.is_empty() {
        let files = bound.iter().map(|(.., file)| *file).chain(loose).collect();
        return Partition { parts: vec![Piece { key: String::new(), bundle: String::new(), files }], raw };
    }
    let resources: Vec<_> =
        bound.iter().map(|(bundle, target, aliases, _)| Resource { bundle, target, aliases }).collect();
    let parts = group_resources(&resources).into_iter().map(|group| Piece {
        files: group.resources.iter().map(|at| bound[*at].3).collect(),
        key: group.key,
        bundle: group.bundle,
    });
    Partition { parts: parts.collect(), raw }
}

/// The file names of the thing a part is of. An importer often left one in the package's name.
pub fn internal_names(key: &str) -> Vec<String> {
    pattern!(KIND, r"^(?:avg_img|asp|avg(?:new)?|pic)_");
    let mut parts = key.split("::");
    let stem = stem_of(parts.next().unwrap_or_default());
    let name = parts.nth(1).unwrap_or_default();
    [stem, &KIND.replace(stem, ""), name].into_iter().filter(|name| !name.is_empty()).map(str::to_owned).collect()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::games::arknights::{names::Outfit, story_index::StoryCatalogue};
    use serde_json::json;

    /// The names the tests of the library use.
    pub(in crate::games::arknights) fn names() -> Names {
        let index: StoryCatalogue = serde_json::from_value(json!({
            "stories": { "act1": { "title": "长夜临光" } },
            "refs": { "avg/images/75_i02.ab": { "storyIds": ["act1"] } },
            "albums": { "avg/imgs/avg_img_40_0.ab": { "40_i01": ["act1"], "40_i02": ["act1"] } },
            "names": { "namecards": { "nc_one": "移星桂冠" } },
        }))
        .unwrap();
        let operators = [("char_249_mlyss", "缪尔赛思"), ("char_002_amiya", "阿米娅"), ("char_1037_amiya3", "阿米娅")];
        let outfit = Outfit {
            name_zh: "漫步于黄金之梦".into(),
            aliases: vec!["char_249_mlyss_boc#8".into()],
            ..Outfit::default()
        };
        Names {
            operators: operators.map(|(id, name)| (id.to_owned(), name.to_owned())).into(),
            sections: [("缪尔赛思".to_owned(), vec![outfit])].into(),
            index: Some(index.into()),
        }
    }

    #[test]
    fn each_kind_of_thing_has_its_own_place_named_as_the_game_names_it() {
        let names = names();
        for (key, expected) in [
            ("chararts/char_249_mlyss.ab::illustration::char_249_mlyss_2", "干员/缪尔赛思/原皮 · 立绘 · 精二"),
            ("skinpack/char_249_mlyss.ab::battle::char_249_mlyss_boc#8", "干员/缪尔赛思/漫步于黄金之梦 · 战斗小人"),
            ("arts/dynchars/char_249_mlyss_2.ab::dynamic::char_249_mlyss", "干员/缪尔赛思/原皮 · 动态立绘"),
            ("audio/sound_beta_2/voice_cn/char_249_mlyss.ab", "干员/缪尔赛思/语音 · 中文"),
            ("avg/characters/avg_1037_amiya3_1.ab", "干员/阿米娅/剧情立绘 医疗 1"),
            ("avg/characters/avg_npc_1234_2.ab", "NPC/NPC 1234/立绘 2"),
            ("avg/imgs/avg_img_40_0.ab::picture::40_i02", "剧情图集/图集 40 · 1（长夜临光）/CG 02"),
            ("avg/images/75_i02.ab", "剧情图片/75 · CG 02（长夜临光）"),
            ("arts/ui/namecardskin/[uc]nc_one.ab", "名片/移星桂冠"),
            ("?随手放的", "其他/随手放的"),
        ] {
            let place = place(key, &names, "");
            let levels = [Some(place.category.folder().to_owned()), Some(place.item), place.part];
            assert_eq!(levels.into_iter().flatten().collect::<Vec<_>>().join("/"), expected);
        }
    }

    #[test]
    fn a_version_is_named_by_what_its_package_says_beyond_item_and_part() {
        let known = ["缪尔赛思", "漫步于黄金之梦 · 立绘"];
        assert_eq!(version_name("缪尔赛思 · 漫步于黄金之梦 · 立绘＋小人（α版）", &known), "α版");
        let source = "缪尔赛思 · 漫步于黄金之梦 · 动态立绘（姿态差分）·局部资源（本地导入）";
        assert_eq!(version_name(source, &known), "局部资源 · 姿态差分");
        assert_eq!(version_name("缪尔赛思 · 漫步于黄金之梦 · 立绘", &known), "");
        assert_eq!(version_name("DISABLED_缪尔赛思（本地导入）", &known), "本地导入");
    }

    #[test]
    fn folder_names_are_what_windows_can_keep() {
        assert_eq!(safe_name(" a/b\u{3000}  c. ", ""), "a_b c");
        assert_eq!(safe_name("CON.txt", ""), "_CON.txt");
        assert_eq!(safe_name("DISABLED_x", ""), "_DISABLED_x");
        assert_eq!(safe_name("..", "未命名"), "未命名");
        assert_eq!(safe_name("e\u{301}›x", ""), "é_x");
        assert_eq!(safe_name(&"中".repeat(200), "").chars().count(), 90);
    }
}
