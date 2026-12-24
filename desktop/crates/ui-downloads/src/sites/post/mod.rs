//! A post in a sheet over the wall: its pictures at the left, what it says and what can be
//! downloaded at the right.

mod files;
mod gallery;
mod info;
mod mega;
mod notes;

use std::{collections::HashMap, sync::Arc};

use qaqr_core::{
    api::sites::{
        Creator, Post, PostImage, PostLink, RichText, Source, archive_get_post, mod_site_get_post,
    },
    error::Result,
    mods::loaders::LoaderInfo,
    task,
};
use qaqr_ui::{
    collection::{Reveal, VirtualState},
    prelude::*,
};

use super::{
    Shared,
    card::Heart,
    failure::Failure,
};
use mega::MegaForm;
use notes::Notes;

/// The width of the sheet. The page keeps a strip of the wall in sight, see [`Sheet`].
const WIDTH: Pixels = px(1180.);
/// Below this width the neighbours are left out.
const ROOMY: Pixels = px(1040.);

pub enum PostEvent {
    Close,
    /// The user wants to see everything of an author.
    Author(Creator),
    /// The heart was clicked.
    Favorite(Creator),
    /// The change of the post was seen.
    Read(Arc<Post>),
    /// Another post is shown, by [`Post::key`].
    Shown(String),
    /// A link was clicked: an address, or the token of a private link.
    Link(SharedString),
    /// The site asks for a verification at this address first.
    Verify(SharedString),
}

/// What only GameBanana's posts have.
#[derive(Clone, Default)]
pub struct BananaExtras {
    /// Loaders a file can be meant for, besides the one in use.
    pub loaders: Vec<LoaderInfo>,
    /// The site's categories that stand for a character, with the manager's name for it.
    pub characters: Arc<HashMap<u64, String>>,
}

/// The post as its page has it, with everything that is worked out from it.
struct Detail {
    post: Arc<Post>,
    text: Arc<RichText>,
    gallery: Vec<PostImage>,
    links: Vec<PostLink>,
}

pub struct PostSheet {
    source: Source,
    shared: Shared,
    /// The posts of the wall, to step through.
    posts: Vec<Arc<Post>>,
    index: usize,
    detail: Option<Detail>,
    loading: bool,
    failure: Option<Failure>,
    running: Option<Task<()>>,
    /// What the preview of the wall gives until the page of the post is there.
    preview: Vec<PostImage>,
    picture: usize,
    /// Where the user was when the following pictures were asked for.
    prefetched: Option<(usize, usize, usize)>,
    viewer: ViewerState,
    neighbours: VirtualState,
    scroll: ScrollHandle,
    heart: Option<(Heart, SharedString)>,
    mega: MegaForm,
    banana: Option<BananaExtras>,
    notes: Option<Entity<Notes>>,
    section: info::Section,
}

impl EventEmitter<PostEvent> for PostSheet {}

/// The sheet while it is open.
pub struct OpenedPost {
    pub sheet: Entity<PostSheet>,
    handle: LayerHandle,
}

impl OpenedPost {
    pub fn open(
        sheet: Entity<PostSheet>,
        on_closed: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let (title, focus) = {
            let sheet = sheet.read(cx);
            (SharedString::from(sheet.post().title.clone()), sheet.viewer.focus_handle())
        };
        let handle =
            Sheet::new(title).width(WIDTH).bare().focus(&focus).body(sheet.clone()).on_closed(on_closed).open(window, cx);
        Self { sheet, handle }
    }

    pub fn close(&self, window: &mut Window, cx: &mut App) {
        self.handle.close(window, cx);
    }
}

impl PostSheet {
    pub fn new(source: Source, posts: Vec<Arc<Post>>, index: usize, shared: Shared, cx: &mut Context<Self>) -> Self {
        cx.observe(&shared.transfers, |_, _, cx| cx.notify()).detach();
        let mut this = Self {
            source,
            shared,
            posts,
            index,
            detail: None,
            loading: false,
            failure: None,
            running: None,
            preview: Vec::new(),
            picture: 0,
            prefetched: None,
            viewer: ViewerState::new(cx),
            neighbours: VirtualState::new(cx),
            scroll: ScrollHandle::new(),
            heart: None,
            mega: MegaForm::default(),
            banana: None,
            notes: None,
            section: info::Section::Text,
        };
        this.enter(cx);
        this
    }

    /// Adds what GameBanana's posts have: loaders to choose from, update notes and comments.
    pub fn with_banana(mut self, extras: BananaExtras, cx: &mut Context<Self>) -> Self {
        self.banana = Some(extras);
        self.renew_notes(cx);
        self
    }

    /// The post that is shown, as far as it is known.
    pub fn post(&self) -> &Arc<Post> {
        self.detail.as_ref().map_or(&self.posts[self.index], |detail| &detail.post)
    }

