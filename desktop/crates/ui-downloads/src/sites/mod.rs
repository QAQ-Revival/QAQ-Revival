//! The downloads page: posts of the archives and of GameBanana.
//!
//! The user comes to find a Mod by its picture, so the wall of pictures has the space. The sources
//! stand side by side above it and stay where they are when another one is chosen.

mod archive;
mod art;
mod banana;
mod bar;
mod card;
mod failure;
mod feed;
mod post;
mod states;
mod transfers;

use qaqr_core::{api::sites::Source, prefs};
use qaqr_ui::{label::Tone, prelude::*, session::DownloadsTarget};

use archive::ArchiveView;
use art::Look;
use banana::BananaView;
use transfers::Transfers;

const SOURCE_KEY: &str = "qaqm.downloadSource";

/// The sources offered, in this order. The first one is shown at first.
const SOURCES: [Source; 3] = [Source::Kemono, Source::Pawchive, Source::Gamebanana];

/// What the views of all sources use together.
#[derive(Clone)]
struct Shared {
    look: Entity<Look>,
    transfers: Entity<Transfers>,
}

/// One line beside the sources: what goes on, or what is wrong.
struct Status {
    text: SharedString,
    tone: Tone,
    running: bool,
}

#[derive(Clone)]
enum View {
    Archive(Entity<ArchiveView>),
    Banana(Entity<BananaView>),
}

/// The page. The window keeps it alive while another page is shown.
pub struct DownloadsPage {
    source: Source,
    shared: Shared,
    /// A view is made when its source is chosen for the first time and stays.
    views: Vec<(Source, View)>,
}

fn source_label(source: Source) -> String {
    match source {
        Source::Gamebanana => t!("downloads.sources.gamebanana"),
        _ => source.label(),
    }
}

/// Opens an address in the user's browser, if it is one.
fn open_in_browser(url: SharedString, cx: &mut App) {
    if url.starts_with("https://") || url.starts_with("http://") {
        cx.open_url(&url);
    } else {
        Toast::new(t!("downloads.archive.invalidLink")).danger().show(cx);
    }
}

