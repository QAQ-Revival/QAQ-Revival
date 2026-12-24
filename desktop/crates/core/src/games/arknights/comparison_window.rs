//! Two versions of a part side by side, in a window of its own.

use std::{
    collections::HashSet,
    sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError},
};

use indexmap::IndexMap;

use super::{
    files,
    preview::{self, ExtractRequest, ItemKind, PreviewItem, PreviewSource, Priority, Role},
    resource_groups::{Resource, bundle_of, group_resources, selection_key},
    service,
};
use crate::{error::anyhow, prelude::*};

/// A version of a part in the library.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComparedVersion {
    pub character_name: String,
    pub mod_name: String,
    /// The Mod's name when empty.
    pub title: String,
}

#[derive(Clone, Debug, Default)]
pub struct ComparisonRequest {
    /// The part.
    pub key: String,
    /// The operator the part is of. The game's own version is then read from the operator's
    /// files, otherwise from the bundle.
    pub character_name: Option<String>,
    /// The game's own version follows after these.
    pub versions: Vec<ComparedVersion>,
    /// Indexes of the two sides at the start, the first two when missing.
    pub initial: Option<[usize; 2]>,
    /// Compares the second side with itself, before and after high resolution.
    pub quality: bool,
    pub title: String,
}

/// Sizes of the pictures an import was compared by: existing and incoming.
pub type ReviewSizes = Vec<[[u32; 2]; 2]>;

#[derive(Clone, Debug)]
pub struct ComparisonInfo {
    pub title: String,
    /// One per version, the game's own last.
    pub titles: Vec<String>,
    pub initial: [usize; 2],
    pub quality: bool,
    /// Set when an import waits for the answer.
    pub review: Option<ReviewSizes>,
}

/// Which of two pictures of one outfit an item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plate {
    Main,
    /// The cropped copy.
    Companion,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ComparedItem {
    pub name: String,
    pub role: Option<Role>,
    pub kind: ItemKind,
    pub plate: Option<Plate>,
}

impl ComparedItem {
    /// The item of the other side that shows the same: the model of the same role, the picture of
    /// the same name, or the only one that is the same kind of copy.
    pub fn counterpart(&self, others: &[Self]) -> Option<usize> {
        let same = |other: &Self| match self.kind {
            ItemKind::Spine => other.role == self.role,
            _ => other.name == self.name,
        };
        let same = others.iter().position(|other| other.kind == self.kind && same(other));
        same.or_else(|| {
            let plate = self.plate?;
            let mut copies = others.iter().enumerate().filter(|(_, other)| other.kind == self.kind && other.plate == Some(plate));
            copies.next().filter(|_| copies.next().is_none()).map(|(at, _)| at)
        })
    }

    /// The items two sides open with: the first pair, small figures before artwork.
    pub fn first_pair(left: &[Self], right: &[Self]) -> [usize; 2] {
        let rank = |item: &Self| match item.role {
            Some(Role::Front) => 0,
            Some(Role::Build) => 1,
            Some(Role::Dynamic) => 2,
            Some(Role::Back) => 4,
            _ if item.plate == Some(Plate::Companion) => 5,
            _ => 3,
        };
        let mut order: Vec<usize> = (0..left.len()).collect();
        order.sort_by_key(|at| rank(&left[*at]));
        order.into_iter().find_map(|at| Some([at, left[at].counterpart(right)?])).unwrap_or_default()
    }
}

/// Files of one side.
#[derive(Clone, Debug, PartialEq)]
pub enum ComparedContent {
    Image(PathBuf),
    /// A model for [`super::view::spine_model`].
    Model(PathBuf),
}

/// How the files of two versions differ.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PartDifference {
    pub files: usize,
    pub different: usize,
    pub same_plate: bool,
    pub changes: Vec<FileDifference>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FileDifference {
    pub name: String,
    /// `base` or `other`: only that side has the file.
    pub only: Option<String>,
    pub sizes: Option<[[u32; 2]; 2]>,
    /// Pixels that differ.
    pub changed: u64,
    /// The largest difference of a channel.
    pub peak: u32,
    /// Where a small local edit is.
    pub at: Option<[u32; 2]>,
    /// The difference is spread like the noise of another encoder.
    pub noise: bool,
}

