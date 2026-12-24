//! GameBanana: the Mods of the current game by category and character.

mod bar;
mod content;
mod rail;
mod site;

use std::{collections::HashSet, sync::Arc};

use qaqr_core::{
    api::sites::{
        AdultMode, Categories, ListRequest, Post, SiteState, Source, mod_site_categories, mod_site_list,
    },
    prefs, task,
    view::downloads::{CategoryLine, category_lines},
};
use qaqr_ui::{collection::VirtualState, prelude::*};

use super::{
    Shared, Status,
    failure::Failure,
    feed::{Chunk, Feed, Load},
    post::{BananaExtras, OpenedPost, PostEvent, PostSheet},
};
use site::Visit;

const SOURCE: Source = Source::Gamebanana;
const ADULT_KEY: &str = "qaqr.gamebananaAdult";

/// Where the next page begins.
#[derive(Clone, Debug, Default)]
struct Cursor {
    /// 0 for the first page of a list that was not read yet.
    page: u32,
    next: Option<String>,
}

pub struct BananaView {
    shared: Shared,
    game_id: String,
    site: Option<SiteState>,
    unreadable: Option<Failure>,
    typed: SharedString,
    query: String,
    /// Nothing for the order the site prefers.
    sort: Option<&'static str>,
    /// 0 for all.
    category: u64,
    adult: AdultMode,
    /// Hidden pictures the user wanted to see, by post.
    revealed: HashSet<String>,
    /// Entries the pages so far left out.
    hidden: u32,
    feed: Feed<Arc<Post>, Cursor>,
    categories: Categories,
    lines: Vec<CategoryLine>,
    uncategorized: Option<Failure>,
    rail_typed: SharedString,
    /// Positions in `lines` and in the characters that match the search of the list.
    shown_lines: Vec<usize>,
    shown_characters: Vec<usize>,
    rail_scroll: VirtualState,
    visit: Option<Visit>,
    post: Option<OpenedPost>,
}

fn adult_mode() -> AdultMode {
    // Whatever cannot be read is the most cautious setting.
    match prefs::get(ADULT_KEY).as_deref() {
        Some("blur") => AdultMode::Blur,
        Some("show") => AdultMode::Show,
        _ => AdultMode::Hide,
    }
}