impl DownloadsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let remembered = prefs::get(SOURCE_KEY).and_then(|id| Source::from_id(&id));
        let shared = Shared { look: Look::follow(cx), transfers: Transfers::follow(cx) };
        let mut this = Self {
            source: remembered.filter(|source| SOURCES.contains(source)).unwrap_or(SOURCES[0]),
            shared,
            views: Vec::new(),
        };
        let session = cx.session();
        cx.subscribe_in(&session, window, |this, _, event: &SessionEvent, window, cx| match event {
            // GameBanana lists the Mods of one game; the archives do not care.
            SessionEvent::GameSwitched => {
                this.views.retain(|(source, _)| source.is_archive());
                this.view(cx);
                cx.notify();
            }
            SessionEvent::RouteChanged => this.follow_route(window, cx),
            _ => {}
        })
        .detach();
        this.view(cx);
        this.follow_route(window, cx);
        this
    }

    /// The view of the chosen source.
    fn view(&mut self, cx: &mut Context<Self>) -> View {
        if let Some((_, view)) = self.views.iter().find(|(source, _)| *source == self.source) {
            return view.clone();
        }
        let shared = self.shared.clone();
        let view = match self.source {
            Source::Gamebanana => {
                let game_id = cx.session().read(cx).game_id().unwrap_or_default().to_owned();
                let view = cx.new(|cx| BananaView::new(game_id, shared, cx));
                cx.observe(&view, |_, _, cx| cx.notify()).detach();
                View::Banana(view)
            }
            source => {
                let view = cx.new(|cx| ArchiveView::new(source, shared, cx));
                cx.observe(&view, |_, _, cx| cx.notify()).detach();
                View::Archive(view)
            }
        };
        self.views.push((self.source, view.clone()));
        view
    }

    fn choose(&mut self, source: Source, cx: &mut Context<Self>) {
        self.source = source;
        prefs::set(SOURCE_KEY, source.id());
        self.view(cx);
        cx.notify();
    }

    /// Shows what a link from another page asks for.
    fn follow_route(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Route::Downloads(target) = cx.session().read(cx).route().clone() else { return };
        let DownloadsTarget { source, item, search } = target;
        if let Some(source) = source.and_then(|id| Source::from_id(&id)).filter(|source| SOURCES.contains(source)) {
            self.choose(source, cx);
        }
        let view = self.view(cx);
        if let Some(text) = search {
            match &view {
                View::Archive(view) => view.update(cx, |view, cx| view.search_for(text, cx)),
                View::Banana(view) => view.update(cx, |view, cx| view.search_for(text, cx)),
            }
        }
        if let Some(item) = item {
            match &view {
                View::Archive(view) => view.update(cx, |view, cx| view.open_item(&item, window, cx)),
                View::Banana(view) => view.update(cx, |view, cx| view.open_item(&item, window, cx)),
            }
        }
    }

    fn render_sources(&self, view: &View, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let status = match view {
            View::Archive(view) => view.read(cx).status(),
            View::Banana(view) => view.read(cx).status(),
        };
        let loading = match view {
            View::Archive(view) => view.read(cx).is_loading(),
            View::Banana(view) => view.read(cx).is_loading(),
        };
        let sources = SOURCES.into_iter().fold(Segmented::new("source", self.source), |sources, source| {
            sources.option(source, source_label(source))
        });
        let reload = view.clone();
        let refresh = IconButton::new("refresh", Lucide::RotateCw, t!("common.actions.refresh"))
            .loading(loading)
            .on_click(move |_, _, cx| match &reload {
                View::Archive(view) => view.update(cx, |view, cx| view.reload(cx)),
                View::Banana(view) => view.update(cx, |view, cx| view.reload(cx)),
            });
        let own = match view {
            View::Archive(_) => {
                let home = SharedString::from(self.source.home());
                IconButton::new("website", Lucide::Globe, t!("downloads.archive.openWebsite"))
                    .on_click(move |_, _, cx| open_in_browser(home.clone(), cx))
            }
            View::Banana(view) => {
                let view = view.clone();
                IconButton::new("site", Lucide::Ellipsis, t!("common.actions.more"))
                    .align_end()
                    .menu(move |_, cx| view.update(cx, |view, cx| view.site_menu(cx)))
            }
        };
        let visiting = match view {
            View::Banana(view) if view.read(cx).is_visiting() => Some(view.clone()),
            _ => None,
        };
        div()
            .h(height::CONTROL)
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(sources.on_change(cx.listener(|this, source: &Source, _, cx| this.choose(*source, cx))))
            .child(div().flex_1().min_w_0().px(px(10.)).flex().justify_end().children(status.map(|status| line(status, cx))))
            .when_some(visiting, |row, view| {
                row.child(
                    Button::new("stop", t!("common.actions.cancel"))
                        .ghost()
                        .small()
                        .on_click(move |_, _, cx| view.update(cx, |view, cx| view.cancel_visit(cx))),
                )
            })
            .child(refresh)
            .child(own)
    }
}

fn line(status: Status, cx: &App) -> impl IntoElement + use<> {
    let tokens = cx.tokens();
    let color = if status.tone == Tone::Neutral { tokens.fg2 } else { status.tone.color(tokens) };
    div()
        .id("status")
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(7.))
        .text_size(text::SMALL)
        .text_color(color)
        .when(status.running, |line| line.child(Spinner::new().color(color)))
        .when(status.tone == Tone::Warning || status.tone == Tone::Danger, |line| {
            line.child(icon(Lucide::TriangleAlert, px(14.), color))
        })
        .child(div().min_w_0().truncate().child(status.text.clone()))
        .tooltip(qaqr_ui::label::tooltip(status.text))
}

impl Render for DownloadsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = self.view(cx);
        let row = self.render_sources(&view, cx);
        let content: AnyView = match view {
            View::Archive(view) => view.into(),
            View::Banana(view) => view.into(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(row)
            .child(div().flex_1().min_h_0().child(content))
    }
}
