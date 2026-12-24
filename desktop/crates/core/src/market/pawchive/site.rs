//! Reading an archive: its author directory, lists and posts.

use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashMap, hash_map::Entry},
    sync::{Arc, OnceLock},
    time::Duration,
};

use url::form_urlencoded;

use super::{
    ArchivePage, ArchiveProgress, CreatorItem, CreatorRequest, CreatorSort, Favorite, PostRequest,
    records::{Files, Kept, Key, PostRecord, creator_from, creator_path, encode, identity, key_of, post_url, record_from, title_of},
    service::{Archive, lock},
};
use crate::{
    json_store,
    market::{
        archive_media::merge_detail_files,
        lenient::as_text as text,
        mega::links::extract_mega_links,
        sites::{
            definitions::Source,
            fetch,
            post::{Creator, Post, PostRef},
            rich_text::RichText,
            time,
        },
    },
    net,
    prelude::*,
    support::collate,
};

const KEEP_DIRECTORY: i64 = 30 * 60 * 1000;
/// Posts on a page of the API, and entries on a page of our own lists.
const API_PAGE: usize = 50;
const PAGE: usize = 24;
const MAX_API_PAGES: usize = 2000;

/// All authors of an archive.
pub(super) struct Directory {
    pub creators: Vec<Creator>,
    pub places: HashMap<Key, usize>,
    pub read_at: i64,
    /// The order by name, made when it is first asked for.
    pub by_name: OnceLock<Vec<usize>>,
}

impl Directory {
    pub(super) fn get(&self, key: &Key) -> Option<&Creator> {
        self.places.get(key).map(|place| &self.creators[*place])
    }

    fn by_name(&self) -> &[usize] {
        self.by_name.get_or_init(|| {
            let mut order: Vec<usize> = (0..self.creators.len()).collect();
            order.sort_by(|left, right| collate::compare(&self.creators[*left].name, &self.creators[*right].name));
            order
        })
    }
}

/// The directory a list is made from, and how good it is.
#[derive(Clone)]
pub(super) struct Authors {
    pub directory: Arc<Directory>,
    pub stale: bool,
    pub warning: String,
}

impl Archive {
    pub(super) fn request(&self, endpoint: &str) -> Result<Value> {
        let home = self.source.home();
        let reply = (self.ask)(&format!("{home}api/v1{endpoint}")).map_err(|error| {
            if fetch::is_timeout(&error) {
                anyhow::anyhow!(self.message("backend.pawchive.requestTimedOut"))
            } else if net::errors::is_network_failure(&error) {
                anyhow::anyhow!(self.message("backend.pawchive.connectionFailed"))
            } else {
                error
            }
        })?;
        match reply.status {
            401 => bail!(self.message("backend.pawchive.loginRequired")),
            403 => bail!(self.message("backend.pawchive.forbidden")),
            404 => bail!(self.message("backend.pawchive.notFound")),
            429 => bail!(self.message("backend.pawchive.rateLimited")),
            status if !reply.is_ok() => {
                bail!(t!("backend.pawchive.requestFailed", label = self.source.label(), status = status))
            }
            _ => {}
        }
        let json = reply.is_json() || self.source == Source::Kemono && reply.content_type.contains("text/css");
        ensure!(json, self.message("backend.pawchive.nonJsonResponse"));
        let data = reply.json()?;
        ensure!(data.is_array() || data.is_object(), self.message("backend.pawchive.invalidResponse"));
        Ok(data)
    }

    fn directory_from(&self, items: &Value, read_at: i64) -> Result<Directory> {
        let items = items.as_array().filter(|items| !items.is_empty());
        let items = items.with_context(|| self.message("backend.pawchive.authorDirectoryEmpty"))?;
        let mut creators: Vec<Creator> = Vec::with_capacity(items.len());
        let mut places = HashMap::with_capacity(items.len());
        // Entries without a usable platform or number are left out.
        for creator in items.iter().filter_map(|item| creator_from(item, self.source).ok()) {
            match places.entry(key_of(&creator)) {
                Entry::Occupied(place) => creators[*place.get()] = creator,
                Entry::Vacant(place) => {
                    place.insert(creators.len());
                    creators.push(creator);
                }
            }
        }
        ensure!(!creators.is_empty(), self.message("backend.pawchive.invalidAuthorDirectory"));
        Ok(Directory { creators, places, read_at, by_name: OnceLock::new() })
    }

    /// Takes the directory from `pawchive-creators-cache.json` when none was read yet.
    pub(super) fn load_kept_directory(&self) {
        let mut directory = lock(&self.directory);
        if directory.is_some() {
            return;
        }
        let kept = json_store::read::<Value>(&self.file("creators-cache"))
            .and_then(|kept| self.directory_from(&kept["creators"], time::archive(&kept["savedAt"])));
        *directory = kept.ok().map(Arc::new);
    }