impl BananaView {
    pub fn new(game_id: String, shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.look, |_, _, cx| cx.notify()).detach();
        let mut this = Self {
            shared,
            game_id,
            site: None,
            unreadable: None,
            typed: SharedString::default(),
            query: String::new(),
            sort: None,
            category: 0,
            adult: adult_mode(),
            revealed: HashSet::new(),
            hidden: 0,
            feed: Feed::new(cx),
            categories: Categories::default(),
            lines: Vec::new(),
            uncategorized: None,
            rail_typed: SharedString::default(),
            shown_lines: Vec::new(),
            shown_characters: Vec::new(),
            rail_scroll: VirtualState::new(cx),
            visit: None,
            post: None,
        };
        this.follow_site(cx);
        this.describe(cx);
        this
    }

    fn load_categories(&mut self, cx: &mut Context<Self>) {
        let game_id = self.game_id.clone();
        self.uncategorized = None;
        cx.spawn(async move |this, cx| {
            let answer = task::attempt(move || mod_site_categories(&game_id)).await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(categories) => {
                        this.lines = category_lines(&categories);
                        this.categories = categories;
                        this.search_rail();
                    }
                    // Without them the list can still be read and searched.
                    Err(error) => this.uncategorized = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load(&mut self, load: Load, cx: &mut Context<Self>) {
        let Some(cursor) = self.feed.begin(load) else { return };
        if cursor.page == 0 {
            self.hidden = 0;
        }
        let request = ListRequest {
            query: self.query.clone(),
            page: cursor.page.max(1),
            cursor: cursor.next,
            sort: self.sort.map(str::to_owned),
            category: Some(self.category).filter(|category| *category != 0),
            adult: self.adult,
            ..ListRequest::new(SOURCE, self.game_id.clone())
        };
        self.feed.run(cx.spawn(async move |this, cx| {
            let answer = task::attempt(move || mod_site_list(&request)).await;
            let _ = this.update(cx, |this, cx| {
                let answer = answer.map(|page| {
                    this.hidden += page.hidden;
                    Chunk {
                        next: page.has_more.then(|| Cursor { page: page.page + 1, next: page.next }),
                        total: page.total.map(|total| total as usize),
                        items: page.items.into_iter().map(Arc::new).collect(),
                    }
                });
                if let Some(failure) = this.feed.receive(answer) {
                    Toast::new(failure.message).danger().show(cx);
                }
                if this.feed.wants_more() {
                    this.load(Load::More, cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        qaqr_ui::picture::forget_failures(cx);
        if self.site.is_none() {
            self.describe(cx);
        } else if self.has_section() {
            if self.lines.is_empty() {
                self.load_categories(cx);
            }
            self.load(Load::Again, cx);
        }
    }

    pub(super) fn is_loading(&self) -> bool {
        self.feed.is_loading()
    }

    /// Without a section the site has nothing for this game.
    fn has_section(&self) -> bool {
        self.site.as_ref().is_some_and(|state| state.site.has_section)
    }

    fn type_query(&mut self, text: &SharedString, cx: &mut Context<Self>) {
        self.typed = text.clone();
        if text.trim().is_empty() && !self.query.is_empty() {
            self.search(cx);
        }
        cx.notify();
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let query = self.typed.trim().to_owned();
        if query == self.query {
            return;
        }
        // Searching and browsing have different orders on the site.
        if query.is_empty() != self.query.is_empty() {
            self.sort = None;
        }
        self.query = query;
        self.load(Load::Anew, cx);
    }

    pub(super) fn search_for(&mut self, text: SharedString, cx: &mut Context<Self>) {
        self.typed = text;
        self.search(cx);
    }

    fn sort_by(&mut self, sort: Option<&'static str>, cx: &mut Context<Self>) {
        if self.sort != sort {
            self.sort = sort;
            self.load(Load::Anew, cx);
        }
    }

    fn choose_category(&mut self, category: u64, cx: &mut Context<Self>) {
        if self.category != category {
            self.category = category;
            self.load(Load::Anew, cx);
        }
    }

    fn choose_adult(&mut self, mode: AdultMode, cx: &mut Context<Self>) {
        if self.adult == mode {
            return;
        }
        let name = match mode {
            AdultMode::Hide => "hide",
            AdultMode::Blur => "blur",
            AdultMode::Show => "show",
        };
        prefs::set(ADULT_KEY, name);
        self.adult = mode;
        self.load(Load::Anew, cx);
    }

    fn clear_filters(&mut self, cx: &mut Context<Self>) {
        self.typed = SharedString::default();
        self.query.clear();
        (self.sort, self.category) = (None, 0);
        self.load(Load::Anew, cx);
    }

    /// The picture of the post is hidden until it is clicked.
    fn is_veiled(&self, post: &Post) -> bool {
        self.adult == AdultMode::Blur && post.is_adult() && !self.revealed.contains(&post.id)
    }

    fn open_post(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(post) = self.feed.items.get(index).cloned() else { return };
        if self.is_veiled(&post) {
            self.revealed.insert(post.id.clone());
            cx.notify();
            return;
        }
        self.feed.current = Some(index);
        // Neighbours whose pictures are hidden stay out of the sheet.
        let posts: Vec<Arc<Post>> = self.feed.items.iter().filter(|post| !self.is_veiled(post)).cloned().collect();
        let index = posts.iter().position(|other| other.id == post.id).unwrap_or(0);
        self.show_posts(posts, index, window, cx);
    }

    fn show_posts(&mut self, posts: Vec<Arc<Post>>, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let shared = self.shared.clone();
        let loaders = cx.session().read(cx).game().map(|game| game.mod_loaders.clone()).unwrap_or_default();
        // The one in use is where a download goes anyway.
        let loaders = if loaders.len() > 1 { loaders.into_iter().filter(|loader| !loader.primary).collect() } else { Vec::new() };
        let characters = self.categories.characters.iter().flat_map(|branch| &branch.items);
        let characters = characters.filter_map(|item| Some((item.category.id, item.character.clone()?))).collect();
        let characters = Arc::new(characters);
        let sheet = cx.new(|cx| PostSheet::new(SOURCE, posts, index, shared, cx).with_banana(BananaExtras { loaders, characters }, cx));
        cx.subscribe_in(&sheet, window, Self::hear_post).detach();
        let view = cx.weak_entity();
        self.post = Some(OpenedPost::open(
            sheet,
            move |_, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.post = None;
                    cx.notify();
                });
            },
            window,
            cx,
        ));
        cx.notify();
    }

    /// Opens a Mod by its number on the site, or by its address.
    pub(super) fn open_item(&mut self, item: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = item.rsplit(['/', ':']).next().unwrap_or(item);
        let mut post = Post::new(SOURCE, SOURCE.id(), id);
        post.game_id = Some(self.game_id.clone());
        if item.starts_with("https://") {
            post.url = item.to_owned();
        }
        self.show_posts(vec![Arc::new(post)], 0, window, cx);
    }

    fn hear_post(&mut self, _: &Entity<PostSheet>, event: &PostEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            PostEvent::Close => {
                if let Some(post) = &self.post {
                    post.close(window, cx);
                }
            }
            PostEvent::Shown(key) => {
                if let Some(index) = self.feed.position(key) {
                    self.feed.current = Some(index);
                    self.feed.scroll.reveal(index);
                }
                cx.notify();
            }
            // The site shows some pages only in its own session.
            PostEvent::Link(target) => self.browse(target.clone(), cx),
            PostEvent::Verify(url) => self.verify(url.clone(), cx),
            // Authors of the site have no page here.
            PostEvent::Author(_) | PostEvent::Favorite(_) | PostEvent::Read(_) => {}
        }
    }

    pub(super) fn status(&self) -> Option<Status> {
        use qaqr_ui::label::Tone;
        if self.visit.is_some() {
            let text = t!("desktop.downloads.visiting").into();
            return Some(Status { text, tone: Tone::Neutral, running: true });
        }
        if let Some(warning) = self.site.as_ref().and_then(|state| state.warning.clone()) {
            return Some(Status { text: warning.into(), tone: Tone::Warning, running: false });
        }
        let filtered = !self.query.is_empty() && self.category != 0;
        filtered.then(|| Status {
            text: t!("downloads.gamebanana.searchInCategory").into(),
            tone: Tone::Neutral,
            running: false,
        })
    }
}

impl Render for BananaView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        qaqr_ui::panes::Panes::new("gamebanana", "qaqr.downloads.panes")
            .list(self.render_rail(cx))
            .content(self.render_content(cx))
    }
}

/// A command of the view for a control that hands over no event.
fn command(
    cx: &Context<BananaView>,
    run: impl Fn(&mut BananaView, &mut Context<BananaView>) + Clone + 'static,
) -> impl Fn(&mut Window, &mut App) + Clone + 'static {
    let view = cx.weak_entity();
    move |_, cx| {
        let _ = view.update(cx, |view, cx| run(view, cx));
    }
}
