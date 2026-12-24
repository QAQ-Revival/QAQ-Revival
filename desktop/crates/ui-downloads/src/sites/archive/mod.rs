//! Kemono and Pawchive: the new posts of favourite authors, and everything else that is there.

mod bar;
mod content;
mod rail;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use qaqr_core::{
    api::sites::{
        ARCHIVE_PROGRESS, ARCHIVE_STATE_CHANGED, ArchivePage, ArchiveProgress, ArchiveState, CheckResult, Creator,
        CreatorItem, CreatorRequest, CreatorSort, Favorite, MarkRead, Post, PostRequest, ScanOperation, Source,
        UpdateRequest, archive_check_updates, archive_get_state, archive_get_updates, archive_list_creators,
        archive_list_posts, archive_mark_read, archive_set_favorite,
    },
    error::Result,
    task,
    view::downloads::{date_time, is_search_too_short},
};
use qaqr_ui::prelude::*;

use super::{
    Shared,
    card::Heart,
    failure::Failure,
    feed::{Chunk, Feed, Load},
    post::{OpenedPost, PostEvent, PostSheet},
};

/// What the content shows.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Place {
    /// New and edited posts of the favourites.
    Updates,
    /// The newest posts of everybody.
    Latest,
    /// The directory of all authors.
    Authors,
    /// The posts of one author, by [`author_key`].
    Author(String),
}

enum Content {
    Posts(Feed<Arc<Post>, usize>),
    Authors(Feed<CreatorItem, usize>),
}

/// A place with its search and what was read there. It stays when another one is shown.
struct Shelf {
    /// What the field holds.
    typed: SharedString,
    /// What was searched for.
    query: String,
    service: Option<String>,
    services: Vec<String>,
    sort: CreatorSort,
    content: Content,
}

/// The list of favourites at the left.
struct Rail {
    typed: SharedString,
    service: Option<String>,
    sort: CreatorSort,
    /// Positions in the favourites.
    shown: Vec<usize>,
    scroll: qaqr_ui::collection::VirtualState,
}

pub struct ArchiveView {
    source: Source,
    shared: Shared,
    state: ArchiveState,
    /// The favourites were read. Until then none can be changed.
    ready: bool,
    unreadable: Option<Failure>,
    place: Place,
    /// Where the way back from an author leads.
    home: Place,
    /// The user went somewhere himself.
    chosen: bool,
    /// Authors that were opened, by key.
    known: HashMap<String, Creator>,
    /// Those of them that are no favourites, in the order they were opened.
    opened: Vec<String>,
    shelves: HashMap<Place, Shelf>,
    rail: Rail,
    /// Authors whose heart is being saved.
    saving: HashSet<String>,
    checking: bool,
    marking: bool,
    progress: Option<ArchiveProgress>,
    /// The directory could not be refreshed, and since when it is as it is.
    warning: Option<SharedString>,
    post: Option<OpenedPost>,
}

pub(super) fn author_key(creator: &Creator) -> String {
    format!("{}:{}", creator.service, creator.id)
}

