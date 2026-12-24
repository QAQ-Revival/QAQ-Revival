//! The favourites of an archive and the search for new and edited posts.

use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashMap, HashSet},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use super::{
    ARCHIVE_PROGRESS, ARCHIVE_STATE_CHANGED, ArchivePage, ArchiveProgress, ArchiveState, ArchiveStateChanged, CheckFailure,
    CheckResult, Favorite, MarkRead, ScanOperation, UpdateRequest,
    records::{
        ChangeRecord, FavoriteRecord, Key, PostRecord, Saved, creator_from, creator_path, favorite, identity, key_of, note,
        post_url, read_token,
    },
    site::{Authors, Directory, page_of},
};
use crate::{
    json_store,
    market::sites::{
        definitions::Source,
        fetch::{self, Ask},
        post::{ChangeKind, Creator, Post, PostChange},
        shared::Shared,
        time,
    },
    net,
    prelude::*,
};

const TIMEOUT: Duration = Duration::from_secs(30);

pub(super) fn archive(source: Source) -> Result<&'static Archive> {
    static ARCHIVES: [OnceLock<Archive>; 2] = [OnceLock::new(), OnceLock::new()];
    let place = match source {
        Source::Pawchive => &ARCHIVES[0],
        Source::Kemono => &ARCHIVES[1],
        _ => bail!(t!("backend.pawchive.sourceUnsupported")),
    };
    Ok(place.get_or_init(|| {
        // Kemono answers its API only to requests that accept `text/css`, and names it that.
        let accept = if source == Source::Kemono { "text/css" } else { "application/json" };
        Archive {
            ask: Box::new(move |url| {
                fetch::read(net::get(url).header("Accept", accept).no_redirects().timeout(TIMEOUT), Some(256 << 20))
            }),
            now: Box::new(time::now),
            on_state: Box::new(move |state| ARCHIVE_STATE_CHANGED.emit(ArchiveStateChanged { source, state: Ok(state) })),
            on_progress: Box::new(|progress| ARCHIVE_PROGRESS.emit(progress)),
            ..Archive::new(source, paths::profile_dir())
        }
    }))
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) type DailyCheck = Option<CheckResult>;

pub(super) struct Archive {
    pub source: Source,
    pub folder: PathBuf,
    pub ask: Ask,
    pub now: Box<dyn Fn() -> i64 + Send + Sync>,
    pub on_state: Box<dyn Fn(ArchiveState) + Send + Sync>,
    pub on_progress: Box<dyn Fn(ArchiveProgress) + Send + Sync>,
    pub saved: Mutex<Option<Saved>>,
    pub directory: Mutex<Option<Arc<Directory>>>,
    /// The request for the directory everyone waits for.
    pub reading: Shared<Authors>,
    pub checking: Shared<CheckResult>,
    /// Authors that are being added or removed.
    pub changing: Mutex<HashSet<Key>>,
}

pub(super) const CHECK: &str = "check";

impl Archive {
    fn new(source: Source, folder: &Path) -> Self {
        Self {
            source,
            folder: folder.to_owned(),
            ask: Box::new(|_| bail!("no network")),
            now: Box::new(time::now),
            on_state: Box::new(|_| {}),
            on_progress: Box::new(|_| {}),
            saved: Mutex::default(),
            directory: Mutex::default(),
            reading: Shared::new(1),
            checking: Shared::new(1),
            changing: Mutex::default(),
        }
    }

    pub(super) fn file(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{}-{name}.json", self.source.id()))
    }

    pub(super) fn message(&self, key: &str) -> String {
        t!(key, label = self.source.label())
    }

    /// Reads the saved favourites. A damaged file is never overwritten: every call fails until the
    /// user has seen to it.
    pub(super) fn read<R>(&self, reader: impl FnOnce(&Saved) -> R) -> Result<R> {
        let mut saved = lock(&self.saved);
        if saved.is_none() {
            *saved = Some(self.load()?);
        }
        saved.as_ref().map(reader).context("favourites")
    }

    /// Changes the favourites. They stay as they were when they cannot be saved.
    fn change<R>(&self, change: impl FnOnce(&mut Saved) -> R) -> Result<R> {
        let mut saved = lock(&self.saved);
        let mut next = match saved.as_ref() {
            Some(saved) => saved.clone(),
            None => self.load()?,
        };
        let result = change(&mut next);
        if saved.as_ref() != Some(&next) {
            json_store::write(&self.file("favorites"), &next)?;
            *saved = Some(next);
        }
        Ok(result)
    }

