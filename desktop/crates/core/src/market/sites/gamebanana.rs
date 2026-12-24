//! GameBanana's API.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::{Duration, Instant},
};

use regex::Regex;
use url::{Url, form_urlencoded};

use super::{
    content::{ListRequest, PostPage},
    definitions::{Game, Source, game, safe_web_url},
    fetch::{self, Ask, Reply},
    post::{BananaDetails, FileScan, Post, PostFile, PostImage, PostRef, ScanStatus},
    rich_text::{Reader, RichText, read_html},
    sessions,
    shared::Shared,
    verification::verify_required,
};
use crate::{
    characters::{catalog, images},
    market::{
        archive_media::allowed_file_url,
        lenient::{as_count as number, as_text},
    },
    prelude::*,
};

const SITE: &str = "https://gamebanana.com";
const API: &str = "https://gamebanana.com/apiv13/";
const PER_PAGE: usize = 24;
/// A page that filtering thinned out is topped up from the next ones, with at most this many requests.
const FILL_REQUESTS: usize = 5;
/// Category trees change rarely.
const KEEP_CATEGORIES: Duration = Duration::from_secs(30 * 60);
/// Update notes and comments are asked for again whenever a post is opened.
const KEEP_NOTES: Duration = Duration::from_secs(60);
const TIMEOUT: Duration = Duration::from_secs(30);

/// Sort orders of a list; the first is what the site uses when none is given.
pub const SORTS: [&str; 11] = [
    "Generic_NewAndUpdated",
    "Generic_Newest",
    "Generic_LatestUpdated",
    "Generic_MostLiked",
    "Generic_MostViewed",
    "Generic_MostDownloaded",
    "Generic_MostCommented",
    "Generic_LatestComment",
    "Generic_Alphabetically",
    "Generic_ReverseAlphabetically",
    "Generic_Oldest",
];
/// Sort orders of a search.
pub const SEARCH_ORDERS: [&str; 4] = ["best_match", "popularity", "date", "udate"];

/// What happens to entries the site rates as adult.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AdultMode {
    /// Left out, and the page filled up from the next ones.
    #[default]
    Hide,
    /// Listed; the page draws [`safe_thumbnail`](super::post::Post::safe_thumbnail) until clicked.
    Blur,
    Show,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Category {
    pub id: u64,
    pub name: String,
    pub count: u64,
    pub child_count: u64,
    pub icon: String,
    pub children: Vec<Category>,
}

