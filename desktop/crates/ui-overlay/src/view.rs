//! What the main window shows: a page over the glass, and the bar to go to another.

use std::rc::Rc;

use qaqr_core::{
    games::arknights::layout::ModName,
    overlay::window::{self as rules, ManagerTarget, Mode, Pane},
};
use qaqr_ui::prelude::*;
use qaqr_ui_arknights::{ArknightsPage, CompactOptions};
use qaqr_ui_extras::efmr_diagnostics::DiagnosticsPanel;

use crate::{
    chrome::{self, DOCK, DockItem},
    controls::ControlsPage,
    dlss5::Dlss5Page,
    mods::ModsPage,
    presets::PresetsPage,
    settings::SettingsPage,
    state::OverlayState,
    window::watch_activation,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    /// Characters and their Mods, or the library of Arknights.
    #[default]
    Library,
    Presets,
    /// Buttons, sliders and keys that loaded Mods declare.
    Controls,
    Dlss5,
    Diagnostics,
    Settings,
}

enum Library {
    Characters(Entity<ModsPage>),
    Arknights(Entity<ArknightsPage>),
}

/// The pages besides the library, made when they are first opened for a game.
#[derive(Default)]
struct Pages {
    presets: Option<Entity<PresetsPage>>,
    controls: Option<Entity<ControlsPage>>,
    dlss5: Option<Entity<Dlss5Page>>,
    diagnostics: Option<Entity<DiagnosticsPanel>>,
    settings: Option<Entity<SettingsPage>>,
}

pub struct OverlayView {
    state: Entity<OverlayState>,
    focus: FocusHandle,
    page: Page,
    /// Nothing until the window is shown: a hidden one must not read a library on its own.
    library: Option<Library>,
    pages: Pages,
}