    fn load(&self) -> Result<Saved> {
        let file = self.file("favorites");
        if !file.exists() {
            return Ok(Saved::default());
        }
        json_store::read::<Value>(&file).and_then(|value| self.saved_from(&value)).map_err(|error| {
            log::error!("{}: {error:#}", file.display());
            anyhow::anyhow!("{}{}", self.message("backend.pawchive.favoritesUnreadable"), file.display())
        })
    }

    fn saved_from(&self, value: &Value) -> Result<Saved> {
        let version = value["version"].as_u64().unwrap_or_default();
        let Some(favorites) = value["favorites"].as_array().filter(|_| matches!(version, 1 | 2)) else {
            bail!(t!("backend.pawchive.invalidState"));
        };
        let mut seen = HashSet::new();
        let favorites = favorites.iter().map(|item| {
            let creator = creator_from(item, self.source)?;
            ensure!(seen.insert(key_of(&creator)), t!("backend.pawchive.duplicateAuthor"));
            // The first version kept no posts.
            let complete = item["snapshot"].is_array() && item["changes"].is_array();
            ensure!(version == 1 || complete, t!("backend.pawchive.invalidSnapshot"));
            Ok(FavoriteRecord {
                creator,
                added_at: time::archive(&item["addedAt"]),
                checked_at: time::archive(&item["checkedAt"]),
                snapshot: if item["snapshot"].is_array() { Vec::deserialize(&item["snapshot"])? } else { Vec::new() },
                changes: if item["changes"].is_array() { Vec::deserialize(&item["changes"])? } else { Vec::new() },
                snapshot_ready: item["snapshotReady"] == json!(true),
                missing: item["missing"] == json!(true),
            })
        });
        Ok(Saved {
            version: 2,
            favorites: favorites.collect::<Result<_>>()?,
            last_checked_at: time::archive(&value["lastCheckedAt"]),
            last_auto_check_day: value["lastAutoCheckDay"].as_str().unwrap_or_default().into(),
            last_auto_check_at: time::archive(&value["lastAutoCheckAt"]),
            auto_check_error: value["autoCheckError"].as_str().unwrap_or_default().into(),
        })
    }

    pub(super) fn state(&self) -> Result<ArchiveState> {
        self.read(|saved| {
            let favorites: Vec<Favorite> = saved.favorites.iter().map(favorite).collect();
            ArchiveState {
                last_checked_at: saved.last_checked_at,
                update_count: favorites.iter().filter(|favorite| favorite.unread()).count(),
                post_update_count: favorites.iter().map(|favorite| favorite.changes_count).sum(),
                checking: self.checking.is_running(CHECK),
                last_auto_check_day: saved.last_auto_check_day.clone(),
                last_auto_check_at: saved.last_auto_check_at,
                auto_check_error: saved.auto_check_error.clone(),
                favorites,
            }
        })
    }

    fn tell_state(&self) {
        match self.state() {
            Ok(state) => (self.on_state)(state),
            Err(error) => log::warn!("{error:#}"),
        }
    }

    pub(super) fn set_favorite(&self, creator: &Creator, favorite: bool) -> Result<ArchiveState> {
        let key = identity(&creator.service, &creator.id)?;
        ensure!(lock(&self.changing).insert(key.clone()), t!("backend.pawchive.favoriteSaveInProgress"));
        let result = if favorite { self.add_favorite(&key) } else { self.remove_favorite(&key) };
        lock(&self.changing).remove(&key);
        result?;
        self.tell_state();
        self.state()
    }

    fn remove_favorite(&self, key: &Key) -> Result<()> {
        self.change(|saved| saved.favorites.retain(|favorite| key_of(&favorite.creator) != *key))
    }

    fn add_favorite(&self, key: &Key) -> Result<()> {
        if self.read(|saved| saved.favorites.iter().any(|favorite| key_of(&favorite.creator) == *key))? {
            return Ok(());
        }
        self.load_kept_directory();
        let known = lock(&self.directory).as_ref().and_then(|directory| directory.get(key).cloned());
        let creator = match known {
            Some(creator) => creator,
            None => creator_from(&self.request(&format!("{}/profile", creator_path(key)))?, self.source)?,
        };
        ensure!(key_of(&creator) == *key, self.message("backend.pawchive.authorMismatch"));
        let progress = ArchiveProgress {
            source: self.source,
            operation: ScanOperation::Favorite,
            completed_authors: 0,
            total_authors: 1,
            author: creator.name.clone(),
            pages: 0,
            posts: 0,
            done: false,
        };
        let snapshot = self.scan(&creator, &progress)?;
        let now = (self.now)();
        self.change(|saved| {
            saved.favorites.push(FavoriteRecord {
                creator,
                added_at: now,
                checked_at: now,
                snapshot,
                changes: Vec::new(),
                snapshot_ready: true,
                missing: false,
            });
        })
    }

