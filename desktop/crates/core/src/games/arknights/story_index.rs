//! What the game's scripts show in which story, and the game's own names of things.
//!
//! The tools read it once per version of the game and of the tools. The result is kept in
//! `Manager/cache/arknights/story-index-v1.json`.

use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    fs,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
};

use indexmap::IndexMap;

use super::{
    appearance::{Subject, SubjectCategory},
    art, files,
    resource_groups::{BundlePart, logical_key},
    service, stat,
};
use crate::{
    json_store,
    mods::store,
    prelude::*,
    support::{collate, hash, js},
};

/// The stories each picture of an album appears in, by the texture's name.
pub type Album = IndexMap<String, Vec<String>>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoryCatalogue {
    pub stories: IndexMap<String, Story>,
    /// By bundle.
    pub refs: IndexMap<String, StoryRef>,
    /// By bundle.
    pub albums: IndexMap<String, Album>,
    /// By bundle: titles of stories and how often each one shows it.
    pub titles: IndexMap<String, IndexMap<String, u32>>,
    pub names: GameNames,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StoryKind {
    Main,
    Activity,
    Rogue,
    Record,
    #[default]
    #[serde(other)]
    Other,
}

impl StoryKind {
    pub const ALL: [Self; 5] = [Self::Main, Self::Activity, Self::Rogue, Self::Record, Self::Other];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Activity => "activity",
            Self::Rogue => "rogue",
            Self::Record => "record",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Story {
    pub id: String,
    pub title: String,
    pub kind: StoryKind,
    /// Its place among the stories of its kind. Without one it comes last.
    pub order: Option<f64>,
}

/// Where a bundle is shown and whose portrait it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoryRef {
    pub story_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portrait_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operator_id: Option<String>,
}

/// The game's names, by the file or id each table is about.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameNames {
    pub namecards: IndexMap<String, String>,
    pub themes: IndexMap<String, String>,
    pub home_backgrounds: IndexMap<String, String>,
    pub music: IndexMap<String, String>,
    pub tokens: IndexMap<String, String>,
    pub enemies: IndexMap<String, String>,
    pub operators: IndexMap<String, OperatorName>,
    pub bundles: IndexMap<String, String>,
    /// What a bundle holds when it is more than one thing.
    pub members: IndexMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OperatorName {
    pub name: String,
    pub en: String,
    pub rarity: u8,
    pub profession: String,
}

/// What is known without waiting.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// Identifies the version of the game and of the tools, empty without a game.
    pub key: String,
    pub index: Option<Arc<StoryCatalogue>>,
}

/// One version of the catalogue, read by whoever asks first. The others wait for it.
struct Reading {
    game: PathBuf,
    key: String,
    result: OnceLock<Option<Arc<StoryCatalogue>>>,
}

static CURRENT: Mutex<Option<Arc<Reading>>> = Mutex::new(None);

fn current() -> MutexGuard<'static, Option<Arc<Reading>>> {
    CURRENT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The game and what identifies its version. Nothing without a game.
fn version() -> Option<(PathBuf, String)> {
    let game = service::paths().game.filter(|game| game.exists())?;
    let stamps = ["PersistentData/Bundles", "StreamingAssets/AB/Windows"].map(|folder| {
        let list = game.with_file_name("Arknights_Data").join(folder).join("hot_update_list.json");
        let stat = stat::read(&list).ok().flatten()?;
        Some(format!("{}/{}/{}/{}", stat.file, stat.size, stat.modified_ns, stat.changed_ns))
    });
    let identity = json!([game.to_string_lossy().to_lowercase(), stamps[0], stamps[1], service::tools_stamp()]);
    let key = hash::sha256(js::stringify(&identity))[..20].to_owned();
    Some((game, key))
}

fn cache_file(game: &Path) -> Result<PathBuf> {
    let file = store::directory().join("cache").join("arknights").join("story-index-v1.json");
    files::assert_outside_game(&file, Some(game))?;
    Ok(file)
}

/// The kept file. `data` is the catalogue as text and `hash` its digest.
#[derive(Serialize, Deserialize)]
struct Record {
    key: String,
    hash: String,
    data: String,
}

/// A missing, incomplete or outdated file is as good as none.
fn load(file: &Path, key: &str) -> Option<StoryCatalogue> {
    let record: Record = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    if record.key != key || hash::sha256(&record.data) != record.hash {
        return None;
    }
    serde_json::from_str(&record.data).ok()
}