/// A category that stands for a character.
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterCategory {
    pub category: Category,
    /// The character's name in the manager, when it knows one.
    pub character: Option<String>,
    /// Its cover in the manager.
    pub avatar: Option<images::ImageSource>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CharacterBranch {
    pub id: u64,
    pub name: String,
    pub items: Vec<CharacterCategory>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Categories {
    pub tree: Vec<Category>,
    /// The branch whose categories are characters.
    pub characters: Option<CharacterBranch>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateChange {
    pub category: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateNote {
    pub id: String,
    pub title: String,
    pub version: String,
    pub published: i64,
    pub changes: Vec<UpdateChange>,
    /// Without pictures.
    pub body: RichText,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Comment {
    pub id: String,
    pub author: String,
    /// Written by the author of the Mod.
    pub submitter: bool,
    pub pinned: bool,
    pub published: i64,
    pub replies: u64,
    /// Without pictures.
    pub body: RichText,
}

/// One page of update notes or comments.
#[derive(Clone, Debug, PartialEq)]
pub struct NotePage<T> {
    pub items: Vec<T>,
    pub page: u32,
    pub total: u64,
    pub has_more: bool,
}

/// The update notes of a Mod. They are kept for a minute, like comments.
pub fn updates(mod_id: &str, page: u32) -> Result<NotePage<UpdateNote>> {
    service().updates(mod_id, page)
}

/// Comments of a Mod, or the replies to `comment`.
pub fn comments(mod_id: &str, comment: Option<&str>, page: u32) -> Result<NotePage<Comment>> {
    service().comments(mod_id, comment, page)
}

pub(super) fn list(request: &ListRequest) -> Result<PostPage> {
    service().list(request)
}

pub(super) fn get_post(post: &PostRef) -> Result<Post> {
    service().get_post(post)
}

/// The categories of a game, kept for half an hour.
pub(super) fn categories(game_id: &str) -> Result<Categories> {
    service().categories(game_id)
}

fn service() -> &'static Service {
    static SERVICE: OnceLock<Service> = OnceLock::new();
    SERVICE.get_or_init(|| {
        Service::new(
            Box::new(|url| sessions::request(Source::Gamebanana, url, TIMEOUT)),
            Box::new(|name, game_id| catalog::mapping_entry(name, game_id).map(|entry| entry.display_name)),
            Duration::from_millis(350),
        )
    })
}

/// Finds a character of a game by one of its names.
type Lookup = Box<dyn Fn(&str, &str) -> Option<String> + Send + Sync>;

struct Service {
    ask: Ask,
    character: Lookup,
    /// When the last request started. Held while one runs: requests go out one at a time.
    gate: Mutex<Option<Instant>>,
    spacing: Duration,
    kept: Shared<Arc<Value>>,
    trees: Shared<Arc<Categories>>,
}

impl Service {
    fn new(ask: Ask, character: Lookup, spacing: Duration) -> Self {
        Self { ask, character, gate: Mutex::new(None), spacing, kept: Shared::new(80), trees: Shared::new(16) }
    }

    fn request(&self, endpoint: &str, visit: &str) -> Result<Value> {
        let reply = self.answer(endpoint);
        let reply = match reply {
            Err(error) if fetch::is_timeout(&error) => bail!(t!("backend.gamebanana.requestTimedOut")),
            reply => reply?,
        };
        match reply.status {
            401 | 403 => Err(verify_required(t!("backend.gamebanana.verificationRequired"), visit)),
            429 => bail!(t!("backend.gamebanana.rateLimited")),
            status if !reply.is_ok() => bail!(t!("backend.gamebanana.requestFailed", status = status)),
            // The site labels some answers as HTML although they are JSON. A verification is not JSON.
            _ => reply.json().map_err(|error| {
                if reply.is_json() { error } else { verify_required(t!("backend.gamebanana.verificationPage"), visit) }
            }),
        }
    }

    fn answer(&self, endpoint: &str) -> Result<Reply> {
        let mut last = self.gate.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(rest) = last.and_then(|last| self.spacing.checked_sub(last.elapsed())) {
            std::thread::sleep(rest);
        }
        *last = Some(Instant::now());
        (self.ask)(&format!("{API}{endpoint}"))
    }

    fn kept_request(&self, endpoint: &str, visit: &str, keep: Duration) -> Result<Arc<Value>> {
        self.kept.get(endpoint, keep, || self.request(endpoint, visit).map(Arc::new))
    }

    fn list(&self, request: &ListRequest) -> Result<PostPage> {
        let game = game_of(&request.game_id)?;
        let page = request.page.clamp(1, 10_000);
        let query: String = request.query.trim().chars().take(100).collect();
        // The site cannot search in a category, so the results are filtered here.
        let scope = match request.category.filter(|_| !query.is_empty()) {
            Some(category) => Some(branch_ids(&self.categories(&request.game_id)?.tree, category)),
            None => None,
        };
        let hiding = request.adult == AdultMode::Hide;
        let filtering = hiding || scope.is_some();
        let cursor = request.cursor.as_deref().and_then(|cursor| cursor.parse().ok()).filter(|page: &u32| *page > 0);
        let mut site_page = cursor.unwrap_or(page).clamp(1, 10_000);
        let mut result = PostPage { page, ..Default::default() };
        let mut per_page = PER_PAGE;
        let mut total = 0;
        let visit = format!("{SITE}/mods/games/{}", game.banana);
        for _ in 0..if filtering { FILL_REQUESTS } else { 1 } {
            let endpoint = list_endpoint(request, game, &query, site_page);
            // Not kept: the refresh button must reach the site.
            let data = self.request(&endpoint, &visit)?;
            let Some(records) = data["_aRecords"].as_array() else { bail!(t!("backend.gamebanana.listFormatChanged")) };
            let metadata = &data["_aMetadata"];
            per_page = Some(number(&metadata["_nPerpage"]) as usize).filter(|count| *count > 0).unwrap_or(per_page);
            total = number(&metadata["_nRecordCount"]);
            for record in records {
                if number(&record["_aGame"]["_idRow"]) != game.banana || record["_sModelName"] != "Mod" {
                    continue;
                }
                // Records without a number are left out.
                let Ok(post) = read_post(record, &request.game_id) else { continue };
                let details = post.banana.as_ref();
                let adult = details.is_some_and(|details| details.adult);
                let in_scope = scope.as_ref().is_none_or(|scope| {
                    details.is_some_and(|details| details.category_ids.iter().any(|id| scope.contains(id)))
                });
                if (!hiding || !adult) && in_scope {
                    result.items.push(post);
                } else if hiding && adult {
                    result.hidden += 1;
                }
            }
            result.has_more = match metadata["_bIsComplete"].as_bool() {
                Some(complete) => !complete,
                None => u64::from(site_page) * (per_page as u64) < total,
            };
            site_page += 1;
            if !result.has_more || result.items.len() >= per_page {
                break;
            }
        }
        result.total = (!filtering).then_some(total);
        result.next = result.has_more.then(|| site_page.to_string());
        Ok(result)
    }

    fn get_post(&self, reference: &PostRef) -> Result<Post> {
        let id = entry_id(&json!(reference.id))?;
        let game_id = reference.game_id.as_deref().unwrap_or_default();
        let visit = format!("{SITE}/mods/{id}");
        let data = self.request(&format!("Mod/{id}/ProfilePage"), &visit)?;
        if ["_bIsPrivate", "_bIsWithheld", "_bIsTrashed"].iter().any(|name| truthy(&data[*name])) {
            return Err(verify_required(t!("backend.gamebanana.entryUnavailable"), visit));
        }
        let post = read_post(&data, game_id)?;
        let banana = post.banana.as_ref().map(|details| details.game);
        ensure!(game(game_id).is_some_and(|game| Some(game.banana) == banana), t!("backend.gamebanana.gameMismatch"));
        Ok(post)
    }

    fn categories(&self, game_id: &str) -> Result<Categories> {
        let game = game_of(game_id)?;
        let kept = self.trees.get(game_id, KEEP_CATEGORIES, || self.read_categories(game, game_id).map(Arc::new))?;
        Ok((*kept).clone())
    }

    fn read_categories(&self, game: &Game, game_id: &str) -> Result<Categories> {
        let visit = format!("{SITE}/mods/games/{}", game.banana);
        let children = |name: &str, id: u64| -> Result<Vec<Category>> {
            let id = id.to_string();
            let parameters = query_string(&[(name, id.as_str()), ("_sSort", "a_to_z"), ("_bShowEmpty", "false")]);
            let data = self.kept_request(&format!("Mod/Categories?{parameters}"), &visit, KEEP_CATEGORIES)?;
            Ok(data.as_array().into_iter().flatten().filter_map(read_category).collect())
        };
        let mut tree = children("_idGameRow", game.banana)?;
        // The largest branches are opened first, and only so many.
        let mut waiting: Vec<(Vec<usize>, u64, u64)> = tree
            .iter()
            .enumerate()
            .filter(|(_, category)| category.child_count > 0)
            .map(|(place, category)| (vec![place], category.id, category.count))
            .collect();
        for _ in 0..8 {
            waiting.sort_by(|left, right| right.2.cmp(&left.2));
            if waiting.is_empty() {
                break;
            }
            let (place, id, _) = waiting.remove(0);
            let found = children("_idCategoryRow", id)?;
            if place.len() < 3 {
                waiting.extend(found.iter().enumerate().filter(|(_, category)| category.child_count > 0).map(
                    |(index, category)| {
                        let mut place = place.clone();
                        place.push(index);
                        (place, category.id, category.count)
                    },
                ));
            }
            if let Some(category) = category_at(&mut tree, &place) {
                category.children = found;
            }
        }
        let lookup = |name: &str| character_keys(name).iter().find_map(|key| (self.character)(key, game_id));
        let characters = character_branch(&tree, &lookup).map(|branch| CharacterBranch {
            id: branch.id,
            name: branch.name.clone(),
            items: branch
                .children
                .iter()
                .map(|category| {
                    let character = lookup(&category.name);
                    let avatar = character.as_deref().and_then(|name| character_cover(name, game_id));
                    CharacterCategory { category: category.clone(), character, avatar }
                })
                .collect(),
        });
        Ok(Categories { tree, characters })
    }

    fn notes<T>(
        &self,
        owner: &str,
        mod_id: &str,
        page: u32,
        per_page: Option<&str>,
        read: impl Fn(&Value, String) -> T,
    ) -> Result<NotePage<T>> {
        let page = page.clamp(1, 1000);
        let number_text = page.to_string();
        let mut parameters = vec![("_nPage", number_text.as_str())];
        parameters.extend(per_page.map(|count| ("_nPerpage", count)));
        let endpoint = format!("{owner}?{}", query_string(&parameters));
        let data = self.kept_request(&endpoint, &format!("{SITE}/mods/{mod_id}"), KEEP_NOTES)?;
        let Some(records) = data["_aRecords"].as_array() else { bail!(t!("backend.gamebanana.listFormatChanged")) };
        let items = records.iter().filter_map(|value| {
            let id = number(&value["_idRow"]);
            (id > 0).then(|| read(value, id.to_string()))
        });
        Ok(NotePage {
            items: items.collect(),
            page,
            total: number(&data["_aMetadata"]["_nRecordCount"]),
            has_more: data["_aMetadata"]["_bIsComplete"] == json!(false),
        })
    }

    fn updates(&self, mod_id: &str, page: u32) -> Result<NotePage<UpdateNote>> {
        let mod_id = entry_id(&json!(mod_id))?;
        self.notes(&format!("Mod/{mod_id}/Updates"), &mod_id, page, Some("5"), |value, id| UpdateNote {
            id,
            title: plain(&value["_sName"], 200),
            version: plain(&value["_sVersion"], 40),
            published: seconds(&value["_tsDateAdded"]),
            changes: value["_aChangeLog"]
                .as_array()
                .into_iter()
                .flatten()
                .take(100)
                .map(|entry| UpdateChange { category: plain(&entry["cat"], 40), text: plain(&entry["text"], 1000) })
                .filter(|change| !change.text.is_empty())
                .collect(),
            body: site_text(&value["_sText"]),
        })
    }

    fn comments(&self, mod_id: &str, comment: Option<&str>, page: u32) -> Result<NotePage<Comment>> {
        let mod_id = entry_id(&json!(mod_id))?;
        let owner = match comment {
            Some(comment) => format!("Post/{}/Posts", entry_id(&json!(comment))?),
            None => format!("Mod/{mod_id}/Posts"),
        };
        self.notes(&owner, &mod_id, page, None, |value, id| Comment {
            id,
            author: Some(plain(&value["_aPoster"]["_sName"], 100))
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| t!("backend.gamebanana.authorUnknown")),
            submitter: value["_aLabels"].as_array().is_some_and(|labels| labels.contains(&json!("Submitter"))),
            pinned: number(&value["_iPinLevel"]) > 0,
            published: seconds(&value["_tsDateAdded"]),
            replies: number(&value["_nReplyCount"]),
            body: site_text(&value["_sText"]),
        })
    }
}

fn character_cover(name: &str, game_id: &str) -> Option<images::ImageSource> {
    // The tests have no catalogue of characters.
    if cfg!(test) { None } else { images::character_cover(name, game_id) }
}

fn game_of(game_id: &str) -> Result<&'static Game> {
    game(game_id).with_context(|| t!("backend.gamebanana.gameSectionMissing"))
}

fn list_endpoint(request: &ListRequest, game: &Game, query: &str, page: u32) -> String {
    let (page, banana, per_page) = (page.to_string(), game.banana.to_string(), PER_PAGE.to_string());
    let category = request.category.unwrap_or_default().to_string();
    let sort = request.sort.as_deref().unwrap_or_default();
    let mut parameters = vec![("_nPage", page.as_str())];
    if !query.is_empty() {
        parameters.extend([("_sSearchString", query), ("_sModelName", "Mod"), ("_idGameRow", &banana)]);
        if SEARCH_ORDERS.contains(&sort) {
            parameters.push(("_sOrder", sort));
        }
        return format!("Util/Search/Results?{}", query_string(&parameters));
    }
    parameters.extend([("_nPerpage", per_page.as_str()), ("_aFilters[Generic_Game]", &banana)]);
    if category != "0" {
        parameters.push(("_aFilters[Generic_Category]", &category));
    }
    if SORTS.contains(&sort) {
        parameters.push(("_sSort", sort));
    }
    format!("Mod/Index?{}", query_string(&parameters))
}

fn query_string(parameters: &[(&str, &str)]) -> String {
    form_urlencoded::Serializer::new(String::new()).extend_pairs(parameters).finish()
}

fn seconds(value: &Value) -> i64 {
    i64::try_from(number(value)).unwrap_or(0).saturating_mul(1000)
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Bool(value) => *value,
        Value::Null => false,
        Value::String(text) => !text.is_empty(),
        Value::Number(_) => number(value) > 0,
        _ => true,
    }
}

/// The number of an entry, as text.
fn entry_id(value: &Value) -> Result<String> {
    let id = as_text(value);
    let valid = (1..=12).contains(&id.len()) && !id.starts_with('0') && id.bytes().all(|byte| byte.is_ascii_digit());
    ensure!(valid, t!("backend.gamebanana.invalidEntry"));
    Ok(id)
}

/// A name or a short text without markup, at most `limit` characters.
fn plain(value: &Value, limit: usize) -> String {
    let text = as_text(value);
    let text = if text.contains(['<', '&']) { site_text(value).plain_text() } else { text };
    text.trim().chars().take(limit).collect()
}

/// What visitors write on the site: text and its `https` links.
fn site_text(value: &Value) -> RichText {
    let reader = Reader { base: Url::parse(SITE).ok(), https_only: true, text_only: true };
    read_html(value.as_str().unwrap_or_default(), &reader).content
}

fn image_address(folder: &Value, file: &Value) -> Option<String> {
    let (folder, file) = (folder.as_str()?, file.as_str().filter(|file| !file.is_empty())?);
    let url = safe_web_url(&format!("{folder}/{file}"))?;
    (url.host_str() == Some("images.gamebanana.com")).then(|| url.into())
}

/// Lists carry one `screenshot`, profile pages `screenshots`; older answers have `_aPreviewMedia`.
fn preview_images(value: &Value, name: &str) -> Vec<PostImage> {
    let content = &value["_aPreviewContent"];
    let shots = match (&content["screenshots"], &content["screenshot"]) {
        (Value::Array(shots), _) => shots.as_slice(),
        (_, shot @ Value::Object(_)) => std::slice::from_ref(shot),
        _ => &[],
    };
    let older = value["_aPreviewMedia"]["_aImages"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut images: Vec<PostImage> = Vec::new();
    for shot in shots.iter().chain(older) {
        let address = |file: &str| image_address(&shot["_sBaseUrl"], &shot[file]);
        let Some(url) = address("_sFile").filter(|url| !images.iter().any(|image| image.url == *url)) else { continue };
        images.push(PostImage {
            thumbnail: ["_sFile530", "_sFile220", "_sFile100"].iter().find_map(|file| address(file)).unwrap_or_else(|| url.clone()),
            safe_thumbnail: address("_sFile220Sfw").unwrap_or_default(),
            url,
            name: name.to_owned(),
        });
    }
    images
}

fn content_ratings(value: &Value) -> Vec<String> {
    let ratings: Vec<&Value> = match &value["_aContentRatings"] {
        Value::Object(ratings) => ratings.values().collect(),
        Value::Array(ratings) => ratings.iter().collect(),
        _ => Vec::new(),
    };
    ratings.into_iter().map(|rating| plain(rating, 60)).filter(|rating| !rating.is_empty()).take(8).collect()
}

fn category_id(value: &Value) -> Option<u64> {
    let own = number(&value["_idRow"]);
    if own > 0 {
        return Some(own);
    }
    let found = pattern!(r"/mods/cats/([1-9]\d{0,11})(?:$|[/?#])").captures(value["_sProfileUrl"].as_str()?)?;
    found[1].parse().ok()
}

/// The antivirus result of a file. Only `done` with `clean` means it was found clean.
fn scan(file: &Value) -> Option<FileScan> {
    let state = file["_sAvState"].as_str().unwrap_or_default();
    let result = file["_sAvResult"].as_str().unwrap_or_default();
    if state.is_empty() && result.is_empty() {
        return None;
    }
    let detail = plain(&file["_sAnalysisResultVerbose"], 160);
    if state != "done" {
        return Some(FileScan { status: ScanStatus::Pending, result: String::new(), detail });
    }
    let status = if result == "clean" { ScanStatus::Clean } else { ScanStatus::Flagged };
    Some(FileScan { status, result: plain(&file["_sAvResult"], 60), detail })
}

fn read_post(value: &Value, game_id: &str) -> Result<Post> {
    let id = entry_id(&value["_idRow"])?;
    let source = Source::Gamebanana;
    let mut post = Post::new(source, source.id(), id.clone());
    let title = plain(&value["_sName"], 30_000);
    post.game_id = Some(game_id.to_owned());
    post.url = format!("{SITE}/mods/{id}");
    post.images = preview_images(value, &title);
    post.thumbnail = post.images.first().map(|image| image.thumbnail.clone()).unwrap_or_default();
    post.safe_thumbnail = post.images.first().map(|image| image.safe_thumbnail.clone()).unwrap_or_default();
    post.title = if title.is_empty() { t!("backend.gamebanana.untitled") } else { title };
    post.published = seconds(&value["_tsDateAdded"]);
    post.edited = ["_tsDateUpdated", "_tsDateModified", "_tsDateAdded"]
        .iter()
        .map(|name| seconds(&value[*name]))
        .find(|time| *time > 0)
        .unwrap_or_default();

    let text = ["_sText", "_sDescription"].iter().filter_map(|name| value[*name].as_str()).find(|text| !text.is_empty());
    let reader = Reader { base: Url::parse(&post.url).ok(), https_only: true, ..Default::default() };
    let body = read_html(text.unwrap_or_default(), &reader);
    post.content = body.content;
    post.links = body.links;
    post.images.extend(body.images);

    let files: Vec<&Value> = match &value["_aFiles"] {
        Value::Array(files) => files.iter().collect(),
        Value::Object(files) => files.values().collect(),
        _ => Vec::new(),
    };
    for file in files {
        let address = file["_sDownloadUrl"].as_str().unwrap_or_default();
        if truthy(&file["_bIsArchived"]) || !allowed_file_url(address, source) {
            continue;
        }
        post.attachments.push(PostFile {
            path: entry_id(&file["_idRow"])?,
            name: plain(&file["_sFile"], 180),
            url: address.to_owned(),
            size: number(&file["_nFilesize"]),
            description: plain(&file["_sDescription"], 30_000),
            version: plain(&file["_sVersion"], 40),
            scan: scan(file),
            ..Default::default()
        });
    }

    let ratings = content_ratings(value);
    let root = [&value["_aRootCategory"], &value["_aSuperCategory"]].into_iter().find(|category| truthy(category));
    let category = [&value["_aSubCategory"], &value["_aCategory"]].into_iter().find(|category| truthy(category));
    post.banana = Some(BananaDetails {
        // Lists flag rated entries, profile pages name the ratings. `hide` is what guests do not see.
        adult: value["_bHasContentRatings"] == json!(true) || !ratings.is_empty() || value["_sInitialVisibility"] == "hide",
        ratings,
        category_ids: [root, category].into_iter().flatten().filter_map(category_id).collect(),
        category_name: category.map(|category| plain(&category["_sName"], 100)).unwrap_or_default(),
        likes: number(&value["_nLikeCount"]),
        views: number(&value["_nViewCount"]),
        post_count: number(&value["_nPostCount"]),
        updates_count: number(&value["_nUpdatesCount"]),
        version: plain(&value["_sVersion"], 40),
        game: number(&value["_aGame"]["_idRow"]),
    });

    let submitter = &value["_aSubmitter"];
    let author = plain(&submitter["_sName"], 30_000);
    let member = number(&submitter["_idRow"]);
    let author_url = if member > 0 { format!("{SITE}/members/{member}") } else { String::new() };
    let mut post = post.completed(&author, &author_url);
    post.creator.id = if member > 0 { member.to_string() } else { String::new() };
    post.user = post.creator.id.clone();
    Ok(post)
}

fn read_category(value: &Value) -> Option<Category> {
    let id = Some(number(&value["_idRow"])).filter(|id| *id > 0)?;
    let icon = value["_sIconUrl"].as_str().and_then(|icon| safe_web_url(&icon.replace("&amp;", "&")));
    Some(Category {
        id,
        name: plain(&value["_sName"], 100),
        count: number(&value["_nItemCount"]),
        child_count: number(&value["_nCategoryCount"]),
        icon: icon.filter(|url| url.host_str() == Some("images.gamebanana.com")).map(Into::into).unwrap_or_default(),
        children: Vec::new(),
    })
}

fn category_at<'a>(tree: &'a mut [Category], place: &[usize]) -> Option<&'a mut Category> {
    let (first, rest) = place.split_first()?;
    let category = tree.get_mut(*first)?;
    if rest.is_empty() { Some(category) } else { category_at(&mut category.children, rest) }
}