    pub(super) fn mark_read(&self, what: &MarkRead) -> Result<ArchiveState> {
        let key = match what {
            MarkRead::All { .. } => None,
            MarkRead::Creator { creator, .. } | MarkRead::Post { creator, .. } => Some(identity(&creator.service, &creator.id)?),
        };
        self.change(|saved| {
            for favorite in &mut saved.favorites {
                let own = key_of(&favorite.creator);
                match what {
                    MarkRead::All { tokens: Some(tokens) } => {
                        let token = tokens.get(&format!("{}:{}", own.0, own.1));
                        if token == Some(&read_token(&favorite.changes)) {
                            favorite.changes.clear();
                        }
                    }
                    MarkRead::All { tokens: None } => favorite.changes.clear(),
                    MarkRead::Creator { token, .. } => {
                        if key.as_ref() == Some(&own) && *token == read_token(&favorite.changes) {
                            favorite.changes.clear();
                        }
                    }
                    MarkRead::Post { post_id, token, .. } => {
                        if key.as_ref() == Some(&own) {
                            favorite.changes.retain(|change| change.post.id != *post_id || change.change_token != *token);
                        }
                    }
                }
            }
        })?;
        self.tell_state();
        self.state()
    }

    pub(super) fn check_updates(&self) -> Result<CheckResult> {
        if self.read(|saved| saved.favorites.is_empty())? {
            return Ok(CheckResult { state: self.state()?, ..Default::default() });
        }
        let started = AtomicBool::new(false);
        let result = self.checking.get(CHECK, Duration::ZERO, || {
            started.store(true, Ordering::SeqCst);
            self.tell_state();
            self.check_all()
        });
        // Only now the state says that nothing is running any more.
        if started.load(Ordering::SeqCst) {
            self.tell_state();
        }
        result
    }

    fn check_all(&self) -> Result<CheckResult> {
        let targets = self.read(|saved| saved.favorites.clone())?;
        let total = targets.len();
        let completed = AtomicUsize::new(0);
        let check = |target: &FavoriteRecord| {
            let progress = |pages, done| ArchiveProgress {
                source: self.source,
                operation: ScanOperation::Check,
                completed_authors: completed.load(Ordering::SeqCst),
                total_authors: total,
                author: target.creator.name.clone(),
                pages,
                posts: 0,
                done,
            };
            let result = self.scan(&target.creator, &progress(0, false)).and_then(|posts| self.compare(target, posts));
            completed.fetch_add(1, Ordering::SeqCst);
            (self.on_progress)(progress(0, true));
            result.map_err(|error| CheckFailure { creator: target.creator.clone(), error: error.to_string() })
        };
        let mut result = CheckResult { total, ..Default::default() };
        for outcome in task::parallel(targets.iter().map(|target| || check(target)).collect(), 2) {
            match outcome {
                Ok(Compared::Known) => result.checked += 1,
                Ok(Compared::First) => {
                    result.checked += 1;
                    result.baselines += 1;
                }
                Ok(Compared::Removed) => {}
                Err(failure) => result.failures.push(failure),
            }
        }
        if result.failures.is_empty() {
            let now = (self.now)();
            self.change(|saved| {
                saved.last_checked_at = now;
                saved.auto_check_error.clear();
            })?;
        }
        result.state = ArchiveState { checking: false, ..self.state()? };
        Ok(result)
    }

    /// Notes what is new or different in the posts of an author.
    fn compare(&self, target: &FavoriteRecord, posts: Vec<PostRecord>) -> Result<Compared> {
        let now = (self.now)();
        let key = key_of(&target.creator);
        self.change(|saved| {
            // An author removed meanwhile, or removed and added again, is not brought back.
            let favorite = saved
                .favorites
                .iter_mut()
                .find(|favorite| key_of(&favorite.creator) == key && favorite.added_at == target.added_at);
            let Some(favorite) = favorite else { return Compared::Removed };
            let mut known: HashMap<String, usize> =
                favorite.snapshot.iter().enumerate().map(|(place, post)| (post.id.clone(), place)).collect();
            for post in posts {
                let newest = post.added.max(post.edited).max(post.published);
                favorite.creator.updated = favorite.creator.updated.max(newest);
                let kind = match known.get(&post.id).map(|place| &favorite.snapshot[*place]) {
                    None => Some(ChangeKind::New),
                    Some(before) if post.edited > before.edited || post.revision != before.revision => Some(ChangeKind::Edited),
                    Some(_) => None,
                };
                if let Some(kind) = kind.filter(|_| favorite.snapshot_ready) {
                    note(&mut favorite.changes, &post, kind, now);
                }
                match known.get(&post.id) {
                    Some(place) => favorite.snapshot[*place] = post,
                    None => {
                        known.insert(post.id.clone(), favorite.snapshot.len());
                        favorite.snapshot.push(post);
                    }
                }
            }
            let first = !favorite.snapshot_ready;
            favorite.snapshot_ready = true;
            favorite.checked_at = now;
            favorite.missing = false;
            if first { Compared::First } else { Compared::Known }
        })
    }