fn save(file: &Path, key: &str, data: &Value) -> Result<()> {
    let data = js::stringify(data);
    let record = Record { key: key.to_owned(), hash: hash::sha256(&data), data };
    json_store::write(file, &record)
}

impl Reading {
    fn kept(&self) -> Option<Arc<StoryCatalogue>> {
        cache_file(&self.game).ok().and_then(|file| load(&file, &self.key)).map(Arc::new)
    }

    fn ask(&self) -> Result<Arc<StoryCatalogue>> {
        let mut answer = service::run_worker(&json!({ "action": "story-image-titles", "gamePath": self.game }), None)?;
        // Tools from before the index only count titles.
        let data: Map<String, Value> = ["stories", "refs", "albums", "titles", "names"]
            .into_iter()
            .map(|field| (field.to_owned(), Some(answer[field].take()).filter(Value::is_object).unwrap_or_else(|| json!({}))))
            .collect();
        let data = Value::Object(data);
        let catalogue = StoryCatalogue::deserialize(&data)?;
        ensure!(version().is_some_and(|(_, key)| key == self.key), "the game changed while its stories were read");
        if !catalogue.stories.is_empty()
            && !catalogue.refs.is_empty()
            && let Err(error) = cache_file(&self.game).and_then(|file| save(&file, &self.key, &data))
        {
            warn!("the story index was not kept: {error:#}");
        }
        Ok(Arc::new(catalogue))
    }
}

/// The reading for the current version of the game, begun when there is none.
fn reading() -> Option<Arc<Reading>> {
    let (game, key) = version()?;
    let mut current = current();
    if let Some(reading) = current.as_ref().filter(|reading| reading.key == key) {
        return Some(reading.clone());
    }
    Some(current.insert(Arc::new(Reading { game, key, result: OnceLock::new() })).clone())
}

pub fn snapshot() -> Snapshot {
    let key = version().map(|(_, key)| key).unwrap_or_default();
    let current = current().clone().filter(|reading| reading.key == key);
    Snapshot { key, index: current.and_then(|reading| reading.result.get().cloned().flatten()) }
}

/// Makes a kept catalogue available to [`snapshot`]. Without one the tools read it in the
/// background.
pub fn prepare() {
    let Some(reading) = reading().filter(|reading| reading.result.get().is_none()) else { return };
    match reading.kept() {
        Some(kept) => {
            let _ = reading.result.set(Some(kept));
        }
        None => task::detach("story-index", || {
            read();
        }),
    }
}

/// The catalogue, read by the tools when there is none for this version of the game. Callers at
/// the same time share one reading. Empty without a game or when the tools fail.
pub fn read() -> Arc<StoryCatalogue> {
    let Some(reading) = reading() else { return Arc::default() };
    let result = reading.result.get_or_init(|| {
        reading.kept().or_else(|| match reading.ask() {
            Ok(catalogue) => Some(catalogue),
            Err(error) => {
                warn!("the game's stories were not read: {error:#}");
                None
            }
        })
    });
    if let Some(catalogue) = result {
        return catalogue.clone();
    }
    // The next caller tries again.
    let mut current = current();
    if current.as_ref().is_some_and(|current| Arc::ptr_eq(current, &reading)) {
        *current = None;
    }
    Arc::default()
}

/// The order stories are listed in: by kind, by their place in it, then by id.
pub fn compare_stories(left: &Story, right: &Story) -> Ordering {
    let place = |story: &Story| story.order.unwrap_or(f64::INFINITY);
    left.kind
        .cmp(&right.kind)
        .then_with(|| place(left).total_cmp(&place(right)))
        .then_with(|| collate::compare_numeric(&left.id, &right.id))
}

/// Where the resources a version supplies of a bundle are shown. An album is shown in many
/// stories, but a version that has some of its pictures only in theirs.
pub fn story_ref(index: &StoryCatalogue, key: &str, targets: &[String]) -> StoryRef {
    let bundle = logical_key(key).unwrap_or_default();
    let Some(images) = index.albums.get(&bundle).filter(|_| !targets.is_empty()) else {
        return index.refs.get(&bundle).cloned().unwrap_or_default();
    };
    let shown: HashSet<&String> = targets.iter().flat_map(|target| album_stories(images, target)).collect();
    let mut stories: Vec<&Story> = shown.into_iter().filter_map(|id| index.stories.get(id)).collect();
    stories.sort_by(|left, right| compare_stories(left, right));
    StoryRef { story_ids: stories.into_iter().map(|story| story.id.clone()).collect(), ..Default::default() }
}

