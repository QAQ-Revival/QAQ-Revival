//! What a source holds as rows of tabs: outfits with their pictures and models, then story
//! portraits, voices by language, music, sounds and other pictures.
//!
//! Items are positions in the listing they came from.

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use super::listed::pattern;
use crate::{
    games::arknights::{
        appearance::Form,
        art::{self, Art, CardPart},
        preview::{ItemCategory, ItemKind, ObjectType, PreviewItem, Replacement, Replacements, Role},
        resource_groups::Stage,
        story_index::GameNames,
    },
    support::collate,
};

/// The tab with everything in the bundles as it is.
const RAW: &str = "raw";

/// A tab: an item, or a row of tabs of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub content: Content,
    /// One of a gallery of loose pictures, which are paged through instead of named one by one.
    pub picture: bool,
    /// Computed once when a listing with replacements is opened.
    pub replaced: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Item(usize),
    Row(Vec<Node>),
}

impl Node {
    fn leaf(items: &[PreviewItem], at: usize, label: impl Into<String>) -> Self {
        Self { id: items[at].id.clone(), label: label.into(), content: Content::Item(at), picture: false, replaced: false }
    }

    fn row(id: impl Into<String>, label: impl Into<String>, children: Vec<Node>) -> Self {
        Self { id: id.into(), label: label.into(), content: Content::Row(children), picture: false, replaced: false }
    }

    pub fn item(&self) -> Option<usize> {
        if let Content::Item(at) = self.content { Some(at) } else { None }
    }

    pub fn children(&self) -> &[Node] {
        if let Content::Row(children) = &self.content { children } else { &[] }
    }

    pub fn is_empty(&self) -> bool {
        self.item().is_none() && self.children().is_empty()
    }

    /// Every item in the order its tabs are laid out, for preparing them ahead.
    pub fn items(&self) -> Vec<usize> {
        let mut items = Vec::new();
        self.collect_items(&mut items, usize::MAX);
        items
    }

    /// Only traverse as far as the preloader can keep.
    pub fn collect_items(&self, items: &mut Vec<usize>, limit: usize) {
        if items.len() >= limit {
            return;
        }
        match &self.content {
            Content::Item(at) => items.push(*at),
            Content::Row(children) => {
                for child in children {
                    child.collect_items(items, limit);
                    if items.len() >= limit {
                        break;
                    }
                }
            }
        }
    }
}

fn label(id: &str) -> String {
    t!(&format!("arknights.preview.labels.{id}"))
}
fn tab(id: &str) -> String {
    t!(&format!("arknights.preview.tabs.{id}"))
}

fn stage_label(stage: Stage) -> String {
    label(match stage {
        Stage::Default => "stageDefault",
        Stage::Elite1 => "stageElite1",
        Stage::Elite2 => "stageElite2",
    })
}

/// What one item is within its outfit, in the order an outfit's row lists them: art before models.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Leaf {
    Illustration,
    SpecialIllustration,
    Dynamic,
    SpecialDynamic,
    Entrance,
    DynamicPortrait,
    Battle,
    Front,
    Back,
    Build,
}

impl Leaf {
    fn of(item: &PreviewItem) -> Option<Self> {
        Some(match (item.kind, item.role) {
            (ItemKind::Image, _) if item.category == Some(ItemCategory::Illustration) => {
                if item.special {
                    Self::SpecialIllustration
                } else {
                    Self::Illustration
                }
            }
            (ItemKind::Spine, Some(role)) => match role {
                Role::Dynamic if item.special => Self::SpecialDynamic,
                Role::Dynamic => Self::Dynamic,
                Role::Entrance => Self::Entrance,
                Role::Portrait => Self::DynamicPortrait,
                Role::Battle => Self::Battle,
                Role::Front => Self::Front,
                Role::Back => Self::Back,
                Role::Build => Self::Build,
                Role::Other => return None,
            },
            _ => return None,
        })
    }

    fn label(self) -> String {
        label(match self {
            Self::Illustration => "illustration",
            Self::SpecialIllustration => "specialIllustration",
            Self::Dynamic => "dynamic",
            Self::SpecialDynamic => "specialDynamic",
            Self::Entrance => "entrance",
            Self::DynamicPortrait => "dynamicPortrait",
            Self::Battle => "battle",
            Self::Front => "front",
            Self::Back => "back",
            Self::Build => "build",
        })
    }
}