    pub(super) fn get_updates(&self, request: &UpdateRequest) -> Result<ArchivePage<Post>> {
        let mut posts: Vec<Post> = self.read(|saved| {
            let changes = saved.favorites.iter().flat_map(|favorite| favorite.changes.iter().map(move |change| (favorite, change)));
            changes.map(|(favorite, change)| self.changed_post(&favorite.creator, change)).collect()
        })?;
        let services: BTreeSet<String> = posts.iter().map(|post| post.service.clone()).collect();
        let services = services.into_iter().collect();
        let query = request.query.trim().to_lowercase();
        posts.retain(|post| {
            request.service.as_ref().is_none_or(|service| post.service == *service)
                && (query.is_empty() || format!("{} {}", post.title, post.creator.name).to_lowercase().contains(&query))
        });
        let detected = |post: &Post| post.change.as_ref().map_or(0, |change| change.detected_at);
        posts.sort_by_key(|post| Reverse((detected(post), post.edited, post.published)));
        Ok(page_of(&posts, request.offset, services, Clone::clone))
    }

    fn changed_post(&self, creator: &Creator, change: &ChangeRecord) -> Post {
        let key = key_of(creator);
        let record = &change.post;
        let mut post = Post::new(self.source, key.0.clone(), record.id.clone());
        post.url = post_url(self.source, &key, &record.id);
        post.user = key.1;
        post.creator = creator.clone();
        post.title = record.title.clone();
        post.published = record.published;
        post.edited = record.edited;
        post.added = record.added;
        post.thumbnail = record.thumbnail.clone();
        post.preview_only = record.preview_only;
        post.change =
            Some(PostChange { kind: change.change_kind, detected_at: change.detected_at, token: change.change_token.clone() });
        post
    }

    /// Checks if that was not done today. Nothing when there was no reason to.
    pub(super) fn check_daily(&self) -> Result<DailyCheck> {
        let now = (self.now)();
        let today = time::local_day(now);
        // The day is taken before anything is asked: a restart or a failure does not repeat it.
        let due = self.read(|saved| {
            !saved.favorites.is_empty()
                && saved.last_auto_check_day != today
                && time::local_day(saved.last_checked_at) != today
        })? && !self.checking.is_running(CHECK);
        if !due {
            return Ok(None);
        }
        let reserved = self.change(|saved| {
            let free = saved.last_auto_check_day != today;
            saved.last_auto_check_day = today.clone();
            saved.last_auto_check_at = now;
            saved.auto_check_error.clear();
            free
        })?;
        if !reserved {
            return Ok(None);
        }
        let result = self.check_updates();
        let problem = match &result {
            Ok(result) if result.failures.is_empty() => None,
            Ok(result) => {
                let failures: Vec<String> =
                    result.failures.iter().map(|failure| format!("{}：{}", failure.creator.name, failure.error)).collect();
                Some(t!("backend.pawchive.dailyCheckIncomplete", path = failures.join("；")))
            }
            Err(error) => {
                let (before, after) = (t!("backend.pawchive.dailyCheckFailedPrefix"), t!("backend.pawchive.dailyCheckRetrySuffix"));
                Some(format!("{before}{error}{after}"))
            }
        };
        if let Some(problem) = problem {
            self.change(|saved| saved.auto_check_error = problem)?;
        }
        self.tell_state();
        result.map(Some)
    }
}

pub(super) enum Compared {
    Known,
    /// The author was never read before.
    First,
    /// The user removed the author meanwhile.
    Removed,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market::{
        pawchive::{CreatorRequest, CreatorSort, PostRequest, records::record_from},
        sites::{fetch::Reply, post::PostRef},
    };
    use crate::support::hash;
    use std::sync::atomic::AtomicI64;
    use url::Url;

    const HOUR: i64 = 3_600_000;

    /// A site with two authors of the same number and 52 posts of one of them.
    struct Site {
        folder: tempfile::TempDir,
        authors: Value,
        posts: Mutex<Vec<Value>>,
        calls: Mutex<Vec<String>>,
        /// Answers with an error: every request, or those for the second page.
        fail: Mutex<&'static str>,
        now: AtomicI64,
    }

    fn date(text: &str) -> i64 {
        time::archive(&json!(text))
    }

    fn patreon() -> Creator {
        Creator { service: "patreon".into(), id: "123".into(), ..Default::default() }
    }

    fn fanbox() -> Creator {
        Creator { service: "fanbox".into(), ..patreon() }
    }