impl OverlayView {
    pub fn new(state: Entity<OverlayState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |this, state, cx| {
            let state = state.read(cx);
            let gone = match this.page {
                Page::Controls => !state.quick().controls,
                Page::Dlss5 => !state.has_dlss(),
                _ => false,
            };
            if gone && state.settings().is_some() {
                this.page = Page::Library;
            }
            cx.notify();
        })
        .detach();
        cx.subscribe_in(&cx.session(), window, |this, _, event: &SessionEvent, window, cx| {
            if this.page == Page::Diagnostics && !has_efmr(cx) {
                this.page = Page::Library;
                cx.notify();
            }
            if *event == SessionEvent::GameSwitched {
                this.library = None;
                this.pages = Pages::default();
                this.page = Page::Library;
                if this.state.read(cx).is_visible() {
                    this.fill(window, cx);
                    rules::hide_side();
                    rules::REQUESTS.emit(rules::Request::Place);
                }
                cx.notify();
            }
        })
        .detach();
        watch_activation(Pane::Main, window, cx);
        Self { state, focus: cx.focus_handle(), page: Page::default(), library: None, pages: Pages::default() }
    }

    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = rules::wanted_mode();
        match (&self.library, mode) {
            (Some(Library::Characters(_)), Mode::Classic) | (Some(Library::Arknights(_)), Mode::Library) => {}
            (_, Mode::Classic) => {
                let state = self.state.clone();
                self.library = Some(Library::Characters(cx.new(|cx| ModsPage::new(state, window, cx))));
            }
            (_, Mode::Library) => {
                let state = self.state.clone();
                let controls = move |_: &mut Window, cx: &mut App| chrome::window_controls(&state, cx).into_any_element();
                let options = CompactOptions {
                    controls: Some(Rc::new(controls)),
                    open_in_manager: Some(Rc::new(|name: ModName, _: &mut Window, _: &mut App| {
                        let ModName { character_name, mod_name } = name;
                        rules::open_manager(ManagerTarget { character_name, mod_name: Some(mod_name) });
                    })),
                };
                self.library = Some(Library::Arknights(cx.new(|cx| ArknightsPage::compact(options, window, cx))));
            }
        }
    }

    /// The window is about to be shown.
    pub fn shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fill(window, cx);
        if self.page == Page::Diagnostics {
            self.refresh_diagnostics(cx);
        }
        self.state.update(cx, |state, cx| state.shown(window, cx));
        if let Some(Library::Arknights(page)) = &self.library {
            page.update(cx, |page, cx| page.suspend(false, cx));
        }
        qaqr_ui::toast::keep_above(DOCK, window, cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub fn hidden(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| state.hidden(cx));
        if let Some(Library::Arknights(page)) = &self.library {
            page.update(cx, |page, cx| page.suspend(true, cx));
        }
        if matches!(self.page, Page::Controls | Page::Dlss5) {
            self.page = Page::Library;
        }
    }

    pub fn open(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if page == Page::Diagnostics {
            self.refresh_diagnostics(cx);
        }
        self.page = page;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn refresh_diagnostics(&mut self, cx: &mut Context<Self>) {
        let panel = self.pages.diagnostics.get_or_insert_with(|| DiagnosticsPanel::shared(cx));
        panel.update(cx, |panel, cx| panel.refresh(cx));
    }

    /// Escape goes back one step, and from the library to the game.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Library {
            self.page = Page::Library;
            cx.notify();
            return;
        }
        if let Some(Library::Arknights(page)) = &self.library
            && page.update(cx, |page, cx| page.go_back(window, cx))
        {
            return;
        }
        rules::hide();
    }

    fn items(&self, cx: &App) -> Vec<DockItem> {
        let state = self.state.read(cx);
        let item = |page, icon, label: String| DockItem { page, icon, label: label.into(), marked: false };
        let mut items = vec![
            item(Page::Library, Lucide::LayoutGrid, t!("desktop.overlay.pages.library")),
            item(Page::Presets, Lucide::Layers, t!("desktop.overlay.pages.presets")),
        ];
        if state.quick().controls {
            items.push(item(Page::Controls, Lucide::SlidersHorizontal, t!("desktop.overlay.pages.controls")));
        }
        if state.has_dlss() {
            items.push(item(Page::Dlss5, Lucide::Sparkles, "DLSS 5".into()));
        }
        if has_efmr(cx) {
            items.push(item(Page::Diagnostics, Lucide::Activity, t!("desktop.efmr.diagnostics.short")));
        }
        items.push(item(Page::Settings, Lucide::Settings2, t!("desktop.overlay.pages.settings")));
        items
    }

    fn content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let state = self.state.clone();
        match self.page {
            Page::Library => match &self.library {
                Some(Library::Characters(page)) => page.clone().into_any_element(),
                Some(Library::Arknights(page)) => {
                    div().size_full().pb(DOCK).child(page.clone()).into_any_element()
                }
                None => div().into_any_element(),
            },
            Page::Presets => {
                let page = self.pages.presets.get_or_insert_with(|| cx.new(|cx| PresetsPage::new(state, window, cx)));
                page.clone().into_any_element()
            }
            Page::Controls => {
                let page = self.pages.controls.get_or_insert_with(|| cx.new(|cx| ControlsPage::new(state, cx)));
                page.clone().into_any_element()
            }
            Page::Dlss5 => {
                let page = self.pages.dlss5.get_or_insert_with(|| cx.new(|cx| Dlss5Page::new(state, cx)));
                page.clone().into_any_element()
            }
            Page::Diagnostics => {
                let mark = icon(Lucide::Activity, px(22.), cx.tokens().accent_text);
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(chrome::header(mark, t!("desktop.efmr.diagnostics.title").into(), "EFMR".into(), &state, cx))
                    .child(
                        div().flex_1().min_h_0().child(ScrollArea::new("efmr-diagnostics").child(
                            div().px(px(14.)).pt(px(4.)).pb(DOCK + px(14.)).children(self.pages.diagnostics.clone()),
                        )),
                    )
                    .into_any_element()
            }
            Page::Settings => {
                let page = self.pages.settings.get_or_insert_with(|| cx.new(|cx| SettingsPage::new(state, cx)));
                page.clone().into_any_element()
            }
        }
    }
}

fn has_efmr(cx: &App) -> bool {
    cx.session().read(cx).game().is_some_and(|game| {
        game.id == "endfield" && game.primary_loader.as_deref() == Some("efmr")
    })
}

/// The ground of both windows. Windows blurs the game behind it.
pub(crate) fn glass(state: &Entity<OverlayState>, cx: &App) -> Div {
    let tokens = cx.tokens();
    let opacity = if tokens.effects { state.read(cx).opacity() } else { 1. };
    div()
        .size_full()
        .relative()
        .overflow_hidden()
        .bg(tokens.bg.opacity(opacity))
        .font_family(theme::FONT)
        .text_size(text::BODY)
        .text_color(tokens.fg)
}

/// The light edge of the glass, above everything in it. The corners are the ones Windows cuts.
pub(crate) fn edge(cx: &App) -> impl IntoElement + use<> {
    div().absolute().inset_0().rounded(px(8.)).border_1().border_color(cx.tokens().line_strong)
}

impl Render for OverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.content(window, cx);
        if window.is_fullscreen() {
            return div().size_full().bg(cx.tokens().bg).child(content).into_any_element();
        }
        let items = self.items(cx);
        let open = Rc::new(cx.listener(|this, page: &Page, window, cx| this.open(*page, window, cx)));
        let dock = chrome::dock(items, self.page, open, window, cx);
        glass(&self.state, cx)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.leave(window, cx);
                }
            }))
            .child(content)
            .child(dock)
            .child(edge(cx))
            .into_any_element()
    }
}