/// Every category of the tree, a parent before its children.
fn flatten(tree: &[Category]) -> Vec<&Category> {
    tree.iter().flat_map(|category| std::iter::once(category).chain(flatten(&category.children))).collect()
}

/// A category and everything below it.
fn branch_ids(tree: &[Category], id: u64) -> HashSet<u64> {
    let branch = flatten(tree).into_iter().find(|category| category.id == id);
    branch.map_or_else(
        || HashSet::from([id]),
        |category| flatten(std::slice::from_ref(category)).into_iter().map(|category| category.id).collect(),
    )
}

/// The names to look a category up by. The site writes `Name (F)` and `Name (M)` for the two
/// forms of a character.
fn character_keys(name: &str) -> Vec<String> {
    let base = name.trim();
    let compact = |text: &str| text.chars().filter(|character| character.is_alphanumeric()).collect::<String>();
    let mut keys = vec![base.to_owned(), compact(base)];
    let form: &Regex = pattern!(r"(?i)^(.+?)\s*\(([FM])\)$");
    if let Some(parts) = form.captures(base) {
        let suffix = if parts[2].eq_ignore_ascii_case("f") { "female" } else { "male" };
        keys.push(compact(&parts[1]) + suffix);
    }
    let mut seen = HashSet::new();
    keys.retain(|key| !key.is_empty() && seen.insert(key.clone()));
    keys
}