    impl Site {
        fn new() -> Arc<Self> {
            let post = |index: usize| {
                json!({ "id": (1000 - index).to_string(), "user": "123", "service": "patreon", "title": format!("历史帖子 {index}"),
                    "content": "<p>Original</p>", "published": "2026-08-11T00:25:35", "edited": "2026-08-11T00:25:35", "attachments": [] })
            };
            Arc::new(Self {
                folder: tempfile::tempdir().unwrap(),
                authors: json!([
                    { "id": "123", "service": "patreon", "name": "测试作者", "updated": 1786440000 },
                    { "id": "123", "service": "fanbox", "name": "另一平台", "updated": 1786440000 }]),
                posts: Mutex::new((0..52).map(post).collect()),
                calls: Mutex::default(),
                fail: Mutex::new(""),
                now: AtomicI64::new(date("2026-09-01T00:00:00Z")),
            })
        }

        fn answer(&self, source: Source, address: &str) -> Reply {
            let url = Url::parse(address).unwrap();
            assert_eq!(url.host_str(), Url::parse(source.home()).unwrap().host_str());
            let endpoint = url.path().trim_start_matches("/api/v1").to_owned();
            let offset: usize = url
                .query_pairs()
                .find(|(name, _)| name == "o")
                .map_or(0, |(_, value)| value.parse().unwrap());
            lock(&self.calls).push(format!("{endpoint}{}", url.query().map(|query| format!("?{query}")).unwrap_or_default()));
            let kemono = source == Source::Kemono;
            let content_type = if kemono { "text/css; charset=utf-8" } else { "application/json" }.to_owned();
            let fail = *lock(&self.fail);
            if fail == "all" || fail == "page2" && offset == 50 {
                return Reply { status: 503, content_type, body: b"{}".to_vec(), ..Default::default() };
            }
            let posts = lock(&self.posts);
            let page = || posts.iter().skip(offset).take(50).cloned().collect::<Vec<_>>();
            let data = if endpoint == "/creators" {
                self.authors.clone()
            } else if endpoint.ends_with("/profile") {
                let service = endpoint.split('/').nth(1).unwrap();
                self.authors.as_array().unwrap().iter().find(|author| author["service"] == service).unwrap().clone()
            } else if let Some((_, id)) = endpoint.split_once("/post/") {
                let post = posts.iter().find(|post| post["id"] == id).unwrap().clone();
                if kemono { json!({ "post": post }) } else { post }
            } else if endpoint.starts_with("/fanbox") {
                json!([])
            } else if kemono && endpoint.contains("/user/") {
                json!({ "props": { "count": posts.len() }, "results": page() })
            } else if kemono {
                json!({ "count": posts.len(), "posts": page() })
            } else {
                json!(page())
            };
            Reply { status: 200, url: address.into(), content_type, body: data.to_string().into_bytes() }
        }

        /// The archive as the program opens it at its next start.
        fn open(self: &Arc<Self>, source: Source) -> Archive {
            let (site, clock) = (self.clone(), self.clone());
            Archive {
                ask: Box::new(move |url| Ok(site.answer(source, url))),
                now: Box::new(move || clock.now.load(Ordering::SeqCst)),
                ..Archive::new(source, self.folder.path())
            }
        }

        fn pawchive(self: &Arc<Self>) -> Archive {
            self.open(Source::Pawchive)
        }

        fn change(&self, place: usize, field: &str, value: impl Into<Value>) {
            lock(&self.posts)[place][field] = value.into();
        }

        fn add_post(&self, id: &str) {
            let mut posts = lock(&self.posts);
            let mut post = posts[0].clone();
            post["id"] = json!(id);
            post["title"] = json!("新增模组");
            post["published"] = json!("2026-09-12T12:00:00");
            posts.insert(0, post);
        }

        fn first_pages(&self) -> usize {
            lock(&self.calls).iter().filter(|call| call.ends_with("?o=0")).count()
        }
    }

    fn updates(archive: &Archive) -> Vec<Post> {
        archive.get_updates(&UpdateRequest::default()).unwrap().items
    }

    fn unread(archive: &Archive) -> usize {
        archive.state().unwrap().post_update_count
    }