/// The bundle an item is in, or the file below the Mod.
fn place(item: &PreviewItem) -> &str {
    if item.bundle.is_empty() { &item.source } else { &item.bundle }
}

fn art_of(item: &PreviewItem) -> Art<'_> {
    Art {
        name: &item.name,
        bundle: place(item),
        image: item.kind == ItemKind::Image,
        category: item.category.map_or("", ItemCategory::as_str),
    }
}

fn is_voice(item: &PreviewItem) -> bool {
    !item.title.is_empty() || pattern!(r"(?i)(?:^|/)voice[^/]*/").is_match(place(item))
}

fn without_png(name: &str) -> &str {
    match name.len().checked_sub(4).and_then(|at| name.get(at..)) {
        Some(ending) if ending.eq_ignore_ascii_case(".png") => &name[..name.len() - 4],
        _ => name,
    }
}

/// Voice lines are numbered CN_001 in every language's bundle; the number is the line, not the
/// language.
pub fn voice_number(name: &str) -> String {
    pattern!(r"(?i)^CN_([0-9]+)(?:\.(?:wav|ogg|mp3|m4a))?$").replace(name, "#$1").into_owned()
}

/// Labels within one row are told apart by how their names end: what follows the part all of them
/// share, from the separator before it (`…_summer#1` and `…_summer#1b` become `#1` and `#1b`).
fn distinct(items: &[PreviewItem], mut nodes: Vec<Node>) -> Vec<Node> {
    let mut rows = IndexMap::<String, Vec<usize>>::new();
    for (at, node) in nodes.iter().enumerate() {
        rows.entry(node.label.clone()).or_default().push(at);
    }
    for same in rows.into_values().filter(|same| same.len() > 1) {
        let names: Vec<Vec<char>> = same
            .iter()
            .filter_map(|at| nodes[*at].item())
            .map(|at| without_png(&items[at].name).chars().collect())
            .collect();
        let Some((first, others)) = names.split_first() else { continue };
        let shared =
            (0..first.len()).take_while(|at| others.iter().all(|name| name.get(*at) == Some(&first[*at]))).count();
        let cut = first[..shared].iter().rposition(|letter| ['#', '_', '$', '@'].contains(letter)).unwrap_or(0);
        for (at, name) in same.into_iter().zip(&names) {
            let ending: String = name[cut.min(name.len())..].iter().collect();
            nodes[at].label = format!("{} · {ending}", nodes[at].label);
        }
    }
    nodes
}

/// One outfit in one row: the default look's artwork by elite stage (`立绘 · 精一`), then moving
/// artwork, then models.
fn outfit(items: &[PreviewItem], id: String, name: String, mut members: Vec<usize>) -> Node {
    members.sort_by(|left, right| {
        let (a, b) = (&items[*left], &items[*right]);
        let stage = |item: &PreviewItem| item.stage.map_or(3, |stage| stage as usize);
        (Leaf::of(a), stage(a)).cmp(&(Leaf::of(b), stage(b))).then_with(|| collate::compare_natural(&a.name, &b.name))
    });
    let leaves = members.into_iter().filter_map(|at| {
        let kind = Leaf::of(&items[at])?;
        let name = kind.label();
        Some(match items[at].stage.filter(|_| kind == Leaf::Illustration) {
            Some(stage) => Node::leaf(items, at, format!("{name} · {}", stage_label(stage))),
            None => Node::leaf(items, at, name),
        })
    });
    let leaves = leaves.collect();
    Node::row(id, name, distinct(items, leaves))
}

