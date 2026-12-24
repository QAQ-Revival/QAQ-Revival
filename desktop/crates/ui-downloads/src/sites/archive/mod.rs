//! Kemono and Pawchive: the new posts of favourite authors, and everything else that is there.

mod bar;
mod content;
mod favorites;
mod loading;
mod posts;
mod rail;

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use qaqr_core::{
    api::sites::{
        ARCHIVE_PROGRESS, ARCHIVE_STATE_CHANGED, ArchiveProgress, ArchiveState, Creator, CreatorItem, CreatorSort,
        Favorite, Post, ScanOperation, Source, archive_get_state,
    },
    task,
};
use qaqr_ui::prelude::*;

use super::{
    Shared,
    card::Heart,
    failure::Failure,
    feed::{Feed, Load},
    post::OpenedPost,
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

    pub(super) fn search_for(&mut self, text: SharedString, cx: &mut Context<Self>) {
        self.go(Place::Latest, cx);
        if let Some(shelf) = self.shelves.get_mut(&Place::Latest) {
            shelf.typed = text;
        }
        self.search(cx);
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

impl Render for ArchiveView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        qaqr_ui::panes::Panes::new("archive", "qaqr.downloads.panes")
            .list(self.render_rail(cx))
            .content(self.render_content(cx))
    }
}