    #[test]
    fn a_favourite_starts_without_updates_and_then_shows_new_and_edited_posts() {
        let site = Site::new();
        let archive = site.pawchive();
        archive.set_favorite(&patreon(), true).unwrap();
        assert!(lock(&site.calls).contains(&"/patreon/user/123?o=50".to_owned()));
        assert_eq!(unread(&archive), 0);
        site.change(51, "edited", "2026-09-11T15:15:06");
        site.add_post("new-post");
        site.now.fetch_add(HOUR, Ordering::SeqCst);
        let result = archive.check_updates().unwrap();
        assert_eq!((result.checked, result.state.post_update_count, result.state.checking), (1, 2, false));
        let found = updates(&archive);
        let kind = |id: &str| found.iter().find(|post| post.id == id).unwrap().change.as_ref().unwrap().kind;
        assert_eq!((kind("new-post"), kind("949")), (ChangeKind::New, ChangeKind::Edited));
        let edited = found.iter().find(|post| post.id == "949").unwrap();
        assert_eq!((edited.published, edited.edited), (date("2026-08-11T00:25:35"), date("2026-09-11T15:15:06")));
        assert_eq!(archive.check_updates().unwrap().state.post_update_count, 2, "checking does not mark as read");

        let archive = site.pawchive();
        assert_eq!(unread(&archive), 2, "a restart does not either");
        let token = archive.state().unwrap().favorites[0].read_token.clone();
        site.change(52, "edited", "2026-09-12T15:15:06");
        archive.check_updates().unwrap();
        archive.mark_read(&MarkRead::Creator { creator: patreon(), token }).unwrap();
        assert_eq!(unread(&archive), 2, "an old token does not hide a newer edit");
        let change = updates(&archive).into_iter().find(|post| post.id == "949").unwrap().change.unwrap();
        archive.mark_read(&MarkRead::Post { creator: patreon(), post_id: "949".into(), token: change.token }).unwrap();
        assert_eq!(unread(&archive), 1);
        let token = archive.state().unwrap().favorites[0].read_token.clone();
        archive.mark_read(&MarkRead::Creator { creator: patreon(), token }).unwrap();
        assert_eq!(archive.check_updates().unwrap().state.post_update_count, 0, "what was read does not come back");
    }

    #[test]
    fn everything_can_be_marked_as_read_but_not_what_was_never_seen() {
        let site = Site::new();
        let archive = site.pawchive();
        archive.set_favorite(&patreon(), true).unwrap();
        site.change(51, "edited", "2026-09-11T15:15:06");
        site.add_post("new-post");
        archive.check_updates().unwrap();
        let tokens = |archive: &Archive| {
            let favorites = archive.state().unwrap().favorites;
            let tokens = favorites.iter().map(|item| (format!("{}:{}", item.creator.service, item.creator.id), item.read_token.clone()));
            MarkRead::All { tokens: Some(tokens.collect()) }
        };
        let old = tokens(&archive);
        site.change(52, "edited", "2026-09-12T18:00:00");
        archive.check_updates().unwrap();
        assert_eq!(archive.mark_read(&old).unwrap().post_update_count, 2);
        assert_eq!(archive.mark_read(&tokens(&archive)).unwrap().post_update_count, 0);
    }

    #[test]
    fn another_text_or_file_is_found_without_a_new_edit_date() {
        let site = Site::new();
        let archive = site.pawchive();
        archive.set_favorite(&patreon(), true).unwrap();
        site.change(50, "content", "<p>Replacement download link</p>");
        site.change(51, "attachments", json!([{ "name": "new.zip", "path": "/aa/bb/new.zip" }]));
        archive.check_updates().unwrap();
        assert_eq!(updates(&archive).iter().filter(|post| post.change.as_ref().unwrap().kind == ChangeKind::Edited).count(), 2);
    }

    #[test]
    fn a_failed_page_changes_nothing_and_is_reported() {
        let site = Site::new();
        let archive = site.pawchive();
        archive.set_favorite(&patreon(), true).unwrap();
        archive.set_favorite(&fanbox(), true).unwrap();
        let file = archive.file("favorites");
        let before: Value = json_store::read(&file).unwrap();
        site.change(0, "edited", "2026-09-11T15:15:06");
        *lock(&site.fail) = "page2";
        let result = archive.check_updates().unwrap();
        assert_eq!((result.checked, result.failures.len()), (1, 1));
        assert_eq!((result.state.last_checked_at, result.state.post_update_count), (0, 0));
        assert_eq!(json_store::read::<Value>(&file).unwrap()["favorites"][0], before["favorites"][0]);
        *lock(&site.fail) = "";
        assert_eq!(archive.check_updates().unwrap().state.post_update_count, 1);
    }