/// Recordings of the default look and of an outfit may use the same names in the same language.
/// Each source keeps a tab; loose files share the one of their folder.
fn voices(items: &[PreviewItem], members: Vec<usize>, prefix: &str) -> Vec<Node> {
    let mut packs = IndexMap::<String, Vec<usize>>::new();
    for at in members {
        let source = place(&items[at]).to_lowercase();
        let key = if source.ends_with(".ab") {
            source
        } else {
            source[..source.rfind('/').map_or(0, |at| at + 1)].to_owned()
        };
        packs.entry(key).or_default().push(at);
    }
    let mut used = HashSet::new();
    packs
        .into_iter()
        .map(|(key, lines)| {
            let first = &items[lines[0]];
            let folder = pattern!(r"(?:^|/)(voice[^/]*)/")
                .captures(&key)
                .map_or("voice", |found| found.get(1).unwrap().as_str());
            let language = match folder {
                _ if key.contains("topolect") => "topolect",
                "voice" | "voice_cn" | "voice_en" | "voice_kr" => folder,
                _ => "voice_custom",
            };
            let mut name = t!(&format!("arknights.preview.languages.{language}"));
            if let Some(form) = first.form {
                name = format!("{} {name}", form_name(form));
            }
            if !first.skin.is_empty() {
                name = format!("{name} · {}", first.skin);
            }
            // Unknown outfits and custom languages have no name to tell them apart.
            if used.contains(&name) {
                let file = place(first).rsplit('/').next().unwrap_or_default();
                name = format!("{name} · {}", file.strip_suffix(".ab").unwrap_or(file));
            }
            used.insert(name.clone());
            let lines = lines.into_iter().map(|at| Node::leaf(items, at, line_title(&items[at]))).collect();
            Node::row(format!("{prefix}voice:{key}"), name, lines)
        })
        .collect()
}

fn line_title(item: &PreviewItem) -> String {
    if item.title.is_empty() { voice_number(&item.name) } else { item.title.clone() }
}

fn form_name(form: Form) -> String {
    t!(&format!("arknights.preview.forms.{}", form.as_str()))
}

/// Takes the members a test holds for.
fn take(members: &mut Vec<usize>, test: impl Fn(usize) -> bool) -> Vec<usize> {
    let (taken, rest) = members.iter().partition(|at| test(**at));
    *members = rest;
    taken
}

/// What belongs to no outfit, by kind.
fn others(items: &[PreviewItem], mut members: Vec<usize>, prefix: &str) -> Vec<Node> {
    let mut nodes = Vec::new();
    let mut theme =
        take(&mut members, |at| items[at].kind == ItemKind::Image && art::home_theme_id(&items[at].bundle).is_some());
    theme.sort_by(|left, right| art::compare_theme_art(art_of(&items[*left]), art_of(&items[*right])));
    for (id, category) in [
        ("themePreview", Some(ItemCategory::ThemePreview)),
        ("themeIcon", Some(ItemCategory::ThemeIcon)),
        ("themeAssets", None),
    ] {
        let pictures = take(&mut theme, |at| category.is_none() || items[at].category == category);
        if !pictures.is_empty() {
            let leaves = pictures
                .into_iter()
                .map(|at| Node { picture: true, ..Node::leaf(items, at, art::texture_name(&items[at].name)) });
            nodes.push(Node::row(format!("{prefix}{id}"), tab(id), leaves.collect()));
        }
    }
    let mut cards = take(&mut members, |at| art::card_part(art_of(&items[at])).is_some());
    for (id, part) in [
        ("cardBackground", CardPart::Background),
        ("cardLong", CardPart::Long),
        ("cardShort", CardPart::Short),
        ("cardVertical", CardPart::Vertical),
        ("cardExtras", CardPart::Extras),
    ] {
        let mut pictures = take(&mut cards, |at| art::card_part(art_of(&items[at])) == Some(part));
        if !pictures.is_empty() {
            pictures.sort_by(|left, right| art::compare_art(art_of(&items[*left]), art_of(&items[*right])));
            let leaves =
                pictures.into_iter().enumerate().map(|(number, at)| Node::leaf(items, at, (number + 1).to_string()));
            nodes.push(Node::row(format!("{prefix}{id}"), tab(id), leaves.collect()));
        }
    }
    type Test = fn(&PreviewItem) -> bool;
    let is_music = |item: &PreviewItem| item.name.get(..2).is_some_and(|start| start.eq_ignore_ascii_case("m_"));
    let kinds: [(&str, Test); 9] = [
        ("story", |item| {
            item.kind == ItemKind::Portrait
                || (item.kind == ItemKind::Image && item.category == Some(ItemCategory::StoryPortrait))
        }),
        ("cg", |item| item.kind == ItemKind::Image && item.category == Some(ItemCategory::Cg)),
        ("background", |item| item.kind == ItemKind::Image && item.category == Some(ItemCategory::Background)),
        ("voice", |item| item.kind == ItemKind::Audio && is_voice(item)),
        ("music", |item| item.kind == ItemKind::Audio),
        ("sound", |item| item.kind == ItemKind::Audio),
        ("models", |item| item.kind == ItemKind::Spine),
        ("images", |item| item.kind == ItemKind::Image),
        ("text", |item| item.kind == ItemKind::Text),
    ];
    for (id, test) in kinds {
        let mut matched = take(&mut members, |at| test(&items[at]) && (id != "music" || is_music(&items[at])));
        if matched.is_empty() {
            continue;
        }
        matched.sort_by(|left, right| collate::compare_natural(&items[*left].name, &items[*right].name));
        if id == "voice" {
            nodes.extend(voices(items, matched, prefix));
            continue;
        }
        let leaves = matched.into_iter().map(|at| {
            let item = &items[at];
            let title = if item.title.is_empty() { &item.name } else { &item.title };
            let title = match id {
                "models" if item.role == Some(Role::Battle) => Leaf::Battle.label(),
                "story" => figure_title(without_png(title)),
                "cg" | "background" => without_png(title).to_owned(),
                _ => title.clone(),
            };
            Node::leaf(items, at, title)
        });
        let leaves = leaves.collect();
        nodes.push(Node::row(format!("{prefix}{id}"), tab(id), distinct(items, leaves)));
    }
    nodes
}