impl ArchiveView {
    pub fn new(source: Source, shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.look, |_, _, cx| cx.notify()).detach();
        cx.spawn(async move |this, cx| {
            let mut changes = ARCHIVE_STATE_CHANGED.stream();
            while let Some(change) = changes.next().await {
                let alive = this.update(cx, |this: &mut Self, cx| {
                    if change.source == source {
                        match change.state {
                            Ok(state) => this.receive_state(state, cx),
                            Err(error) => Toast::new(error).danger().show(cx),
                        }
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let mut events = ARCHIVE_PROGRESS.stream();
            while let Some(progress) = events.latest().await {
                let alive = this.update(cx, |this: &mut Self, cx| {
                    if progress.source == source {
                        this.progress = Some(progress);
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut this = Self {
            source,
            shared,
            state: ArchiveState::default(),
            ready: false,
            unreadable: None,
            place: Place::Updates,
            home: Place::Updates,
            chosen: false,
            known: HashMap::new(),
            opened: Vec::new(),
            shelves: HashMap::new(),
            rail: Rail {
                typed: SharedString::default(),
                service: None,
                sort: CreatorSort::default(),
                shown: Vec::new(),
                scroll: qaqr_ui::collection::VirtualState::new(cx),
            },
            saving: HashSet::new(),
            checking: false,
            marking: false,
            progress: None,
            warning: None,
            post: None,
        };
        this.load_state(cx);
        this
    }

    fn load_state(&mut self, cx: &mut Context<Self>) {
        let source = self.source;
        self.unreadable = None;
        cx.spawn(async move |this, cx| {
            let answer = task::attempt(move || archive_get_state(source)).await;
            let _ = this.update(cx, |this, cx| match answer {
                Ok(state) => {
                    // Someone without favourites has no updates to look at.
                    if !this.chosen && state.favorites.is_empty() {
                        this.place = Place::Latest;
                        this.home = Place::Latest;
                    }
                    this.receive_state(state, cx);
                    this.enter(this.place.clone(), cx);
                }
                Err(error) => {
                    this.unreadable = Some(error.into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn receive_state(&mut self, state: ArchiveState, cx: &mut Context<Self>) {
        let finished = self.state.checking && !state.checking;
        self.state = state;
        self.ready = true;
        self.unreadable = None;
        if !self.state.checking {
            self.progress = None;
        }
        self.order_rail();
        self.tell_sheet(cx);
        if finished && self.shelves.contains_key(&Place::Updates) {
            self.load(Place::Updates, Load::Again, false, cx);
        }
        cx.notify();
    }

    fn order_rail(&mut self) {
        let (rail, state) = (&mut self.rail, &self.state);
        rail.shown =
            qaqr_core::view::downloads::favorites(&state.favorites, &rail.typed, rail.service.as_deref(), rail.sort);
        let favorites: HashSet<String> = state.favorites.iter().map(|favorite| author_key(&favorite.creator)).collect();
        self.opened.retain(|key| !favorites.contains(key));
        if let Place::Author(key) = &self.place
            && !favorites.contains(key)
            && !self.opened.contains(key)
        {
            self.opened.push(key.clone());
        }
    }

    fn favorite(&self, key: &str) -> Option<&Favorite> {
        self.state.favorites.iter().find(|favorite| author_key(&favorite.creator) == key)
    }

    fn creator(&self, key: &str) -> Option<&Creator> {
        self.favorite(key).map(|favorite| &favorite.creator).or_else(|| self.known.get(key))
    }

    fn heart(&self, creator: &Creator) -> (Heart, SharedString) {
        let key = author_key(creator);
        let on = self.favorite(&key).is_some();
        let hint = if on {
            t!("downloads.archive.unfavoriteAuthor", name = creator.name)
        } else {
            t!("downloads.archive.favoriteAuthor", name = creator.name)
        };
        (Heart { on, busy: self.saving.contains(&key) }, hint.into())
    }

    /// Goes to a place as the user asked for.
    fn go(&mut self, place: Place, cx: &mut Context<Self>) {
        self.chosen = true;
        if !matches!(place, Place::Author(_)) {
            self.home = place.clone();
        }
        self.enter(place, cx);
    }

    fn enter(&mut self, place: Place, cx: &mut Context<Self>) {
        self.place = place.clone();
        if !self.shelves.contains_key(&place) {
            let content = match place {
                Place::Authors => Content::Authors(Feed::new(cx)),
                _ => Content::Posts(Feed::new(cx)),
            };
            let shelf = Shelf {
                typed: SharedString::default(),
                query: String::new(),
                service: None,
                services: Vec::new(),
                sort: CreatorSort::default(),
                content,
            };
            self.shelves.insert(place.clone(), shelf);
        }
        self.load(place, Load::First, false, cx);
        cx.notify();
    }

    fn open_author(&mut self, creator: Creator, cx: &mut Context<Self>) {
        if creator.id.is_empty() {
            return;
        }
        let key = author_key(&creator);
        self.known.entry(key.clone()).or_insert(creator);
        self.go(Place::Author(key), cx);
        self.order_rail();
        if let Some(item) = self.rail_position() {
            self.rail.scroll.reveal(item);
        }
    }

    /// Takes an author that is no favourite off the list, with what was read of him.
    fn close_author(&mut self, key: &str, cx: &mut Context<Self>) {
        let position = self.opened.iter().position(|other| other == key);
        self.opened.retain(|other| other != key);
        let place = Place::Author(key.to_owned());
        self.shelves.remove(&place);
        if self.place == place {
            let next = position.and_then(|position| self.opened.get(position).or(self.opened.last())).cloned();
            self.go(next.map_or_else(|| self.home.clone(), Place::Author), cx);
        }
        cx.notify();
    }

    fn load(&mut self, place: Place, load: Load, force: bool, cx: &mut Context<Self>) {
        let source = self.source;
        let creator = match &place {
            Place::Author(key) => self.creator(key).cloned(),
            _ => None,
        };
        let Some(shelf) = self.shelves.get_mut(&place) else { return };
        match &mut shelf.content {
            Content::Posts(feed) => {
                let Some(offset) = feed.begin(load) else { return };
                let (query, service) = (shelf.query.clone(), shelf.service.clone());
                let updates = place == Place::Updates;
                // The updates are on the disk, so a list that is read again keeps its length.
                let wanted = if load == Load::Again { feed.items.len() } else { 0 };
                let key = place.clone();
                feed.run(cx.spawn(async move |this, cx| {
                    settle(load, cx).await;
                    let answer = task::attempt(move || {
                        if updates {
                            let mut request = UpdateRequest { query, service, offset };
                            let mut page = archive_get_updates(source, &request)?;
                            while page.has_more && page.items.len() < wanted {
                                request.offset = page.offset + page.page_size;
                                let next = archive_get_updates(source, &request)?;
                                page = ArchivePage { items: [page.items, next.items].concat(), ..next };
                            }
                            Ok(page)
                        } else {
                            archive_list_posts(source, &PostRequest { creator, query, offset })
                        }
                    })
                    .await;
                    let _ = this.update(cx, |this, cx| {
                        let answer = this.remarks(&key, answer).map(|page| Chunk {
                            next: page.has_more.then_some(page.offset + page.page_size),
                            total: page.total,
                            items: page.items.into_iter().map(Arc::new).collect(),
                        });
                        if let Some(Shelf { content: Content::Posts(feed), .. }) = this.shelves.get_mut(&key) {
                            let failure = feed.receive(answer);
                            let more = feed.wants_more();
                            this.after_answer(key, failure, more, cx);
                        }
                    });
                }));
            }
            Content::Authors(feed) => {
                let Some(offset) = feed.begin(load) else { return };
                let request = CreatorRequest {
                    query: shelf.query.clone(),
                    service: shelf.service.clone(),
                    sort: shelf.sort,
                    offset,
                    force,
                    ..Default::default()
                };
                feed.run(cx.spawn(async move |this, cx| {
                    settle(load, cx).await;
                    let answer = task::attempt(move || archive_list_creators(source, &request)).await;
                    let _ = this.update(cx, |this, cx| {
                        let answer = this.remarks(&place, answer).map(|page| Chunk {
                            next: page.has_more.then_some(page.offset + page.page_size),
                            total: page.total,
                            items: page.items,
                        });
                        if let Some(Shelf { content: Content::Authors(feed), .. }) = this.shelves.get_mut(&place) {
                            let failure = feed.receive(answer);
                            let more = feed.wants_more();
                            this.after_answer(place, failure, more, cx);
                        }
                    });
                }));
            }
        }
        cx.notify();
    }

    fn after_answer(&mut self, place: Place, failure: Option<Failure>, more: bool, cx: &mut Context<Self>) {
        if let Some(failure) = failure {
            Toast::new(failure.message).danger().show(cx);
        }
        if more {
            self.load(place, Load::More, false, cx);
        }
        cx.notify();
    }

    /// Keeps what a page says besides its entries.
    fn remarks<T>(&mut self, place: &Place, answer: Result<ArchivePage<T>>) -> Result<ArchivePage<T>> {
        if let Ok(page) = &answer {
            if let Some(shelf) = self.shelves.get_mut(place)
                && !page.services.is_empty()
            {
                shelf.services.clone_from(&page.services);
            }
            self.warning = (!page.warning.is_empty()).then(|| {
                let since = date_time(page.cached_at).map(|date| t!("downloads.archive.cachedAt", date = date));
                format!("{}{}", page.warning, since.unwrap_or_default()).into()
            });
        }
        answer
    }

    /// Reads the place again, without what the program remembers.
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        qaqr_ui::picture::forget_failures(cx);
        if self.unreadable.is_some() {
            self.load_state(cx);
        }
        self.load(self.place.clone(), Load::Again, true, cx);
    }

    pub(super) fn is_loading(&self) -> bool {
        self.shelves.get(&self.place).is_some_and(|shelf| match &shelf.content {
            Content::Posts(feed) => feed.is_loading(),
            Content::Authors(feed) => feed.is_loading(),
        })
    }

    /// Updates and authors are searched while typing, the site itself only on Enter.
    fn type_query(&mut self, text: &SharedString, cx: &mut Context<Self>) {
        let place = self.place.clone();
        let Some(shelf) = self.shelves.get_mut(&place) else { return };
        shelf.typed = text.clone();
        let here = matches!(place, Place::Updates | Place::Authors);
        if here || (text.trim().is_empty() && !shelf.query.is_empty()) {
            self.search(cx);
        }
        cx.notify();
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let place = self.place.clone();
        let Some(shelf) = self.shelves.get_mut(&place) else { return };
        let query = shelf.typed.trim().to_owned();
        if matches!(place, Place::Latest | Place::Author(_)) && is_search_too_short(&query) {
            Toast::new(t!("downloads.archive.searchMinimum")).key("archive-search").show(cx);
            return;
        }
        if shelf.query != query {
            shelf.query = query;
            let load = if matches!(place, Place::Updates | Place::Authors) { Load::Refine } else { Load::Anew };
            self.load(place, load, false, cx);
        }
    }

    fn filter(&mut self, change: impl FnOnce(&mut Shelf), cx: &mut Context<Self>) {
        let place = self.place.clone();
        if let Some(shelf) = self.shelves.get_mut(&place) {
            change(shelf);
            self.load(place, Load::Anew, false, cx);
        }
    }

    fn clear_filters(&mut self, cx: &mut Context<Self>) {
        self.filter(
            |shelf| {
                shelf.typed = SharedString::default();
                shelf.query.clear();
                shelf.service = None;
            },
            cx,
        );
    }

    fn toggle_favorite(&mut self, creator: &Creator, cx: &mut Context<Self>) {
        let key = author_key(creator);
        if !self.ready || !self.saving.insert(key.clone()) {
            return;
        }
        let (source, creator) = (self.source, creator.clone());
        let favorite = self.favorite(&key).is_none();
        self.known.entry(key.clone()).or_insert_with(|| creator.clone());
        self.tell_sheet(cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let name = creator.name.clone();
            let answer = task::attempt(move || archive_set_favorite(source, &creator, favorite)).await;
            let _ = this.update(cx, |this, cx| {
                this.saving.remove(&key);
                match answer {
                    Ok(state) => {
                        this.receive_state(state, cx);
                        let text = if favorite {
                            t!("downloads.archive.authorFavorited", name = name)
                        } else {
                            t!("downloads.archive.authorUnfavorited", name = name)
                        };
                        Toast::new(text).success().show(cx);
                        if !favorite && let Some(shelf) = this.shelves.get_mut(&Place::Updates) {
                            if let Content::Posts(feed) = &mut shelf.content {
                                feed.retain(|post| author_key(&post.creator) != key);
                            }
                        }
                    }
                    Err(error) => Toast::new(Failure::from(error).message).danger().show(cx),
                }
                this.progress = None;
                this.tell_sheet(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn check(&mut self, cx: &mut Context<Self>) {
        if self.is_checking() || self.state.favorites.is_empty() {
            return;
        }
        self.checking = true;
        cx.notify();
        let source = self.source;
        cx.spawn(async move |this, cx| {
            let answer = task::attempt(move || archive_check_updates(source)).await;
            let _ = this.update(cx, |this, cx| {
                this.checking = false;
                match answer {
                    Ok(result) => {
                        report_check(&result, cx);
                        this.receive_state(result.state, cx);
                        this.load(Place::Updates, Load::Again, false, cx);
                    }
                    Err(error) => {
                        let message = Failure::from(error).message;
                        Toast::new(t!("downloads.archive.checkFailed", message = message)).danger().show(cx);
                    }
                }
                this.progress = None;
                cx.notify();
            });
        })
        .detach();
    }

    fn is_checking(&self) -> bool {
        self.checking || self.state.checking
    }

    /// Acknowledges changes and takes their posts off the list of updates.
    fn mark_read(&mut self, what: MarkRead, cx: &mut Context<Self>) {
        if self.marking {
            return;
        }
        self.marking = true;
        cx.notify();
        let source = self.source;
        cx.spawn(async move |this, cx| {
            let request = what.clone();
            let answer = task::attempt(move || archive_mark_read(source, &request)).await;
            let _ = this.update(cx, |this, cx| {
                this.marking = false;
                match answer {
                    Ok(state) => {
                        this.receive_state(state, cx);
                        this.withdraw(&what, cx);
                    }
                    Err(error) => Toast::new(Failure::from(error).message).danger().show(cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes what was acknowledged off the list of updates.
    fn withdraw(&mut self, what: &MarkRead, cx: &mut Context<Self>) {
        // Changes that came meanwhile stay unread, and are listed then.
        let left = match what {
            MarkRead::Post { .. } => false,
            MarkRead::Creator { creator, .. } => {
                self.favorite(&author_key(creator)).is_some_and(|favorite| favorite.unread())
            }
            MarkRead::All { .. } => self.state.post_update_count > 0,
        };
        let Some(Shelf { content: Content::Posts(feed), .. }) = self.shelves.get_mut(&Place::Updates) else { return };
        if left {
            return self.load(Place::Updates, Load::Again, false, cx);
        }
        feed.retain(|post| match what {
            MarkRead::Post { creator, post_id, .. } => {
                post.id != *post_id || author_key(&post.creator) != author_key(creator)
            }
            MarkRead::Creator { creator, .. } => author_key(&post.creator) != author_key(creator),
            MarkRead::All { .. } => false,
        });
        if feed.items.is_empty() {
            self.load(Place::Updates, Load::Again, false, cx);
        }
    }

    fn mark_post_read(&mut self, post: &Post, cx: &mut Context<Self>) {
        if let Some(change) = &post.change {
            let what = MarkRead::Post {
                creator: post.creator.clone(),
                post_id: post.id.clone(),
                token: change.token.clone(),
            };
            self.mark_read(what, cx);
        }
    }

    fn mark_author_read(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(favorite) = self.favorite(key) {
            let what = MarkRead::Creator { creator: favorite.creator.clone(), token: favorite.read_token.clone() };
            self.mark_read(what, cx);
        }
    }

    fn mark_all_read(&mut self, cx: &mut Context<Self>) {
        let unread = self.state.favorites.iter().filter(|favorite| favorite.unread());
        let tokens: BTreeMap<String, String> =
            unread.map(|favorite| (author_key(&favorite.creator), favorite.read_token.clone())).collect();
        self.mark_read(MarkRead::All { tokens: Some(tokens) }, cx);
    }

    fn open_post(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Shelf { content: Content::Posts(feed), .. }) = self.shelves.get_mut(&self.place) else { return };
        if index < feed.items.len() {
            feed.current = Some(index);
            let posts = feed.items.clone();
            self.show_posts(posts, index, window, cx);
        }
    }

    fn show_posts(&mut self, posts: Vec<Arc<Post>>, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (source, shared) = (self.source, self.shared.clone());
        let sheet = cx.new(|cx| PostSheet::new(source, posts, index, shared, cx));
        cx.subscribe_in(&sheet, window, Self::hear_post).detach();
        let closed = cx.weak_entity();
        self.post = Some(OpenedPost::open(
            sheet,
            move |_, cx| {
                let _ = closed.update(cx, |this, cx| {
                    this.post = None;
                    cx.notify();
                });
            },
            window,
            cx,
        ));
        self.tell_sheet(cx);
        cx.notify();
    }

    /// Opens a post by `service:user:id`, which need not be in a list.
    pub(super) fn open_item(&mut self, item: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut parts = item.splitn(3, ':');
        let (Some(service), Some(user), Some(id)) = (parts.next(), parts.next(), parts.next()) else { return };
        let mut post = Post::new(self.source, service, id);
        post.user = user.to_owned();
        post.creator = self.creator(&format!("{service}:{user}")).cloned().unwrap_or_else(|| Creator {
            service: service.to_owned(),
            id: user.to_owned(),
            ..Default::default()
        });
        self.show_posts(vec![Arc::new(post)], 0, window, cx);
    }

    pub(super) fn search_for(&mut self, text: SharedString, cx: &mut Context<Self>) {
        self.go(Place::Latest, cx);
        if let Some(shelf) = self.shelves.get_mut(&Place::Latest) {
            shelf.typed = text;
        }
        self.search(cx);
    }

    fn hear_post(&mut self, _: &Entity<PostSheet>, event: &PostEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            PostEvent::Close => {
                if let Some(post) = &self.post {
                    post.close(window, cx);
                }
            }
            PostEvent::Author(creator) => {
                if let Some(post) = &self.post {
                    post.close(window, cx);
                }
                self.open_author(creator.clone(), cx);
            }
            PostEvent::Favorite(creator) => self.toggle_favorite(creator, cx),
            PostEvent::Read(post) => self.mark_post_read(post, cx),
            // Keeps the place in the wall at the post that is shown.
            PostEvent::Shown(key) => {
                if let Some(Shelf { content: Content::Posts(feed), .. }) = self.shelves.get_mut(&self.place)
                    && let Some(index) = feed.position(key)
                {
                    feed.current = Some(index);
                    feed.scroll.reveal(index);
                }
                self.tell_sheet(cx);
                cx.notify();
            }
            PostEvent::Link(url) => super::open_in_browser(url.clone(), cx),
            PostEvent::Verify(url) => super::open_in_browser(url.clone(), cx),
        }
    }

    /// The sheet shows the heart of the author too.
    fn tell_sheet(&mut self, cx: &mut Context<Self>) {
        let Some(opened) = &self.post else { return };
        let sheet = opened.sheet.clone();
        let creator = sheet.read(cx).post().creator.clone();
        let heart = self.ready.then(|| self.heart(&creator));
        sheet.update(cx, |sheet, cx| sheet.set_heart(heart, cx));
    }

    /// What goes on, for the row of the sources.
    pub(super) fn status(&self) -> Option<super::Status> {
        use qaqr_ui::label::Tone;
        if let Some(progress) = &self.progress {
            let status = match progress.operation {
                ScanOperation::Favorite => t!("downloads.archive.creatingBaselines"),
                ScanOperation::Check => t!("downloads.archive.progressLabel"),
            };
            let rest = if progress.done {
                t!("downloads.archive.completedSuffix")
            } else {
                t!("downloads.archive.pageProgress", pages = progress.pages, posts = progress.posts)
            };
            let text = t!(
                "downloads.archive.checkProgress",
                status = status,
                completedAuthors = progress.completed_authors,
                totalAuthors = progress.total_authors,
                author = progress.author,
                otherStatus = rest,
            );
            return Some(super::Status { text: text.into(), tone: Tone::Neutral, running: true });
        }
        if !self.state.auto_check_error.is_empty() {
            let text = self.state.auto_check_error.clone().into();
            return Some(super::Status { text, tone: Tone::Danger, running: false });
        }
        let warning = self.warning.clone()?;
        Some(super::Status { text: warning, tone: Tone::Warning, running: false })
    }
}

/// A command of the view for a control that hands over no event.
fn command(
    cx: &Context<ArchiveView>,
    run: impl Fn(&mut ArchiveView, &mut Context<ArchiveView>) + Clone + 'static,
) -> impl Fn(&mut Window, &mut App) + Clone + 'static {
    let view = cx.weak_entity();
    move |_, cx| {
        let _ = view.update(cx, |view, cx| run(view, cx));
    }
}

/// Waits until the user stopped typing. The next letter drops the request that waits.
async fn settle(load: Load, cx: &AsyncApp) {
    if load == Load::Refine {
        cx.background_executor().timer(Duration::from_millis(120)).await;
    }
}

fn report_check(result: &CheckResult, cx: &mut App) {
    let partial = !result.failures.is_empty();
    let status =
        if partial { t!("downloads.archive.checkPartial") } else { t!("downloads.archive.checkComplete") };
    let baselines = if result.baselines > 0 {
        t!("downloads.archive.baselinesCreated", baselines = result.baselines)
    } else {
        String::new()
    };
    let text = t!(
        "downloads.archive.checkResult",
        status = status,
        checked = result.checked,
        total = result.total,
        postUpdateCount = result.state.post_update_count,
        otherStatus = baselines,
    );
    if partial {
        let failures: Vec<String> =
            result.failures.iter().map(|failure| format!("{}：{}", failure.creator.name, failure.error)).collect();
        let detail = t!("downloads.archive.checkErrors", map = failures.join("；"));
        Toast::new(text).warning().detail(detail).show(cx);
    } else {
        Toast::new(text).success().show(cx);
    }
}

impl Render for ArchiveView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        qaqr_ui::panes::Panes::new("archive", "qaqr.downloads.panes")
            .list(self.render_rail(cx))
            .content(self.render_content(cx))
    }
}