    #[test]
    fn an_old_directory_is_shown_when_the_site_is_down_and_portraits_get_current_addresses() {
        let site = Site::new();
        let archive = site.pawchive();
        archive.list_creators(&CreatorRequest::default()).unwrap();
        archive.set_favorite(&patreon(), true).unwrap();
        archive.set_favorite(&fanbox(), true).unwrap();
        archive.set_favorite(&fanbox(), false).unwrap();
        let files = [archive.file("favorites"), archive.file("creators-cache")];
        for file in &files {
            let mut kept: Value = json_store::read(file).unwrap();
            let list = if kept["favorites"].is_array() { "favorites" } else { "creators" };
            for author in kept[list].as_array_mut().unwrap() {
                author["avatar"] = json!("https://img.pawchive.pw/icons/patreon/123");
            }
            json_store::write(file, &kept).unwrap();
        }
        let before = files.each_ref().map(|file| std::fs::read(file).unwrap());
        *lock(&site.fail) = "all";
        site.now.fetch_add(HOUR, Ordering::SeqCst);
        let archive = site.pawchive();
        let avatar = "https://pawchive.pw/icons/patreon/123";
        assert_eq!(archive.state().unwrap().favorites[0].creator.avatar, avatar);
        let page = archive.list_creators(&CreatorRequest { sort: CreatorSort::Name, ..Default::default() }).unwrap();
        assert!(page.stale && page.warning.contains("本地缓存"));
        assert_eq!(page.items.iter().map(|item| item.creator.name.as_str()).collect::<Vec<_>>(), ["测试作者", "另一平台"]);
        assert_eq!((page.items[0].creator.avatar.as_str(), page.items[0].favorite), (avatar, true));
        assert_eq!((page.total, page.services), (Some(2), vec!["fanbox".to_owned(), "patreon".to_owned()]));
        assert_eq!(files.each_ref().map(|file| std::fs::read(file).unwrap()), before, "reading writes nothing");

        std::fs::write(&files[0], "broken").unwrap();
        let archive = site.pawchive();
        assert!(archive.state().unwrap_err().to_string().contains("原文件已保留"));
        assert!(archive.set_favorite(&patreon(), false).is_err());
        assert_eq!(std::fs::read(&files[0]).unwrap(), b"broken");
    }

    #[test]
    fn a_site_that_repeats_a_page_is_not_read_forever() {
        let site = Site::new();
        let mut archive = site.pawchive();
        let answers = site.clone();
        archive.ask = Box::new(move |url| {
            Ok(answers.answer(Source::Pawchive, &if url.ends_with("/profile") { url.to_owned() } else { url.split('?').next().unwrap().to_owned() }))
        });
        assert!(archive.set_favorite(&patreon(), true).unwrap_err().to_string().contains("重复分页"));
        assert!(archive.state().unwrap().favorites.is_empty());
    }