fn figure_title(name: &str) -> String {
    match pattern!(r"(?i)^avg_npc_([0-9]+)(?:_([0-9]+))?$").captures(name) {
        Some(npc) => {
            npc.get(2).map_or(format!("NPC {}", &npc[1]), |variant| format!("NPC {} · {}", &npc[1], variant.as_str()))
        }
        None => name.to_owned(),
    }
}

/// Whether an item shows what its bundle is made for. The bundle's own textures and texts are
/// listed apart from it.
fn is_shown(item: &PreviewItem) -> bool {
    !item.bundle_object || item.object == Some(ObjectType::Sprite)
}

fn outfits_and_others(items: &[PreviewItem], members: Vec<usize>, prefix: &str, original: &str) -> Vec<Node> {
    let mut outfits = IndexMap::<&str, Vec<usize>>::new();
    let mut rest = Vec::new();
    for at in members {
        let item = &items[at];
        if Leaf::of(item).is_some() && (item.base || !item.skin.is_empty()) && is_shown(item) {
            outfits.entry(if item.base { "" } else { &item.skin }).or_default().push(at);
        } else {
            rest.push(at);
        }
    }
    let mut outfits: Vec<_> = outfits.into_iter().collect();
    outfits.sort_by_key(|(skin, _)| !skin.is_empty());
    let mut nodes: Vec<_> = outfits
        .into_iter()
        .map(|(skin, members)| {
            let name = if skin.is_empty() { original } else { skin };
            outfit(items, format!("{prefix}outfit:{skin}"), name.to_owned(), members)
        })
        .collect();
    nodes.extend(others(items, rest, prefix));
    nodes
}

/// Each bundle's own textures and texts, as the bundle holds them.
fn raw_objects(items: &[PreviewItem], members: impl Iterator<Item = usize>) -> Option<Node> {
    let mut bundles = IndexMap::<&str, Vec<usize>>::new();
    for at in members {
        if !is_shown(&items[at]) && items[at].object != Some(ObjectType::AudioClip) {
            bundles.entry(&items[at].source).or_default().push(at);
        }
    }
    let file = |source: &str| source.rsplit('/').next().unwrap_or_default().to_owned();
    let mut files = HashMap::<String, usize>::new();
    for source in bundles.keys() {
        *files.entry(file(source)).or_default() += 1;
    }
    let rows: Vec<_> = bundles
        .into_iter()
        .map(|(source, mut members)| {
            members.sort_by_key(|at| content_rank(&items[*at]));
            // Two bundles with one file name are told apart by their folders.
            let path = source.strip_prefix("game:").unwrap_or(source);
            let name = match path.rmatch_indices('/').nth(1) {
                _ if files[&file(source)] < 2 => file(source),
                Some((at, _)) => path[at + 1..].to_owned(),
                None => path.to_owned(),
            };
            let leaves = members.into_iter().map(|at| Node::leaf(items, at, items[at].name.clone()));
            Node::row(format!("bundle:{source}"), name, leaves.collect())
        })
        .collect();
    (!rows.is_empty()).then(|| Node::row(RAW, tab("raw"), rows))
}