/// The stories a picture of an album appears in. A mask appears where its picture does.
pub fn album_stories<'a>(images: &'a Album, target: &str) -> &'a [String] {
    let name = art::texture_name(target);
    images.get(&name).or_else(|| images.get(art::without_mask(&name))).map(Vec::as_slice).unwrap_or_default()
}

/// [`story_ref`] of every story subject of a Mod, by the subject's key.
pub fn subject_refs(index: &StoryCatalogue, subjects: &[Subject], bundles: &[BundlePart]) -> IndexMap<String, StoryRef> {
    let mut targets = HashMap::<String, Vec<String>>::new();
    for part in bundles {
        if index.albums.contains_key(&part.bundle) {
            targets.entry(part.bundle.clone()).or_default().extend(part.targets.iter().cloned());
        }
    }
    subjects
        .iter()
        .filter(|subject| matches!(subject.category, SubjectCategory::Story | SubjectCategory::Cg))
        .map(|subject| {
            let own = logical_key(&subject.key).and_then(|bundle| targets.get(&bundle));
            (subject.key.clone(), story_ref(index, &subject.key, own.map(Vec::as_slice).unwrap_or_default()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALBUM: &str = "avg/imgs/avg_img_20_0.ab";
    const PORTRAIT: &str = "avg/characters/avg_1013_spchen_1.ab";

    fn catalogue() -> StoryCatalogue {
        serde_json::from_value(json!({
            "stories": {
                "act12side": { "id": "act12side", "kind": "activity", "order": 12, "title": "多索雷斯假日" },
                "act32side": { "id": "act32side", "kind": "activity", "order": 32, "title": "水晶箭行动" },
                "story_chen2_set_1": { "id": "story_chen2_set_1", "kind": "record", "title": "假日威龙陈 · 归属" }
            },
            "refs": {
                ALBUM: { "storyIds": [] },
                PORTRAIT: { "storyIds": ["act12side", "story_chen2_set_1"], "portraitId": "avg_1013_spchen_1", "operatorId": "char_1013_chen2" }
            },
            "albums": { ALBUM: { "20_i00": ["act12side"], "20_i01": ["act12side", "act32side"], "20_i03": ["story_chen2_set_1", "act12side", "gone"] } }
        }))
        .unwrap()
    }

    #[test]
    fn a_version_is_shown_where_its_own_pictures_are() {
        let index = catalogue();
        let shown = |names: &[&str]| {
            let targets: Vec<_> = names.iter().map(|name| format!("avg_img_20_0__texture_{name}.png")).collect();
            story_ref(&index, ALBUM, &targets).story_ids
        };
        assert_eq!(shown(&["20_i00"]), ["act12side"]);
        assert_eq!(shown(&["20_i03", "20_i01__binding_1a2b3c4d5e6f", "20_i00"]), ["act12side", "act32side", "story_chen2_set_1"]);
        assert!(shown(&["unknown"]).is_empty() && shown(&[]).is_empty());
        let subject = |key: &str, category| Subject { key: key.into(), category, ..Default::default() };
        let tagged = "AVG/IMGS/AVG_IMG_20_0.ABC123.AB";
        let subjects =
            [subject(tagged, SubjectCategory::Cg), subject(PORTRAIT, SubjectCategory::Story), subject("ui", SubjectCategory::Interface)];
        let part = BundlePart { bundle: ALBUM.into(), targets: vec!["avg_img_20_0__texture_20_i03[alpha].png".into()], ..Default::default() };
        let refs = subject_refs(&index, &subjects, &[part]);
        assert_eq!(refs[tagged].story_ids, ["act12side", "story_chen2_set_1"]);
        assert_eq!(refs[PORTRAIT].operator_id.as_deref(), Some("char_1013_chen2"));
        assert_eq!(refs.len(), 2);
    }

    #[test]
    fn a_kept_catalogue_is_used_only_whole_and_for_its_version() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("cache/story-index-v1.json");
        save(&file, "one", &serde_json::to_value(catalogue()).unwrap()).unwrap();
        assert_eq!(load(&file, "one"), Some(catalogue()));
        assert_eq!(load(&file, "two"), None);
        let text = fs::read_to_string(&file).unwrap();
        fs::write(&file, text.replace("水晶箭行动", "水晶")).unwrap();
        assert_eq!(load(&file, "one"), None);
        fs::write(&file, "{").unwrap();
        assert_eq!(load(&file, "one"), None);
    }
}