    #[test]
    fn bad_names_and_short_searches_are_refused_and_checks_are_shared() {
        let site = Site::new();
        let archive = site.pawchive();
        let bad = PostRequest { creator: Some(Creator { id: "../bad".into(), ..patreon() }), ..Default::default() };
        assert!(archive.list_posts(&bad).unwrap_err().to_string().contains("信息无效"));
        let short = PostRequest { query: "a".into(), ..Default::default() };
        assert!(archive.list_posts(&short).unwrap_err().to_string().contains("3 个字符"));
        archive.set_favorite(&patreon(), true).unwrap();
        lock(&site.calls).clear();
        let slow = Archive {
            ask: {
                let site = site.clone();
                Box::new(move |url| {
                    std::thread::sleep(Duration::from_millis(60));
                    Ok(site.answer(Source::Pawchive, url))
                })
            },
            ..site.pawchive()
        };
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| slow.check_updates().unwrap());
            }
        });
        assert_eq!(site.first_pages(), 1);
    }

    #[test]
    fn a_daily_check_runs_once_per_calendar_day_whatever_its_result() {
        use chrono::TimeZone as _;
        let local = |day, hour, minute| chrono::Local.with_ymd_and_hms(2026, 10, day, hour, minute, 0).unwrap().timestamp_millis();
        let site = Site::new();
        site.now.store(local(5, 23, 59), Ordering::SeqCst);
        let archive = site.pawchive();
        assert_eq!(archive.check_daily().unwrap(), None, "without favourites the day is not used up");
        archive.set_favorite(&patreon(), true).unwrap();
        lock(&site.calls).clear();
        *lock(&site.fail) = "all";
        assert_eq!(archive.check_daily().unwrap().unwrap().failures.len(), 1);
        let state = archive.state().unwrap();
        assert_eq!(state.last_auto_check_day, "2026-10-05");
        assert!(state.auto_check_error.contains("自动检查未完成"));
        assert_eq!(site.pawchive().check_daily().unwrap(), None);
        assert_eq!(site.first_pages(), 1);
        *lock(&site.fail) = "";
        site.now.store(local(6, 0, 1), Ordering::SeqCst);
        let archive = site.pawchive();
        assert!(archive.check_daily().unwrap().is_some(), "midnight is enough");
        assert_eq!(archive.state().unwrap().auto_check_error, "");
        site.now.store(local(7, 9, 0), Ordering::SeqCst);
        archive.check_updates().unwrap();
        assert_eq!(archive.check_daily().unwrap(), None, "a check by hand counts");
    }

    #[test]
    fn a_post_keeps_all_pictures_and_drops_bad_paths() {
        let site = Site::new();
        let cover = json!({ "name": "cover.jpg", "path": "/aa/bb/cover.jpg" });
        site.change(0, "file", cover.clone());
        site.change(
            0,
            "attachments",
            json!([cover, { "name": "second.PNG", "path": "/aa/bb/second.PNG" }, { "name": "preview.webp", "path": "/aa/bb/preview.webp", "preview_only": true },
                { "name": "mod.zip", "path": "/aa/bb/mod.zip" }, { "name": "bad.png", "path": "/../bad.png" }]),
        );
        let reference = PostRef { service: "patreon".into(), user: "123".into(), id: "1000".into(), ..Default::default() };
        let post = site.pawchive().get_post(&reference).unwrap();
        assert_eq!(post.images.len(), 3);
        assert_eq!(post.images[0].url, "https://file.pawchive.pw/data/aa/bb/cover.jpg?f=cover.jpg");
        assert_eq!(post.images[1].thumbnail, "https://img.pawchive.pw/thumbnail/data/aa/bb/second.PNG");
        assert_eq!(post.images[2].url, post.images[2].thumbnail);
        assert_eq!(post.creator.avatar, "https://pawchive.pw/icons/patreon/123");
        assert_eq!(post.files().len(), 1);
        assert_eq!(post.content.plain_text(), "Original");
        let post = site.open(Source::Kemono).get_post(&reference).unwrap();
        assert_eq!(post.url, "https://kemono.cr/patreon/user/123/post/1000");
        assert_eq!(post.images[0].url, "https://kemono.cr/data/aa/bb/cover.jpg?f=cover.jpg");
        assert_eq!(post.creator.avatar, "https://img.kemono.cr/icons/patreon/123");
    }

    #[test]
    fn the_two_archives_keep_apart_what_they_know() {
        let site = Site::new();
        let (pawchive, kemono) = (site.pawchive(), site.open(Source::Kemono));
        assert_eq!(kemono.list_creators(&CreatorRequest::default()).unwrap().total, Some(2));
        assert_eq!(kemono.list_posts(&PostRequest::default()).unwrap().items.len(), 50);
        let second = PostRequest { creator: Some(patreon()), offset: 50, ..Default::default() };
        let page = kemono.list_posts(&second).unwrap();
        assert_eq!((page.items.len(), page.has_more), (2, false));
        assert_eq!(page.items[0].creator.name, "测试作者");
        kemono.set_favorite(&patreon(), true).unwrap();
        assert!(lock(&site.calls).contains(&"/patreon/user/123/posts?o=50".to_owned()));
        assert!(pawchive.state().unwrap().favorites.is_empty());
        site.change(51, "content", "Edited on Kemono");
        assert_eq!(kemono.check_updates().unwrap().state.post_update_count, 1);
        assert!(kemono.file("favorites").ends_with("kemono-favorites.json"));
    }

    /// The favourites file is shared with the JavaScript manager, which wrote this one.
    #[test]
    fn revisions_and_tokens_are_the_ones_the_javascript_manager_computes() {
        let post = json!({ "id": "7", "user": "1", "service": "patreon", "title": "A \"b\" 中\u{1}", "content": "x\ny",
            "file": { "name": "c.png", "path": "/aa/c.png" },
            "attachments": [{ "name": "b", "path": "/bb/2.zip" }, { "name": "a", "path": "/bb/1.zip" }, { "name": "u", "path": "/bb/_.zip" }] });
        let record = record_from(&post, Source::Pawchive).unwrap();
        let text = r#"["A \"b\" 中\u0001","x\ny","/aa/c.png","c.png",[["/bb/_.zip","u"],["/bb/1.zip","a"],["/bb/2.zip","b"]]]"#;
        assert_eq!(record.revision, hash::sha256(text));
        let mut changes = Vec::new();
        note(&mut changes, &PostRecord { edited: 1786407935000, revision: "r".into(), ..record }, ChangeKind::Edited, 5);
        assert_eq!(changes[0].change_token, hash::sha256(r#"["7",1786407935000,"r"]"#));
        assert_eq!(read_token(&changes), hash::sha256(format!(r#"[["7","{}"]]"#, changes[0].change_token)));
        let saved = serde_json::to_value(&changes[0]).unwrap();
        let fields: Vec<&String> = saved.as_object().unwrap().keys().collect();
        assert_eq!(fields, ["id", "title", "published", "edited", "added", "revision", "thumbnail", "previewOnly", "changeKind", "detectedAt", "changeToken"]);
    }
}