/// The pictures that identify a Mod first, textures of effects last.
fn content_rank(item: &PreviewItem) -> usize {
    use ItemCategory as Kind;
    match item.category {
        Some(Kind::Dynamic) => 0,
        Some(Kind::Illustration) => 1,
        Some(Kind::Chibi) => 2,
        Some(Kind::StoryPortrait) => 3,
        Some(Kind::Enemy) => 4,
        Some(Kind::Summon) => 5,
        Some(Kind::Effect) => 7,
        _ => 6,
    }
}

/// The tabs of the items `includes` picks. `raw` adds each bundle's own textures and texts.
pub fn build(items: &[PreviewItem], raw: bool, includes: impl Fn(&PreviewItem) -> bool) -> Node {
    let members: Vec<_> = (0..items.len()).filter(|at| includes(&items[*at])).collect();
    let shown: Vec<_> =
        members.iter().copied().filter(|at| is_shown(&items[*at]) || items[*at].kind == ItemKind::Audio).collect();
    let mut forms: Vec<_> = shown.iter().filter_map(|at| items[*at].form).collect();
    forms.sort_unstable();
    forms.dedup();
    let mut nodes = match forms[..] {
        [] => outfits_and_others(items, shown, "", &label("original")),
        [form] => outfits_and_others(items, shown, "", &form_name(form)),
        _ => {
            let mut nodes: Vec<_> = forms
                .iter()
                .map(|form| {
                    let id = format!("form:{}", form.as_str());
                    let members = shown.iter().copied().filter(|at| items[*at].form == Some(*form)).collect();
                    let row = outfits_and_others(items, members, &format!("{id}/"), &label("original"));
                    Node::row(id, form_name(*form), row)
                })
                .collect();
            nodes.extend(others(items, shown.into_iter().filter(|at| items[*at].form.is_none()).collect(), ""));
            nodes
        }
    };
    if raw {
        nodes.extend(raw_objects(items, members.into_iter()));
    }
    nodes.retain(|node| !node.is_empty());
    Node::row("root", "", nodes)
}

/// The tabs that lead to an item, nothing when it is not in the tree.
pub fn path_to(tree: &Node, item_id: &str) -> Vec<String> {
    fn find(node: &Node, id: &str) -> Option<Vec<String>> {
        if node.item().is_some() {
            return (node.id == id).then(Vec::new);
        }
        node.children().iter().find_map(|child| {
            let mut trail = find(child, id)?;
            trail.insert(0, child.id.clone());
            Some(trail)
        })
    }
    find(tree, item_id).unwrap_or_default()
}

/// A row of tabs with the one that is open.
#[derive(Clone, Copy, Debug)]
pub struct Row<'a> {
    pub options: &'a [Node],
    pub chosen: usize,
}

impl<'a> Row<'a> {
    pub fn node(&self) -> &'a Node {
        &self.options[self.chosen]
    }
}

/// What the open tabs lead to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    Nothing,
    Item(usize),
    /// Sounds are one list instead of a tab each.
    Sounds(Vec<usize>),
}

/// The rows a path opens. A step that is missing or gone takes the first tab.
pub fn resolve<'a>(tree: &'a Node, path: &[String]) -> (Vec<Row<'a>>, Shown) {
    let mut rows = Vec::new();
    let mut node = tree;
    while let Some(first) = node.children().first() {
        let options = node.children();
        let chosen = path.get(rows.len()).and_then(|id| options.iter().position(|child| child.id == *id)).unwrap_or(0);
        node = options.get(chosen).unwrap_or(first);
        rows.push(Row { options, chosen });
    }
    let shown = node.item().map_or(Shown::Nothing, Shown::Item);
    (rows, shown)
}

/// [`resolve`] with a last row of sounds turned into their list.
pub fn open<'a>(tree: &'a Node, items: &[PreviewItem], path: &[String]) -> (Vec<Row<'a>>, Shown) {
    let (mut rows, shown) = resolve(tree, path);
    let sounds: Option<Vec<_>> = rows.last().and_then(|row| {
        row.options.iter().map(|node| node.item().filter(|at| items[*at].kind == ItemKind::Audio)).collect()
    });
    match sounds {
        Some(sounds) => {
            rows.pop();
            (rows, Shown::Sounds(sounds))
        }
        None => (rows, shown),
    }
}

