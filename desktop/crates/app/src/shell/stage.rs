//! The page in the middle. Pages are made when they are first opened, stay alive, and cross-fade.

use std::time::Instant;

use gpui_kit::AnyView;
use qaqr_ui::{motion, prelude::*};
use qaqr_ui_arknights::ArknightsPage;
use qaqr_ui_downloads::DownloadsPage;
use qaqr_ui_extras::GachaPage;
use qaqr_ui_library::{LibraryPage, PresetsPage};
use qaqr_ui_settings::SettingsPage;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Library,
    Arknights,
    Downloads,
    Presets,
    Gacha,
    Settings,
}

impl Page {
    fn wanted(session: &Session) -> Self {
        match session.route() {
            Route::Library(_) if session.is_game("arknights") => Page::Arknights,
            Route::Library(_) => Page::Library,
            Route::Downloads(_) => Page::Downloads,
            Route::Presets => Page::Presets,
            Route::Gacha => Page::Gacha,
            Route::GameSettings(_) | Route::Settings(_) => Page::Settings,
        }
    }

    fn create(self, window: &mut Window, cx: &mut App) -> AnyView {
        match self {
            Page::Library => cx.new(|cx| LibraryPage::new(window, cx)).into(),
            Page::Arknights => cx.new(|cx| ArknightsPage::new(window, cx)).into(),
            Page::Downloads => cx.new(|cx| DownloadsPage::new(window, cx)).into(),
            Page::Presets => cx.new(|cx| PresetsPage::new(window, cx)).into(),
            Page::Gacha => cx.new(|cx| GachaPage::new(window, cx)).into(),
            Page::Settings => cx.new(|cx| SettingsPage::new(window, cx)).into(),
        }
    }
}

pub struct Stage {
    pages: Vec<(Page, AnyView)>,
    current: Option<Page>,
    /// The page that is fading out, and since when.
    leaving: Option<(Page, Instant)>,
}

impl Stage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.subscribe(&cx.session(), |_, _, event: &SessionEvent, cx| {
            if matches!(event, SessionEvent::RouteChanged | SessionEvent::GameSwitched) {
                cx.notify();
            }
        })
        .detach();
        Self { pages: Vec::new(), current: None, leaving: None }
    }

    fn page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) -> AnyView {
        if let Some((_, view)) = self.pages.iter().find(|(kept, _)| *kept == page) {
            return view.clone();
        }
        let view = page.create(window, cx);
        self.pages.push((page, view.clone()));
        view
    }
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let session = cx.session();
        let session = session.read(cx);
        // The library of the first game is not known before the games are read.
        let wanted = session.is_loaded().then(|| Page::wanted(session));
        let wanted = wanted.or(self.current).unwrap_or(match session.route() {
            Route::Library(_) => return div(),
            _ => Page::wanted(session),
        });
        if self.current != Some(wanted) {
            self.leaving = self.current.replace(wanted).map(|page| (page, Instant::now()));
        }
        let mut shown = 1.;
        if let Some((_, since)) = self.leaving {
            let progress = since.elapsed().as_secs_f32() / motion::NORMAL.as_secs_f32();
            if progress >= 1. || !cx.tokens().effects {
                self.leaving = None;
            } else {
                shown = motion::ease_out(progress);
                window.request_animation_frame();
            }
        }
        let leaving = self.leaving.map(|(page, _)| self.page(page, window, cx));
        let current = self.page(wanted, window, cx);
        div()
            .relative()
            .size_full()
            .children(leaving.map(|page| div().absolute().inset_0().opacity(1. - shown).child(page)))
            .child(div().absolute().inset_0().when(shown < 1., |page| page.opacity(shown)).child(current))
    }
}