/// Versions that look alike.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PreviewGroup {
    /// The index of the version the others look like.
    pub base: usize,
    pub others: Vec<GroupMember>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GroupMember {
    pub index: usize,
    #[serde(rename = "match")]
    pub similarity: Similarity,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Similarity {
    Same,
    Near,
    Resized,
    Coverage,
    Repacked,
    #[default]
    #[serde(other)]
    Other,
}

/// One side a comparison can show.
struct Side {
    source: PreviewSource,
    /// High resolution or the original pixels; the user's setting when missing.
    enhance: Option<bool>,
    /// The key of the listing and its items of the part, once they were asked for.
    listed: Mutex<Option<(String, Vec<PreviewItem>)>>,
}

struct Session {
    info: ComparisonInfo,
    part: String,
    sides: Vec<Side>,
}

/// A comparison a window shows. It can only ask for the versions and items its opener chose.
#[derive(Clone)]
pub struct Comparison(Arc<Session>);

fn invalid() -> Error {
    anyhow!(t!("arknights.errors.invalidPath"))
}

fn shortened(text: &str) -> String {
    text.chars().take(300).collect()
}

impl Comparison {
    pub fn open(request: ComparisonRequest) -> Result<Self> {
        Self::prepare(request, None)
    }

    fn prepare(request: ComparisonRequest, review: Option<ReviewSizes>) -> Result<Self> {
        let ComparisonRequest { key, character_name, versions, initial, quality, title } = request;
        let part = selection_key(&key).ok_or_else(invalid)?;
        ensure!((!versions.is_empty() || quality) && versions.len() <= 128, invalid());
        let mut sides: Vec<(String, PreviewSource)> = versions
            .into_iter()
            .map(|ComparedVersion { character_name, mod_name, title }| {
                let title = shortened(if title.is_empty() { &mod_name } else { &title });
                (title, PreviewSource::Mod { character_name, mod_name })
            })
            .collect();
        let original = match character_name.filter(|name| !name.is_empty()) {
            Some(character_name) => PreviewSource::Game { character_name, effective: false },
            None => PreviewSource::Bundle { bundle: bundle_of(&part).ok_or_else(invalid)?, effective: false },
        };
        sides.push((t!("arknights.parts.gameVersion"), original));
        let initial = initial.unwrap_or([0, 1]);
        ensure!(initial.iter().all(|at| *at < sides.len()), invalid());
        let (titles, sides): (Vec<_>, Vec<_>) = if quality {
            let (title, source) = &sides[initial[1]];
            [("before", false), ("after", true)]
                .map(|(name, enhance)| {
                    let title = format!("{} · {title}", t!(format!("arknights.visual.{name}")));
                    (title, Side { source: source.clone(), enhance: Some(enhance), listed: Mutex::default() })
                })
                .into_iter()
                .unzip()
        } else {
            let in_use = |at: usize| review.is_none() && at == initial[0];
            // An import is compared by the pixels it brings.
            let enhance = review.is_some().then_some(false);
            let sides = sides.into_iter().enumerate().map(|(at, (title, source))| {
                let title = if in_use(at) { format!("{} · {title}", t!("arknights.parts.inUse")) } else { title };
                (title, Side { source, enhance, listed: Mutex::default() })
            });
            sides.unzip()
        };
        let initial = if quality { [0, 1] } else { initial };
        let info = ComparisonInfo { title: shortened(&title), titles, initial, quality, review };
        Ok(Self(Arc::new(Session { info, part, sides })))
    }

    pub fn info(&self) -> &ComparisonInfo {
        &self.0.info
    }

    fn side(&self, version: usize) -> Result<&Side> {
        self.0.sides.get(version).ok_or_else(invalid)
    }

    /// The pictures and models a version has of the part.
    pub fn items(&self, version: usize) -> Result<Vec<ComparedItem>> {
        let side = self.side(version)?;
        let mut listing = preview::open_for(&side.source, Priority::User, true)?;
        let shown = |item: &PreviewItem| matches!(item.kind, ItemKind::Image | ItemKind::Portrait | ItemKind::Spine);
        let items = std::mem::take(&mut listing.items);
        let items: Vec<_> = items.into_iter().filter(|item| shown(item) && listing.in_part(item, &self.0.part)).collect();
        let plates: HashSet<&str> = items.iter().map(|item| item.companion_of.as_str()).filter(|id| !id.is_empty()).collect();
        let found = items.iter().map(|item| ComparedItem {
            name: item.name.clone(),
            role: item.role,
            kind: item.kind,
            plate: if !item.companion_of.is_empty() {
                Some(Plate::Companion)
            } else {
                plates.contains(item.id.as_str()).then_some(Plate::Main)
            },
        });
        let found = found.collect();
        *side.listed.lock().unwrap_or_else(PoisonError::into_inner) = Some((listing.key, items));
        Ok(found)
    }

    /// Unpacks one item of [`Comparison::items`].
    pub fn load(&self, version: usize, item: usize) -> Result<ComparedContent> {
        let side = self.side(version)?;
        let (key, id) = {
            let listed = side.listed.lock().unwrap_or_else(PoisonError::into_inner);
            let (key, items) = listed.as_ref().ok_or_else(invalid)?;
            (key.clone(), items.get(item).ok_or_else(invalid)?.id.clone())
        };
        let mut request = ExtractRequest::new(side.source.clone(), key, vec![id.clone()]);
        request.enhance = side.enhance;
        let files = preview::extract(&request)?.remove(&id).ok_or_else(invalid)?;
        if let Some(error) = &files.error {
            bail!("{error}");
        }
        let figure = files.variants.first().map(|figure| &figure.image);
        let content = match (&files.model, files.image.as_ref().or(figure)) {
            (Some(model), _) => ComparedContent::Model(files.path(model)),
            (None, Some(image)) => ComparedContent::Image(files.path(image)),
            (None, None) => return Err(invalid()),
        };
        let (ComparedContent::Model(file) | ComparedContent::Image(file)) = &content;
        files::assert_no_links(file)?;
        Ok(content)
    }

    /// Compares the files of two versions of the library.
    pub fn details(&self, left: usize, right: usize) -> Result<PartDifference> {
        ensure!(!self.0.info.quality, invalid());
        let sources = [self.side(left)?, self.side(right)?].map(|side| match &side.source {
            PreviewSource::Mod { character_name, mod_name } => {
                Some(ComparedVersion { character_name: character_name.clone(), mod_name: mod_name.clone(), title: String::new() })
            }
            _ => None,
        });
        let [Some(left), Some(right)] = sources else { return Err(invalid()) };
        let (inputs, _) = part_inputs(&self.0.part, &[left, right])?;
        let mut answer = service::run_worker(&json!({ "action": "compare-parts", "versions": inputs }), None)?;
        Ok(serde_json::from_value(answer["results"][0].take())?)
    }
}

/// The files of each version that belong to a part, and names for their present contents.
fn part_inputs(part: &str, versions: &[ComparedVersion]) -> Result<(Vec<Value>, Vec<String>)> {
    ensure!((2..=64).contains(&versions.len()), invalid());
    let library = service::paths().library;
    let describe = |version: &ComparedVersion| {
        let folder = service::resolve_mod(&version.character_name, &version.mod_name)?;
        let (request, stamp) = preview::describe_folder(&folder, &library)?;
        let bindings = request.get("bindings").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        let resources: Vec<Resource<'_>> = bindings
            .iter()
            .map(|own| Resource {
                bundle: own["bundle"].as_str().unwrap_or_default(),
                target: own["target"].as_str().unwrap_or_default(),
                aliases: &[],
            })
            .collect();
        let group = group_resources(&resources).into_iter().find(|group| group.key == part);
        let group = group.with_context(|| t!("arknights.errors.changed"))?;
        let own: Vec<&Value> = group.resources.iter().map(|at| &bindings[*at]).collect();
        Ok((json!({ "source": folder, "bindings": own }), stamp))
    };
    Ok(versions.iter().map(describe).collect::<Result<Vec<_>>>()?.into_iter().unzip())
}

/// Shows an import beside the version it resembles. Blocks until the user answers, and returns
/// whether to keep the import.
pub trait ReviewHost: Send + Sync {
    fn review(&self, comparison: Comparison) -> bool;
}

static REVIEW_HOST: OnceLock<Box<dyn ReviewHost>> = OnceLock::new();

pub fn set_review_host(host: impl ReviewHost + 'static) {
    let _ = REVIEW_HOST.set(Box::new(host));
}

/// Asks whether to keep an import that resembles a version of the library or the game. Fails
/// without a window to ask in.
pub fn review_import(request: ComparisonRequest, sizes: ReviewSizes) -> Result<bool> {
    let host = REVIEW_HOST.get().ok_or_else(invalid)?;
    Ok(host.review(Comparison::prepare(request, Some(sizes))?))
}

/// Which of the versions of a part look alike. Nothing for kinds that are not compared. Kept
/// until a file or the order of the versions changes.
pub fn group_previews(key: &str, versions: &[ComparedVersion]) -> Result<Vec<PreviewGroup>> {
    type Known = Mutex<IndexMap<String, Vec<PreviewGroup>>>;
    static KNOWN: LazyLock<Known> = LazyLock::new(Mutex::default);
    let part = selection_key(key).ok_or_else(invalid)?;
    let kind = if part.starts_with("avg/characters/") { "story" } else { part.split("::").nth(1).unwrap_or_default() };
    let (inputs, stamps) = part_inputs(&part, versions)?;
    if !["illustration", "dynamic", "base", "battle", "story"].contains(&kind) {
        return Ok(Vec::new());
    }
    let id = json!([part, stamps]).to_string();
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(groups) = known().get(&id) {
        return Ok(groups.clone());
    }
    let request = json!({ "action": "group-previews", "versions": inputs, "kind": kind });
    let mut answer = service::run_worker(&request, None)?;
    let groups: Vec<PreviewGroup> = serde_json::from_value(answer["groups"].take())?;
    let mut known = known();
    known.insert(id, groups.clone());
    if known.len() > 96 {
        known.shift_remove_index(0);
    }
    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(initial: Option<[usize; 2]>, quality: bool) -> ComparisonRequest {
        let version = |name: &str| ComparedVersion { character_name: "澄闪".into(), mod_name: name.into(), title: String::new() };
        ComparisonRequest {
            key: "skinpack/char_377_gdglow.ab::battle::char_377_gdglow_snow#5".into(),
            versions: vec![version("A"), version("B")],
            initial,
            quality,
            ..Default::default()
        }
    }

    #[test]
    fn the_game_follows_the_versions_and_the_one_in_use_is_named() {
        let comparison = Comparison::open(request(Some([1, 2]), false)).unwrap();
        let titles = &comparison.info().titles;
        assert_eq!((titles.len(), titles[0].as_str()), (3, "A"));
        assert!(titles[1].ends_with(" · B") && titles[1] != "B");
        let bundle = "skinpack/char_377_gdglow.ab".to_owned();
        assert_eq!(comparison.0.sides[2].source, PreviewSource::Bundle { bundle, effective: false });
        assert!(Comparison::open(request(Some([0, 3]), false)).is_err());
        assert!(comparison.items(3).is_err() && comparison.load(0, 0).is_err());
    }

    #[test]
    fn sides_open_with_what_both_show() {
        let item = |name: &str, role, plate| ComparedItem {
            name: name.into(),
            role,
            kind: if role.is_some() { ItemKind::Spine } else { ItemKind::Image },
            plate,
        };
        let left = [
            item("a", None, Some(Plate::Main)),
            item("ab", None, Some(Plate::Companion)),
            item("back_a", Some(Role::Back), None),
            item("build_a", Some(Role::Build), None),
        ];
        let right = [item("b", None, Some(Plate::Main)), item("bb", None, Some(Plate::Companion)), item("back_b", Some(Role::Back), None)];
        assert_eq!(ComparedItem::first_pair(&left, &right), [0, 0]);
        assert_eq!(left[1].counterpart(&right), Some(1));
        assert_eq!(left[3].counterpart(&right), None);
        assert_eq!(ComparedItem::first_pair(&left[2..], &right), [0, 2]);
    }

    #[test]
    fn quality_compares_one_version_with_itself() {
        let comparison = Comparison::open(request(Some([0, 1]), true)).unwrap();
        assert_eq!((comparison.info().initial, comparison.info().titles.len()), ([0, 1], 2));
        let sides: Vec<_> = comparison.0.sides.iter().map(|side| (&side.source, side.enhance)).collect();
        assert_eq!(sides[0].0, sides[1].0);
        assert_eq!((sides[0].1, sides[1].1), (Some(false), Some(true)));
        assert!(comparison.details(0, 1).is_err());
    }
}