/// The branch whose categories are characters: the one with the most known names, at least three.
fn character_branch<'a>(tree: &'a [Category], lookup: &dyn Fn(&str) -> Option<String>) -> Option<&'a Category> {
    let mut best: Option<(&Category, usize)> = None;
    for category in flatten(tree) {
        let matched = category.children.iter().filter(|child| lookup(&child.name).is_some()).count();
        let better = best.is_none_or(|(other, most)| {
            matched > most || matched == most && category.children.len() > other.children.len()
        });
        if matched >= 3 && better {
            best = Some((category, matched));
        }
    }
    best.map(|(category, _)| category)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market::sites::verification::verify_url;

    macro_rules! fixture {
        ($name:literal) => {
            serde_json::from_str::<Value>(include_str!(concat!("../../../../../../tests/fixtures/gamebanana/", $name, ".json"))).unwrap()
        };
    }

    type Requests = Arc<Mutex<Vec<Url>>>;

    fn reply(data: Value) -> Reply {
        Reply { status: 200, content_type: "application/json".into(), body: data.to_string().into_bytes(), ..Default::default() }
    }

    fn service_with(
        route: impl Fn(&Url) -> Value + Send + Sync + 'static,
        character: impl Fn(&str, &str) -> Option<String> + Send + Sync + 'static,
    ) -> (Service, Requests) {
        let requests = Requests::default();
        let seen = requests.clone();
        let ask: Ask = Box::new(move |url| {
            let url = Url::parse(url)?;
            let data = route(&url);
            seen.lock().unwrap().push(url);
            Ok(reply(data))
        });
        (Service::new(ask, Box::new(character), Duration::ZERO), requests)
    }

    fn service(route: impl Fn(&Url) -> Value + Send + Sync + 'static) -> (Service, Requests) {
        service_with(route, |_, _| None)
    }

    fn parameter(url: &Url, name: &str) -> Option<String> {
        url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned())
    }

    fn last(requests: &Requests) -> Url {
        requests.lock().unwrap().last().unwrap().clone()
    }

    fn request() -> ListRequest {
        ListRequest::new(Source::Gamebanana, "endfield")
    }

    fn record(id: u64, adult: bool) -> Value {
        json!({ "_idRow": id, "_sModelName": "Mod", "_sName": format!("Mod {id}"), "_aGame": { "_idRow": 21842 },
            "_bHasContentRatings": adult, "_sInitialVisibility": if adult { "warn" } else { "show" },
            "_aSubmitter": { "_idRow": 1, "_sName": "Author" } })
    }

    fn ids(page: &PostPage) -> Vec<&str> {
        page.items.iter().map(|item| item.id.as_str()).collect()
    }

    #[test]
    fn records_keep_previews_ratings_categories_and_scan_results() {
        let records = fixture!("index-v13");
        let posts: Vec<Post> = records["_aRecords"].as_array().unwrap().iter().map(|record| read_post(record, "endfield").unwrap()).collect();
        assert_eq!(posts.iter().map(Post::is_adult).collect::<Vec<_>>(), [false, true, true]);
        assert!(posts[1].thumbnail.starts_with("https://images.gamebanana.com/img/ss/mods/") && posts[1].thumbnail.ends_with("_530.webp"));
        assert!(posts[1].safe_thumbnail.ends_with("_220_sfw.webp"));
        assert!(posts[1].banana.as_ref().unwrap().category_ids.contains(&35464), "the root category comes from its address");

        let post = read_post(&fixture!("profile-v13"), "endfield").unwrap();
        let details = post.banana.as_ref().unwrap();
        assert_eq!(details.ratings, ["Skimpy Attire", "Partial Nudity", "Full Nudity"]);
        assert!(details.adult);
        assert_eq!(details.category_ids, [51898]);
        assert_eq!(post.images.len(), 2);
        assert_eq!(post.images[1].url, "https://images.gamebanana.com/img/ss/mods/6b266d8e8721d.jpg");
        let scan = FileScan { status: ScanStatus::Clean, result: "clean".into(), detail: "File passed preliminary analysis".into() };
        assert_eq!(post.attachments[0].scan, Some(scan));

        let older = json!({ "_idRow": 7, "_aPreviewMedia": { "_aImages": [{ "_sBaseUrl": "https://images.gamebanana.com/img/ss/mods", "_sFile": "a.jpg" }] } });
        let older = read_post(&older, "endfield").unwrap();
        assert_eq!(older.thumbnail, "https://images.gamebanana.com/img/ss/mods/a.jpg");
        assert!(!older.is_adult() && older.attachments.is_empty());
        let foreign = json!({ "_idRow": 8, "_aPreviewContent": { "screenshot": { "_sBaseUrl": "https://evil.test", "_sFile": "x.jpg" } } });
        assert_eq!(read_post(&foreign, "endfield").unwrap().thumbnail, "");
    }

    #[test]
    fn only_a_finished_clean_scan_counts_as_clean() {
        assert_eq!(scan(&json!({})), None);
        assert_eq!(scan(&json!({ "_sAvState": "queued" })).unwrap().status, ScanStatus::Pending);
        let flagged = FileScan { status: ScanStatus::Flagged, result: "infected".into(), detail: String::new() };
        assert_eq!(scan(&json!({ "_sAvState": "done", "_sAvResult": "infected" })), Some(flagged));
    }

    #[test]
    fn hiding_adult_entries_tops_a_page_up_and_goes_on_from_the_cursor() {
        let (service, requests) = service(|url| {
            let page: u64 = parameter(url, "_nPage").unwrap().parse().unwrap();
            let records = match page {
                1 => vec![record(1, true), record(2, false), record(3, true)],
                2 => vec![record(4, true), record(5, false)],
                3 => vec![record(6, false), record(7, false)],
                4 => vec![record(8, false)],
                _ => Vec::new(),
            };
            json!({ "_aMetadata": { "_nRecordCount": 8, "_nPerpage": 3, "_bIsComplete": page >= 4 }, "_aRecords": records })
        });
        let first = service.list(&request()).unwrap();
        assert_eq!(ids(&first), ["2", "5", "6", "7"]);
        assert_eq!((first.hidden, first.total, first.next.as_deref()), (3, None, Some("4")));
        assert_eq!(requests.lock().unwrap().len(), 3);
        assert_eq!(last(&requests).path(), "/apiv13/Mod/Index");
        let rest = service.list(&ListRequest { page: 2, cursor: first.next, ..request() }).unwrap();
        assert_eq!((ids(&rest), rest.has_more), (vec!["8"], false));
        // Blurring keeps every record and needs one request.
        let all = service.list(&ListRequest { adult: AdultMode::Blur, sort: Some("Generic_MostLiked".into()), ..request() }).unwrap();
        assert_eq!(ids(&all), ["1", "2", "3"]);
        assert_eq!(parameter(&last(&requests), "_sSort").as_deref(), Some("Generic_MostLiked"));
        service.list(&ListRequest { page: 9, sort: Some("bogus".into()), ..request() }).unwrap();
        assert_eq!(parameter(&last(&requests), "_sSort"), None);
    }

    fn category_route(url: &Url) -> Value {
        if parameter(url, "_idGameRow").is_some() {
            return fixture!("categories-root");
        }
        match parameter(url, "_idCategoryRow").as_deref() {
            Some("35464") => fixture!("categories-skins"),
            Some("42770") => fixture!("categories-operators"),
            _ => json!([]),
        }
    }

    #[test]
    fn the_character_branch_is_the_one_with_known_names() {
        assert_eq!(character_keys("Endministrator (F)"), ["Endministrator (F)", "EndministratorF", "Endministratorfemale"]);
        let known = |key: &str, _: &str| {
            let known = [("perlica", "佩丽卡"), ("chen qianyu", "陈千语"), ("endministratorfemale", "女主"), ("last rite", "别礼"), ("si", "祀")];
            known.iter().find(|(name, _)| *name == key.to_lowercase()).map(|(_, name)| (*name).to_owned())
        };
        let (service, requests) = service_with(category_route, known);
        let result = service.categories("endfield").unwrap();
        let branch = result.characters.unwrap();
        assert_eq!(branch.id, 42770);
        let character = |name: &str| branch.items.iter().find(|item| item.category.name == name).unwrap().character.clone();
        assert_eq!(character("Perlica").as_deref(), Some("佩丽卡"));
        assert_eq!(character("Endministrator (F)").as_deref(), Some("女主"));
        assert_eq!(character("Argent Flow"), None);
        assert_eq!(result.tree.iter().find(|category| category.id == 35464).unwrap().children.len(), 5);
        let count = requests.lock().unwrap().len();
        service.categories("endfield").unwrap();
        assert_eq!(requests.lock().unwrap().len(), count);
        assert_eq!(super::tests::service(category_route).0.categories("endfield").unwrap().characters, None);
    }

    #[test]
    fn a_search_in_a_category_keeps_the_entries_below_it() {
        let (service, requests) = service(|url| {
            if !url.path().ends_with("Results") {
                return category_route(url);
            }
            let mut inside = record(1, false);
            inside["_aRootCategory"] = json!({ "_sProfileUrl": "https://gamebanana.com/mods/cats/35464" });
            inside["_aSubCategory"] = json!({ "_sProfileUrl": "https://gamebanana.com/mods/cats/42737" });
            let mut outside = record(2, false);
            outside["_aRootCategory"] = json!({ "_sProfileUrl": "https://gamebanana.com/mods/cats/42706" });
            json!({ "_aMetadata": { "_nRecordCount": 2, "_nPerpage": 15, "_bIsComplete": true }, "_aRecords": [inside, outside] })
        });
        let search = ListRequest {
            query: "perlica".into(),
            category: Some(42770),
            sort: Some("popularity".into()),
            adult: AdultMode::Show,
            ..request()
        };
        assert_eq!(ids(&service.list(&search).unwrap()), ["1"]);
        let searched = last(&requests);
        assert_eq!(searched.path(), "/apiv13/Util/Search/Results");
        assert_eq!(parameter(&searched, "_sOrder").as_deref(), Some("popularity"));
        assert_eq!(parameter(&searched, "_idGameRow").as_deref(), Some("21842"));
    }

    #[test]
    fn notes_and_comments_are_text_with_safe_links() {
        let (service, requests) = service(|url| match url.path() {
            path if path.ends_with("/Updates") => fixture!("updates"),
            path if path.starts_with("/apiv13/Post/") => fixture!("replies"),
            _ => fixture!("posts"),
        });
        let updates = service.updates("651557", 1).unwrap();
        assert_eq!((updates.items.len(), updates.has_more), (2, true));
        assert!(updates.items[0].changes.iter().all(|change| !change.category.is_empty() && !change.text.is_empty()));
        let comments = service.comments("651557", None, 1).unwrap();
        assert!(comments.items[1].submitter && comments.items[0].replies > 0);
        let replies = service.comments("651557", Some(&comments.items[1].id), 2).unwrap();
        assert_eq!(replies.items[0].body.plain_text(), "Fixture reply");
        assert_eq!(last(&requests).path(), format!("/apiv13/Post/{}/Posts", comments.items[1].id));
        assert_eq!(parameter(&last(&requests), "_nPage").as_deref(), Some("2"));
        assert!(service.comments("651557", Some("../1"), 1).is_err());
        let text = site_text(&json!(
            "<p>Hi <b>there</b></p><script>alert(1)</script><a href=\"https://example.com/a?x=1&amp;y=2\">guide</a><a href=\"http://plain.test\">old</a><a href=\"javascript:alert(1)\">bad</a><img src=\"https://x.test/a.png\">"
        ));
        assert_eq!(text.plain_text(), "Hi there\nguideoldbad");
        assert_eq!(text.links().iter().map(|link| (link.url.as_str(), link.label.as_str())).collect::<Vec<_>>(), [("https://example.com/a?x=1&y=2", "guide")]);
        assert!(text.images().is_empty());
    }

    fn entry(change: &[(&str, Value)]) -> Value {
        let mut value = json!({ "_idRow": 42, "_sName": "Interface Mod", "_sModelName": "Mod", "_aGame": { "_idRow": 21842 },
            "_aSubmitter": { "_idRow": 8, "_sName": "Author" }, "_sText": "<p>Instructions</p>",
            "_aFiles": [{ "_idRow": 99, "_sFile": "interface.zip", "_sDownloadUrl": "https://gamebanana.com/dl/99", "_nFilesize": 12 }] });
        for (name, field) in change {
            value[*name] = field.clone();
        }
        value
    }

    fn reference(id: &str, game: &str) -> PostRef {
        PostRef { id: id.into(), game_id: Some(game.into()), ..Default::default() }
    }

    #[test]
    fn a_post_belongs_to_the_game_it_was_opened_in() {
        let (service, _) = service(|url| {
            if url.path().ends_with("ProfilePage") {
                return entry(&[("_sInitialVisibility", json!("hide"))]);
            }
            json!({ "_aMetadata": { "_nRecordCount": 31, "_nPerpage": 15 }, "_aRecords": [entry(&[]), entry(&[("_aGame", json!({ "_idRow": 8552 }))])] })
        });
        let list = service.list(&ListRequest { query: "UI".into(), page: 2, adult: AdultMode::Show, ..request() }).unwrap();
        assert_eq!((list.items.len(), list.has_more), (1, true));
        let post = service.get_post(&reference("42", "endfield")).unwrap();
        assert_eq!((post.attachments[0].path.as_str(), post.user.as_str()), ("99", "8"));
        assert_eq!(post.content.plain_text(), "Instructions");
        assert!(service.get_post(&reference("42", "zzz")).unwrap_err().to_string().contains("不属于当前游戏"));
        assert!(service.get_post(&reference("../42", "endfield")).is_err());
        assert!(service.list(&ListRequest::new(Source::Gamebanana, "unknown")).is_err());
    }

    #[test]
    fn a_closed_site_asks_for_a_visit() {
        let private = super::tests::service(|_| entry(&[("_bIsPrivate", json!(true))])).0;
        let error = private.get_post(&reference("42", "endfield")).unwrap_err();
        assert_eq!(verify_url(&error), Some("https://gamebanana.com/mods/42"));
        let labelled = Service::new(
            Box::new(|_| Ok(Reply { content_type: "text/html".into(), ..reply(entry(&[])) })),
            Box::new(|_, _| None),
            Duration::ZERO,
        );
        assert!(labelled.get_post(&reference("42", "endfield")).is_ok(), "JSON is JSON whatever its label says");
        for (status, content_type) in [(403, "application/json"), (200, "text/html")] {
            let ask: Ask = Box::new(move |_| {
                Ok(Reply { status, content_type: content_type.into(), body: b"<title>Just a moment...</title>".to_vec(), ..Default::default() })
            });
            let service = Service::new(ask, Box::new(|_, _| None), Duration::ZERO);
            assert_eq!(verify_url(&service.list(&request()).unwrap_err()), Some("https://gamebanana.com/mods/games/21842"));
        }
    }

    #[test]
    fn requests_go_out_one_at_a_time_with_a_pause() {
        let times = Arc::new(Mutex::new(Vec::new()));
        let seen = times.clone();
        let ask: Ask = Box::new(move |_| {
            seen.lock().unwrap().push(Instant::now());
            Ok(reply(fixture!("profile-v13")))
        });
        let service = Service::new(ask, Box::new(|_, _| None), Duration::from_millis(40));
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| service.get_post(&reference("759539", "endfield")).unwrap());
            }
        });
        let times = times.lock().unwrap();
        assert!(times[1] - times[0] >= Duration::from_millis(40));
    }
}