/// The enabled Mods that replace an item, nothing where that is not known.
pub fn replacements_of<'a>(item: &PreviewItem, replacements: &'a Replacements) -> Option<&'a Vec<Replacement>> {
    // An empty list for the item says that this outfit or role is untouched.
    replacements.get(&item.id).or_else(|| replacements.get(&item.source.to_lowercase()))
}

/// Whether a Mod replaces something behind a tab.
pub fn is_replaced(node: &Node, items: &[PreviewItem], replacements: &Replacements) -> bool {
    match &node.content {
        Content::Item(at) => replacements_of(&items[*at], replacements).is_some_and(|mods| !mods.is_empty()),
        Content::Row(children) => children.iter().any(|child| is_replaced(child, items, replacements)),
    }
}

/// The tabs of the game as it is now: what a Mod replaces first, the rest in the game's order.
pub fn put_replaced_first(
    tree: &mut Node,
    items: &[PreviewItem],
    replacements: &Replacements,
    names: Option<&GameNames>,
) {
    match &mut tree.content {
        Content::Item(at) => {
            let item = &items[*at];
            tree.replaced = replacements_of(item, replacements).is_some_and(|mods| !mods.is_empty());
            let stem = if item.subject.is_empty() { &item.name } else { &item.subject }.to_lowercase();
            let stem = ["front_", "back_", "build_"].iter().find_map(|side| stem.strip_prefix(side)).unwrap_or(&stem);
            if let Some(name) = names.and_then(|names| names.tokens.get(stem).or_else(|| names.enemies.get(stem))) {
                tree.label.clone_from(name);
            }
        }
        Content::Row(children) => {
            for child in children.iter_mut() {
                put_replaced_first(child, items, replacements, names);
            }
            // The bundles' own contents stay behind what they are for.
            tree.replaced = children.iter().any(|child| child.replaced);
            children.sort_by_key(|child| (child.id == RAW, !child.replaced));
        }
    }
}

/// Game music comes as an intro clip and a loop clip of the same name; they play one after the
/// other.
pub fn music_pair(items: &[PreviewItem], at: usize) -> Option<[usize; 2]> {
    let parts = |item: &PreviewItem| {
        let found = pattern!(r"(?i)^(.*)_(intro|loop)(?:\.(?:wav|ogg|mp3|m4a))?$").captures(&item.name)?;
        Some((found[1].to_owned(), found[2].eq_ignore_ascii_case("intro")))
    };
    let item = items.get(at).filter(|item| item.kind == ItemKind::Audio)?;
    let (name, is_intro) = parts(item)?;
    let other = items.iter().position(|item| {
        item.kind == ItemKind::Audio && parts(item).is_some_and(|(other, intro)| other == name && intro != is_intro)
    })?;
    Some(if is_intro { [at, other] } else { [other, at] })
}

/// A line of the list of sounds.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundLine {
    pub title: String,
    pub detail: String,
    /// One clip, or an intro and the loop that follows it.
    pub parts: Vec<usize>,
    /// Seconds.
    pub length: f64,
    /// Where the loop begins, in seconds.
    pub marker: Option<f64>,
}