    pub fn set_heart(&mut self, heart: Option<(Heart, SharedString)>, cx: &mut Context<Self>) {
        if self.heart != heart {
            self.heart = heart;
            cx.notify();
        }
    }

    fn enter(&mut self, cx: &mut Context<Self>) {
        let post = self.posts[self.index].clone();
        self.detail = None;
        self.picture = 0;
        self.section = info::Section::Text;
        self.mega = MegaForm::default();
        self.viewer.reset();
        self.scroll.set_offset(Point::default());
        self.neighbours.reveal_at(self.index, Reveal::Center);
        self.preview = if post.thumbnail.is_empty() {
            Vec::new()
        } else {
            vec![PostImage { url: post.thumbnail.clone(), thumbnail: post.thumbnail.clone(), ..Default::default() }]
        };
        self.renew_notes(cx);
        self.load(cx);
    }

    fn renew_notes(&mut self, cx: &mut Context<Self>) {
        if self.banana.is_some() {
            let id = self.posts[self.index].id.clone();
            let notes = cx.new(|_| Notes::new(id));
            cx.observe(&notes, |_, _, cx| cx.notify()).detach();
            self.notes = Some(notes);
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let source = self.source;
        let reference = self.posts[self.index].reference();
        self.loading = true;
        self.failure = None;
        cx.notify();
        self.running = Some(cx.spawn(async move |this, cx| {
            let answer = task::attempt(move || {
                let post = if source.is_archive() {
                    archive_get_post(source, &reference)?
                } else {
                    mod_site_get_post(source, &reference)?
                };
                Ok(Detail::of(post))
            })
            .await;
            let _ = this.update(cx, |this, cx| this.receive(answer, cx));
        }));
    }

    fn receive(&mut self, answer: Result<Detail>, cx: &mut Context<Self>) {
        self.loading = false;
        match answer {
            Ok(mut detail) => {
                // What the list knew about the post and its page does not say.
                let listed = &self.posts[self.index];
                let post = Arc::make_mut(&mut detail.post);
                post.change = post.change.take().or_else(|| listed.change.clone());
                post.game_id = post.game_id.take().or_else(|| listed.game_id.clone());
                self.mega = MegaForm::new(&detail.post);
                self.detail = Some(detail);
            }
            Err(error) => self.failure = Some(error.into()),
        }
        cx.notify();
    }

    /// Reads the post again if that failed before.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        if self.failure.is_some() {
            self.load(cx);
        }
    }

    /// Shows the post at a position of the wall.
    fn step_to(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.posts.len() && index != self.index {
            self.index = index;
            self.enter(cx);
            cx.emit(PostEvent::Shown(self.posts[index].key()));
            cx.notify();
        }
    }

    fn handle_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let next = match event.keystroke.key.as_str() {
            "pageup" => self.index.checked_sub(1),
            "pagedown" => Some(self.index + 1),
            _ => return,
        };
        cx.stop_propagation();
        if let Some(next) = next {
            self.step_to(next, cx);
        }
    }

    fn link(&mut self, target: impl Into<SharedString>, cx: &mut Context<Self>) {
        cx.emit(PostEvent::Link(target.into()));
    }

    /// The character the Mod is for, as far as the site tells.
    fn character(&self) -> Option<String> {
        let extras = self.banana.as_ref()?;
        let details = self.post().banana.as_ref()?;
        details.category_ids.iter().rev().find_map(|id| extras.characters.get(id)).cloned()
    }

    fn game_id(&self) -> &str {
        self.post().game_id.as_deref().unwrap_or_default()
    }
}

impl Detail {
    fn of(post: Post) -> Self {
        let gallery = post.gallery();
        let mut links = if post.links.is_empty() { post.content.links() } else { post.links.clone() };
        links.dedup_by(|left, right| left.url == right.url);
        Self { text: Arc::new(post.content.clone()), gallery, links, post: Arc::new(post) }
    }
}

impl Render for PostSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let width = (window.viewport_size().width - px(160.)).min(WIDTH);
        let roomy = width >= ROOMY && self.posts.len() > 1;
        self.prefetch(width * 0.6, window, cx);
        div()
            .id("post")
            .size_full()
            .flex()
            .overflow_hidden()
            .on_key_down(cx.listener(Self::handle_key))
            .when(roomy, |sheet| sheet.child(self.render_neighbours(cx)))
            .child(self.render_gallery(roomy, cx))
            .child(
                div()
                    .w(if width >= px(960.) { px(404.) } else { px(348.) })
                    .h_full()
                    .flex_none()
                    .border_l_1()
                    .border_color(tokens.line)
                    .child(self.render_info(cx)),
            )
    }
}