    fn authors(&self, force: bool) -> Result<Authors> {
        self.load_kept_directory();
        let kept = lock(&self.directory).clone();
        if let Some(directory) = kept.clone().filter(|directory| !force && (self.now)() - directory.read_at < KEEP_DIRECTORY) {
            return Ok(Authors { directory, stale: false, warning: String::new() });
        }
        let read = self.reading.get("creators", Duration::ZERO, || {
            let read_at = (self.now)();
            let directory = Arc::new(self.directory_from(&self.request("/creators")?, read_at)?);
            let kept = Kept { saved_at: read_at, creators: &directory.creators };
            let warning = match json_store::write(&self.file("creators-cache"), &kept) {
                Ok(()) => String::new(),
                Err(_) => t!("backend.pawchive.offlineCacheSaveFailed"),
            };
            *lock(&self.directory) = Some(directory.clone());
            Ok(Authors { directory, stale: false, warning })
        });
        match (read, kept) {
            (Err(error), Some(directory)) => {
                let warning = format!("{error}{}", t!("backend.pawchive.showingCachedResults"));
                Ok(Authors { directory, stale: true, warning })
            }
            (read, _) => read,
        }
    }

    pub(super) fn list_creators(&self, request: &CreatorRequest) -> Result<ArchivePage<CreatorItem>> {
        let state = self.state()?;
        let favorites: HashMap<Key, &Favorite> =
            state.favorites.iter().map(|favorite| (key_of(&favorite.creator), favorite)).collect();
        let authors = if request.favorites_only { None } else { Some(self.authors(request.force)?) };
        let mut creators: Vec<&Creator> = match authors.as_ref().map(|authors| &authors.directory) {
            None => state.favorites.iter().map(|favorite| &favorite.creator).collect(),
            Some(directory) if request.sort == CreatorSort::Name => {
                directory.by_name().iter().map(|place| &directory.creators[*place]).collect()
            }
            Some(directory) => directory.creators.iter().collect(),
        };
        let services: BTreeSet<&str> = creators.iter().map(|creator| creator.service.as_str()).collect();
        let services = services.into_iter().map(str::to_owned).collect();
        let query = request.query.trim().to_lowercase();
        creators.retain(|creator| {
            request.service.as_ref().is_none_or(|service| creator.service == *service)
                && (query.is_empty() || format!("{} {}", creator.name, creator.id).to_lowercase().contains(&query))
                && (!request.unread_only || favorites.get(&key_of(creator)).is_some_and(|favorite| favorite.unread()))
        });
        match request.sort {
            CreatorSort::Name if request.favorites_only => creators.sort_by(|a, b| collate::compare(&a.name, &b.name)),
            CreatorSort::Name => {}
            CreatorSort::Popular => creators.sort_by_key(|creator| Reverse((creator.favorited, creator.updated))),
            CreatorSort::Updated => {
                creators.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| collate::compare(&a.name, &b.name)));
            }
        }
        let item = |creator: &Creator| {
            let favorite = favorites.get(&key_of(creator));
            CreatorItem {
                creator: creator.clone(),
                favorite: favorite.is_some(),
                unread: favorite.is_some_and(|favorite| favorite.unread()),
                missing: favorite.is_some_and(|favorite| favorite.missing),
            }
        };
        let mut page = page_of(&creators, request.offset, services, |creator| item(creator));
        if let Some(authors) = authors {
            page.stale = authors.stale;
            page.warning = authors.warning.clone();
            page.cached_at = authors.directory.read_at;
        }
        Ok(page)
    }

    pub(super) fn list_posts(&self, request: &PostRequest) -> Result<ArchivePage<Post>> {
        let offset = request.offset / API_PAGE * API_PAGE;
        let query: String = request.query.trim().chars().take(200).collect();
        ensure!(query.is_empty() || query.chars().count() >= 3, t!("backend.pawchive.searchTooShort"));
        let mut parameters = form_urlencoded::Serializer::new(String::new());
        parameters.append_pair("o", &offset.to_string());
        if !query.is_empty() {
            parameters.append_pair("q", &query);
        }
        let endpoint = match &request.creator {
            Some(creator) => self.posts_path(&identity(&creator.service, &creator.id)?),
            None => "/posts".into(),
        };
        let endpoint = format!("{endpoint}?{}", parameters.finish());
        // The names of the authors come from the directory. It is read at the same time.
        let (data, authors) = std::thread::scope(|scope| {
            let authors = scope.spawn(|| self.authors(false));
            (self.request(&endpoint), authors.join())
        });
        let data = data?;
        let posts = self.posts_of(&data)?;
        let (warning, cached_at) = match authors {
            Ok(Ok(authors)) => (authors.warning, authors.directory.read_at),
            Ok(Err(error)) => (error.to_string(), 0),
            Err(_) => (String::new(), 0),
        };
        let items = posts.iter().map(|post| self.post_from(post)).collect::<Result<Vec<_>>>()?;
        Ok(ArchivePage {
            total: None,
            offset,
            page_size: API_PAGE,
            has_more: items.len() == API_PAGE,
            items,
            services: Vec::new(),
            stale: false,
            warning,
            cached_at,
        })
    }

    pub(super) fn get_post(&self, reference: &PostRef) -> Result<Post> {
        let creator = identity(&reference.service, &reference.user)?;
        let id = identity(&creator.0, &reference.id)?.1;
        let data = self.request(&format!("{}/post/{}", creator_path(&creator), encode(&id)))?;
        let post = if data["post"].is_object() { merge_detail_files(&data["post"], &data) } else { data };
        self.load_kept_directory();
        self.post_from(&post)
    }

    fn posts_path(&self, creator: &Key) -> String {
        format!("{}{}", creator_path(creator), if self.source == Source::Kemono { "/posts" } else { "" })
    }

    fn posts_of<'a>(&self, data: &'a Value) -> Result<&'a [Value]> {
        let posts = data.as_array().or_else(|| data["posts"].as_array()).or_else(|| data["results"].as_array());
        posts.map(Vec::as_slice).with_context(|| self.message("backend.pawchive.invalidPostList"))
    }

    fn creator_of(&self, key: &Key) -> Result<Creator> {
        if let Some(directory) = lock(&self.directory).as_ref() {
            if let Some(creator) = directory.get(key) {
                return Ok(creator.clone());
            }
        } else if let Some(creator) = self.read(|saved| {
            saved.favorites.iter().find(|favorite| key_of(&favorite.creator) == *key).map(|favorite| favorite.creator.clone())
        })? {
            return Ok(creator);
        }
        creator_from(&json!({ "service": key.0, "id": key.1 }), self.source)
    }

    fn post_from(&self, value: &Value) -> Result<Post> {
        let key = identity(&text(&value["service"]), &text(&value["user"]))?;
        let id = identity(&key.0, &text(&value["id"]))?.1;
        let files = Files::of(value, self.source);
        let content = [&value["content"], &value["substring"]].into_iter().map(text).find(|text| !text.is_empty()).unwrap_or_default();
        let mut post = Post::new(self.source, key.0.clone(), id.clone());
        post.url = post_url(self.source, &key, &id);
        post.creator = self.creator_of(&key)?;
        post.title = title_of(value);
        post.published = time::archive(&value["published"]);
        post.edited = time::archive(&value["edited"]);
        post.added = time::archive(&value["added"]);
        post.preview_only = files.preview_only;
        post.thumbnail = files.thumbnail();
        post.images = files.images;
        post.file = files.file;
        post.attachments = files.attachments;
        let mentioned = [&value["content"], &value["substring"], &value["embed"]["url"]].map(text).join("\n");
        post.mega_links = extract_mega_links(&mentioned);
        post.content = RichText::from_html(&content, &post.url);
        post.links = post.content.links();
        post.user = key.1;
        Ok(post)
    }

    /// Reads every post of an author. An edited old post stays where it is in the list, so the
    /// first page alone would not show it.
    pub(super) fn scan(&self, creator: &Creator, progress: &ArchiveProgress) -> Result<Vec<PostRecord>> {
        let key = key_of(creator);
        let mut posts: Vec<PostRecord> = Vec::new();
        let mut places: HashMap<String, usize> = HashMap::new();
        for page in 0..MAX_API_PAGES {
            let data = self.request(&format!("{}?o={}", self.posts_path(&key), page * API_PAGE))?;
            let raw = self.posts_of(&data)?;
            let before = posts.len();
            for value in raw {
                let own = identity(&text(&value["service"]), &text(&value["user"]))?;
                ensure!(own == key, self.message("backend.pawchive.authorPostsMismatch"));
                let record = record_from(value, self.source)?;
                match places.get(&record.id) {
                    Some(place) => posts[*place] = record,
                    None => {
                        places.insert(record.id.clone(), posts.len());
                        posts.push(record);
                    }
                }
            }
            (self.on_progress)(ArchiveProgress { pages: page + 1, posts: posts.len(), ..progress.clone() });
            if raw.len() < API_PAGE {
                return Ok(posts);
            }
            ensure!(posts.len() > before, self.message("backend.pawchive.repeatedPage"));
        }
        bail!(t!("backend.pawchive.postLimitExceeded"))
    }
}

/// One page of a list that is there as a whole. An offset past the end gives the last page.
pub(super) fn page_of<T, U>(all: &[T], offset: usize, services: Vec<String>, item: impl Fn(&T) -> U) -> ArchivePage<U> {
    let last = all.len().div_ceil(PAGE).saturating_sub(1) * PAGE;
    let offset = offset.min(last);
    ArchivePage {
        items: all.iter().skip(offset).take(PAGE).map(item).collect(),
        total: Some(all.len()),
        offset,
        page_size: PAGE,
        has_more: offset + PAGE < all.len(),
        services,
        stale: false,
        warning: String::new(),
        cached_at: 0,
    }
}