/// The lines for some sounds of a listing.
pub fn sound_lines(items: &[PreviewItem], sounds: &[usize]) -> Vec<SoundLine> {
    let mut paired = HashSet::new();
    let mut lines = Vec::new();
    for &at in sounds {
        if paired.contains(&at) {
            continue;
        }
        let item = &items[at];
        lines.push(match music_pair(items, at) {
            Some([intro, turn]) => {
                paired.extend([intro, turn]);
                let name = &items[intro].name;
                let title = pattern!(r"(?i)_intro(?:\.(?:wav|ogg|mp3|m4a))?$").replace(name, "").into_owned();
                SoundLine {
                    title,
                    detail: t!("arknights.preview.introLoopLine"),
                    parts: vec![intro, turn],
                    length: items[intro].length + items[turn].length,
                    marker: Some(items[intro].length),
                }
            }
            None => SoundLine {
                title: if item.title.is_empty() { item.name.clone() } else { item.title.clone() },
                detail: if item.title.is_empty() { String::new() } else { voice_number(&item.name) },
                parts: vec![at],
                length: item.length,
                marker: None,
            },
        });
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::*;

    fn items(items: Value) -> Vec<PreviewItem> {
        serde_json::from_value(items).unwrap()
    }
    fn tree(items: &[PreviewItem]) -> Node {
        build(items, false, |_| true)
    }
    fn labels(node: &Node) -> Vec<&str> {
        node.children().iter().map(|child| child.label.as_str()).collect()
    }

    #[test]
    fn outfits_come_first_by_elite_stage_then_voices_by_language() {
        let mut items = items(json!([
            { "id": "1", "kind": "audio", "name": "CN_001", "title": "任命助理", "source": "audio/sound_beta_2/voice/char_001_demo.ab" },
            { "id": "1c", "kind": "audio", "name": "CN_001", "source": "audio/sound_beta_2/voice_cn/char_001_demo.ab" },
            { "id": "2", "kind": "spine", "name": "front_char_001_demo", "role": "front", "base": true },
            { "id": "3", "kind": "spine", "name": "dyn_illust_char_001_demo_summer#1", "role": "dynamic", "skin": "Summer" },
            { "id": "4", "kind": "image", "name": "char_001_demo_2", "category": "illustration", "stage": "2", "base": true },
            { "id": "6", "kind": "image", "name": "char_001_demo_1", "category": "illustration", "stage": "1", "base": true },
            { "id": "7", "kind": "image", "name": "illust_char_001_demo_summer#1.png", "category": "illustration", "skin": "Summer" },
            { "id": "8", "kind": "image", "name": "illust_char_001_demo_summer#1b.png", "category": "illustration", "skin": "Summer" },
            { "id": "5", "kind": "audio", "name": "m_bat_demo_loop", "source": "music/m_bat_demo.ab" }
        ]));
        let shown = tree(&items);
        assert_eq!(labels(&shown), ["原皮", "Summer", "日语", "中文", "音乐"]);
        assert_eq!(labels(&shown.children()[0]), ["立绘 · 默认", "立绘 · 精二", "战斗·正面"]);
        // Two pictures of one kind are told apart by how their names end.
        assert_eq!(labels(&shown.children()[1]), ["立绘 · #1", "立绘 · #1b", "动态立绘"]);
        assert_eq!(resolve(&shown, &["outfit:Summer".into(), "stale".into()]).1, Shown::Item(6));
        assert_eq!(open(&shown, &items, &path_to(&shown, "1c")).1, Shown::Sounds(vec![1]));
        assert_eq!(resolve(&shown, &path_to(&shown, "missing")).1, Shown::Item(5));
        assert_eq!(sound_lines(&items, &[1])[0].title, "CN_001");
        // An operator with forms gets one more row outside the outfits.
        items[2].form = Some(Form::Caster);
        items[4].form = Some(Form::Warrior);
        let forms = build(&items, false, |item| item.form.is_some());
        assert_eq!(labels(&forms), ["术士", "近卫"]);
    }

    #[test]
    fn a_battle_model_without_sides_stays_with_the_artwork_of_its_outfit() {
        let items = items(json!([
            { "id": "battle", "kind": "spine", "role": "battle", "category": "chibi", "skin": "升华", "name": "char_1012_skadi2_boc#4" },
            { "id": "art", "kind": "image", "category": "illustration", "skin": "升华", "name": "char_1012_skadi2_boc#4" },
            { "id": "base", "kind": "spine", "role": "build", "category": "chibi", "skin": "升华", "name": "char_1012_skadi2_boc#4" }
        ]));
        let tree = tree(&items);
        assert_eq!(labels(&tree), ["升华"]);
        assert_eq!(labels(&tree.children()[0]), ["立绘", "战斗小人", "基建"]);
    }

    #[test]
    fn a_home_theme_opens_on_its_banner_with_its_pieces_in_one_gallery() {
        let picture = |id: &str, name: &str, category: &str| json!({ "id": id, "kind": "image", "name": name, "category": category, "bundle": "arts/ui/hometheme/[uc]tm_hunter_1.ab" });
        let mut values: Vec<_> = (0..30).map(|at| picture(&at.to_string(), &at.to_string(), "other")).collect();
        values.push(picture("button", "btn_battle", "other"));
        let pieces = items(values.clone().into());
        assert_eq!(resolve(&tree(&pieces), &[]).1, Shown::Item(30));
        values.push(picture("icon", "tm_hunter_1", "themeIcon"));
        values.push(picture("banner", "tm_hunter_1", "themePreview"));
        let tree = tree(&items(values.into()));
        assert_eq!(resolve(&tree, &[]).1, Shown::Item(32));
        assert_eq!(labels(&tree), ["主题预览", "主题图标", "界面素材"]);
        assert!(tree.children()[2].children().iter().all(|node| node.picture));
    }

    #[test]
    fn story_pictures_have_tabs_of_their_own() {
        let items = items(json!([
            { "id": "p", "kind": "portrait", "name": "avg_npc_083_2" },
            { "id": "q", "kind": "image", "name": "avg_npc_085.png", "category": "storyPortrait" },
            { "id": "a", "kind": "image", "name": "avg_0_1.png", "category": "cg" },
            { "id": "b", "kind": "image", "name": "bg_0_am.png", "category": "background" },
            { "id": "r", "kind": "image", "name": "raw", "type": "Texture2D", "bundleObject": true, "source": "a/b.ab" }
        ]));
        assert_eq!(labels(&tree(&items)), ["剧情立绘", "剧情 CG", "背景"]);
        assert_eq!(labels(&tree(&items).children()[0]), ["NPC 083 · 2", "NPC 085"]);
        let raw = build(&items, true, |_| true);
        assert_eq!(raw.children()[3].children()[0].label, "b.ab");
    }

    #[test]
    fn recordings_stay_with_their_outfit_and_form() {
        let clip = |id: &str, stem: &str, form: &str, skin: &str| json!({ "id": id, "kind": "audio", "name": "CN_001", "form": form, "skin": skin, "source": format!("audio/sound_beta_2/voice/{stem}.ab") });
        let items = items(json!([
            clip("c", "char_002_amiya", "caster", ""),
            clip("g", "char_1001_amiya2", "warrior", ""),
            clip("s", "char_1001_amiya2_sale#16", "warrior", "于万千宇宙之中")
        ]));
        let mut tree = tree(&items);
        let names: Vec<_> = tree.children().iter().flat_map(labels).collect();
        assert_eq!(names, ["术士 日语", "近卫 日语", "近卫 日语 · 于万千宇宙之中"]);
        let replacement = Replacement { character_name: "阿米娅".into(), mod_name: "Voice".into(), key: None };
        let mut changes = Replacements::from([(items[2].source.clone(), vec![replacement])]);
        assert!(!is_replaced(&tree.children()[0], &items, &changes));
        assert!(is_replaced(&tree.children()[1], &items, &changes));
        put_replaced_first(&mut tree, &items, &changes, None);
        assert!(tree.replaced && tree.children()[0].replaced);
        assert_eq!(resolve(&tree, &[]).0[1].node().items(), [2]);
        let mut first = Vec::new();
        tree.collect_items(&mut first, 1);
        assert_eq!(first, [2]);
        // An item that is said to be untouched counts before its bundle.
        changes.insert("s".into(), Vec::new());
        assert!(!is_replaced(&tree, &items, &changes));
        put_replaced_first(&mut tree, &items, &changes, None);
        assert!(!tree.replaced);
    }

    #[test]
    fn an_intro_and_its_loop_are_one_line() {
        let items = items(json!([
            { "id": "i", "kind": "audio", "name": "m_bat_demo_intro", "length": 3 },
            { "id": "l", "kind": "audio", "name": "m_bat_demo_loop", "length": 40 },
            { "id": "v", "kind": "audio", "name": "CN_001", "title": "问候" },
            { "id": "x", "kind": "audio", "name": "m_bat_other_loop.ogg" }
        ]));
        assert_eq!((music_pair(&items, 0), music_pair(&items, 1)), (Some([0, 1]), Some([0, 1])));
        let lines = sound_lines(&items, &[0, 1, 2, 3]);
        assert_eq!(
            lines.iter().map(|line| line.title.as_str()).collect::<Vec<_>>(),
            ["m_bat_demo", "问候", "m_bat_other_loop.ogg"]
        );
        assert_eq!((lines[0].length, lines[0].marker, lines[1].detail.as_str()), (43., Some(3.), "#001"));
    }
}
