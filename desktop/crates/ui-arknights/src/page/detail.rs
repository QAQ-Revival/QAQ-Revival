//! The page of one thing: its parts beside the versions of the open one.

use std::{rc::Rc, sync::Arc, time::Duration};

use qaqr_core::{
    api::{
        arknights::ModName,
        arknights_preview::{
            PreviewListing, PreviewSource, arknights_preview_open, arknights_preview_prioritize, arknights_preview_warm,
        },
        characters::AppearanceSection,
        mods::{self, ModList},
    },
    games::arknights::view::{
        listed::Tab,
        parts::{self, OperatorSource, Part, Parts, VersionMod},
        relations::portraits_elsewhere,
    },
    task,
};
use qaqr_ui::{panes::Panes, prelude::*};

use super::{
    CompactOptions, Focus, Links, Target,
    parts::{Open, PartsEvent, PartsList},
    siblings::Siblings,
};
use crate::{
    library::{ArknightsEvent, ArknightsLibrary},
    part::{PartScope, PartView},
    preview::{Place, PreviewEvent, PreviewOptions, Previewer},
};

/// What was read of an operator.
#[derive(Default)]
struct Operator {
    mods: Vec<Arc<VersionMod>>,
    sections: Vec<AppearanceSection>,
    has_mods: bool,
    listing: Option<Arc<PreviewListing>>,
    error: Option<SharedString>,
    reading: Option<Task<()>>,
    opening: Option<Task<()>>,
}

pub(super) struct Detail {
    target: Target,
    links: Links,
    compact: Option<CompactOptions>,
    library: Entity<ArknightsLibrary>,
    operator: Operator,
    parts: Rc<Parts>,
    /// What to open once it is there.
    focus: Option<Focus>,
    open: Option<Open>,
    list: Entity<PartsList>,
    siblings: Option<Entity<Siblings>>,
    view: Option<Entity<PartView>>,
    game: Option<Entity<Previewer>>,
}

impl Detail {
    pub fn new(
        target: Target,
        focus: Option<Focus>,
        links: Links,
        compact: Option<CompactOptions>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let library = ArknightsLibrary::global(cx);
        cx.subscribe(&library, |this, _, event: &ArknightsEvent, cx| match event {
            ArknightsEvent::Mods(owner) => {
                let is_own = |name: &SharedString| matches!(&this.target, Target::Operator(own) if own == name);
                if owner.as_ref().is_none_or(is_own) {
                    this.read_mods(true, cx);
                }
            }
            ArknightsEvent::Changed => this.arrange(cx),
            _ => {}
        })
        .detach();
        let list = cx.new(|cx| PartsList::new(target.clone(), links.clone(), compact.clone(), cx));
        cx.subscribe_in(&list, window, |this, _, event: &PartsEvent, window, cx| match event {
            PartsEvent::Open(open) => this.show(Some(open.clone()), false, cx),
            PartsEvent::Back => {
                let tab = if matches!(this.target, Target::Story(_)) { Tab::Story } else { Tab::Operators };
                (this.links.open.clone())(Target::Tab(tab), None, window, cx);
            }
        })
        .detach();
        let siblings = match &target {
            Target::Item(id) if compact.is_none() => Some(cx.new(|cx| Siblings::new(id.clone(), links.clone(), cx))),
            _ => None,
        };
        let mut this = Self {
            target,
            links,
            compact,
            library,
            operator: Operator::default(),
            parts: Rc::default(),
            focus,
            open: None,
            list,
            siblings,
            view: None,
            game: None,
        };
        if let Target::Operator(name) = &this.target {
            // The covers and the tools for this operator come before those of the others.
            let name = name.to_string();
            task::detach("arknights-operator", move || {
                arknights_preview_warm(None);
                arknights_preview_prioritize(&name);
            });
            this.read_mods(false, cx);
            this.read_game(cx);
        }
        this.arrange(cx);
        this
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    /// Shows another thing in place of this one, so that the list beside it stays where it is.
    /// False when it needs a page of its own.
    pub fn switch(&mut self, target: &Target, cx: &mut Context<Self>) -> bool {
        let (Target::Item(_), Target::Item(id), Some(siblings)) = (&self.target, target, &self.siblings) else {
            return false;
        };
        siblings.update(cx, |siblings, cx| siblings.set_open(id.clone(), cx));
        self.target = target.clone();
        self.arrange(cx);
        true
    }

    /// Opens a part or the part of a version, now or when it was read.
    pub fn focus(&mut self, focus: Focus, cx: &mut Context<Self>) {
        self.focus = Some(focus);
        self.arrange(cx);
    }

    /// Goes from a part back to the list, in a narrow window.
    pub fn close_part(&mut self, cx: &mut Context<Self>) -> bool {
        if self.compact.is_none() || self.open.is_none() || matches!(self.target, Target::Item(_)) {
            return false;
        }
        self.show(None, false, cx);
        true
    }

    pub fn suspend(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = &self.view {
            view.update(cx, |view, cx| view.suspend(cx));
        }
        if let Some(game) = &self.game {
            game.update(cx, |game, cx| game.suspend(cx));
        }
    }

    fn read_mods(&mut self, later: bool, cx: &mut Context<Self>) {
        let Target::Operator(name) = self.target.clone() else { return };
        self.operator.reading = Some(cx.spawn(async move |this, cx| {
            if later {
                // Changes come in groups.
                cx.background_executor().timer(Duration::from_millis(40)).await;
            }
            let character = name.to_string();
            let found = task::attempt(move || mods::get_mods(&character)).await;
            let _ = this.update(cx, |this, cx| {
                this.operator.reading = None;
                match found {
                    Ok(found) => this.receive_mods(&name, found),
                    Err(error) => {
                        log::warn!("Mods of {name}: {error:#}");
                        this.operator.error = Some(error.to_string().into());
                    }
                }
                this.operator.has_mods = true;
                this.arrange(cx);
            });
        }));
    }

    fn receive_mods(&mut self, character: &str, found: ModList) {
        self.operator.sections = found.sections;
        let own = found.mods.into_iter().map(|entry| {
            let name = ModName::new(character, entry.name);
            let version = VersionMod::new(name, entry.display_name, entry.enabled, entry.scope.unwrap_or_default());
            Arc::new(VersionMod { package_name: entry.package_name, issue: entry.import_issue, ..version })
        });
        self.operator.mods = own.collect();
    }

    fn read_game(&mut self, cx: &mut Context<Self>) {
        let Target::Operator(name) = &self.target else { return };
        let source = PreviewSource::Game { character_name: name.to_string(), effective: false };
        self.operator.opening = Some(cx.spawn(async move |this, cx| {
            let listing = task::attempt(move || arknights_preview_open(&source)).await;
            let _ = this.update(cx, |this, cx| {
                this.operator.opening = None;
                match listing {
                    Ok(listing) => this.operator.listing = Some(Arc::new(listing)),
                    Err(error) => this.operator.error = Some(error.to_string().into()),
                }
                this.arrange(cx);
            });
        }));
    }

    fn scope(&self, cx: &App) -> PartScope {
        let library = self.library.read(cx);
        PartScope {
            character: if let Target::Operator(name) = &self.target { Some(name.clone()) } else { None },
            story: if let Target::Story(id) = &self.target { Some(id.clone()) } else { None },
            listing: self.operator.listing.clone(),
            catalogue: Some(library.directory().book.catalogue.clone()),
        }
    }

    fn title(&self, cx: &App) -> SharedString {
        let library = self.library.read(cx);
        let directory = library.directory();
        match &self.target {
            Target::Tab(tab) => tab.name().into(),
            Target::Operator(name) => {
                library.operator(name).map_or_else(|| name.clone(), |operator| operator.title.clone().into())
            }
            Target::Story(id) => {
                directory.story(id).map_or_else(SharedString::default, |story| story.title.clone().into())
            }
            Target::Item(id) => directory.item(id).map_or_else(SharedString::default, |item| item.title.clone().into()),
        }
    }

    /// The parts as they are now.
    fn arrange(&mut self, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let directory = library.directory().clone();
        let mut loading = false;
        let mut note = None;
        let parts = match &self.target {
            Target::Operator(name) => {
                let shared = library.shared().read(cx);
                let known = shared.character(name).and_then(|character| character.parts.as_ref());
                let original_parts = known.map(|parts| parts.original_parts.as_slice()).unwrap_or_default();
                let elsewhere = portraits_elsewhere(&directory.book, &directory.mods, &directory.operators, name);
                let elsewhere = elsewhere
                    .iter()
                    .map(|entry| Arc::new(VersionMod { elsewhere: true, ..VersionMod::from_library(entry) }));
                let mods: Vec<_> = self.operator.mods.iter().cloned().chain(elsewhere).collect();
                loading = !self.operator.has_mods || (self.operator.opening.is_some() && original_parts.is_empty());
                note = self.operator.error.clone();
                if loading {
                    Parts::default()
                } else {
                    parts::of_operator(OperatorSource {
                        listing: self.operator.listing.as_deref(),
                        original_parts,
                        mods: &mods,
                        sections: &self.operator.sections,
                        names: Some(directory.names()),
                    })
                }
            }
            Target::Story(id) => {
                loading = !library.has_stories();
                directory
                    .story(id)
                    .map(|story| parts::of_story(story, &directory.book, &directory.operators))
                    .unwrap_or_default()
            }
            Target::Item(_) | Target::Tab(_) => Parts::default(),
        };
        let (scope, title) = (self.scope(cx), self.title(cx));
        self.parts = Rc::new(parts);
        self.list.update(cx, |list, cx| list.show(title, self.parts.clone(), scope, loading, note, cx));
        if let Some(focus) = &self.focus {
            let part = match focus {
                Focus::Part(key) => self.parts.find(key),
                Focus::Mod(name) => self.parts.of_version(name),
            };
            if let Some(key) = part.map(|part| part.key.clone()) {
                self.focus = None;
                self.show(Some(Open::Part(key)), true, cx);
                return;
            }
        }
        self.refresh(cx);
        cx.notify();
    }

    /// The part that is open: the chosen one, or the first worth looking at.
    fn open_part(&self, cx: &App) -> Option<Arc<Part>> {
        if let Target::Item(id) = &self.target {
            return self.library.read(cx).directory().item(id).map(|item| Arc::new(parts::of_item(item)));
        }
        if let Some(Open::Part(key)) = &self.open {
            return self.parts.find(key).cloned();
        }
        if self.open.is_some() || self.compact.is_some() {
            return None;
        }
        let in_use = self.parts.iter().find(|part| part.effective().is_some());
        let modded = || self.parts.iter().find(|part| !part.versions.is_empty());
        in_use.or_else(modded).or_else(|| self.parts.iter().next()).cloned()
    }

    fn show(&mut self, open: Option<Open>, reveal: bool, cx: &mut Context<Self>) {
        if self.open != open {
            crate::preview::stop_sounds(cx);
        }
        self.open = open;
        self.refresh(cx);
        if reveal {
            let shown = self.open.clone();
            self.list.update(cx, |list, cx| list.set_open(shown, true, cx));
        }
        cx.notify();
    }

    /// Hands the open part to its view.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let scope = self.scope(cx);
        if self.open == Some(Open::Game) {
            if self.game.is_none() {
                self.game = self.make_game(cx);
            }
        } else {
            self.game = None;
        }
        let part = self.open_part(cx);
        let shown = part.as_ref().map(|part| Open::Part(part.key.clone())).or(self.open.clone());
        self.list.update(cx, |list, cx| list.set_open(shown, false, cx));
        match (part, &self.view) {
            (Some(part), Some(view)) => view.update(cx, |view, cx| view.show(part, scope, cx)),
            (Some(part), None) => {
                let (links, compact) = (self.links.clone(), self.compact.is_some());
                self.view = Some(cx.new(|cx| PartView::new(part, scope, links, compact, cx)));
            }
            (None, _) => self.view = None,
        }
    }

    /// Everything of the thing as the game has it now, with the Mods in use merged.
    fn make_game(&self, cx: &mut Context<Self>) -> Option<Entity<Previewer>> {
        let source = match &self.target {
            Target::Operator(name) => PreviewSource::Game { character_name: name.to_string(), effective: true },
            // The parts of a story are in many bundles; they are shown one after the other.
            _ => return None,
        };
        let options = PreviewOptions {
            raw: true,
            place: Place::Page,
            catalogue: Some(self.library.read(cx).directory().book.catalogue.clone()),
            title: t!("arknights.preview.gameTitle", name = self.title(cx)).into(),
            ..Default::default()
        };
        let previewer = cx.new(|cx| {
            let mut previewer = Previewer::new(source, options, cx);
            previewer.follow_library(cx);
            previewer
        });
        let open = self.links.open.clone();
        cx.subscribe(&previewer, move |_, _, event: &PreviewEvent, cx| {
            let PreviewEvent::OpenMod(name) = event;
            let (target, focus) = Target::of_mod(name, cx);
            let open = open.clone();
            // The link needs the window the click was made in.
            if let Some(window) = cx.active_window() {
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| open(target, focus, window, cx));
                });
            }
        })
        .detach();
        Some(previewer)
    }
}

/// The parts of a story as the game shows them now, one at a time.
pub(super) struct StoryNow {
    parts: Rc<Parts>,
    scope: PartScope,
    chosen: usize,
    previewer: Option<Entity<Previewer>>,
}

impl StoryNow {
    pub fn new(parts: Rc<Parts>, scope: PartScope, cx: &mut Context<Self>) -> Self {
        let mut this = Self { parts, scope, chosen: 0, previewer: None };
        this.choose(0, cx);
        this
    }

    fn entries(&self) -> Vec<Arc<Part>> {
        // What a Mod changes comes first.
        let mut parts: Vec<_> = self.parts.iter().filter(|part| !part.blocked).cloned().collect();
        parts.sort_by_key(|part| part.effective().is_none());
        parts
    }

    fn choose(&mut self, at: usize, cx: &mut Context<Self>) {
        self.chosen = at;
        self.previewer = self.entries().get(at).map(|part| {
            let options = PreviewOptions {
                part: Some(part.key.clone()),
                place: Place::Page,
                catalogue: self.scope.catalogue.clone(),
                title: part.full_title().into(),
                ..Default::default()
            };
            let source = self.scope.effective(part);
            cx.new(|cx| {
                let mut previewer = Previewer::new(source, options, cx);
                previewer.follow_library(cx);
                previewer
            })
        });
        cx.notify();
    }
}

impl Render for StoryNow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut strip = qaqr_ui::choice_strip::ChoiceStrip::new("story parts", self.chosen);
        for part in self.entries() {
            strip = strip.choice(part.title.clone()).hint(part.owner.clone()).marked(part.effective().is_some());
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().flex().child(strip.on_change(cx.listener(|this, at: &usize, _, cx| this.choose(*at, cx)))))
            .child(div().flex_1().min_h_0().children(self.previewer.clone()))
    }
}

impl Render for Detail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.content(window, cx);
        if self.compact.is_some() {
            return div()
                .size_full()
                .child(content.unwrap_or_else(|| self.list.clone().into_any_element()))
                .into_any_element();
        }
        let list = match &self.siblings {
            Some(siblings) => siblings.clone().into_any_element(),
            None => self.list.clone().into_any_element(),
        };
        Panes::new("arknights", "qaqr.panes.arknights")
            .list(list)
            .list_width(px(300.), px(250.), px(420.))
            .content(content.unwrap_or_else(|| div().into_any_element()))
            .into_any_element()
    }
}

impl Detail {
    /// What is open: the versions of a part, or everything as the game has it.
    fn content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.open == Some(Open::Game) {
            let page: AnyView = match &self.game {
                Some(game) => game.clone().into(),
                None => {
                    let (parts, scope) = (self.parts.clone(), self.scope(cx));
                    window.use_keyed_state("story now", cx, |_, cx| StoryNow::new(parts, scope, cx)).into()
                }
            };
            return Some(self.game_page(page, window, cx));
        }
        let view = self.view.clone()?;
        if self.compact.is_none() {
            return Some(view.into_any_element());
        }
        let title = view.read(cx).title();
        let head = self.compact_head(title, window, cx);
        Some(
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(head)
                .child(div().flex_1().min_h_0().child(view))
                .into_any_element(),
        )
    }

    fn game_page(&self, page: AnyView, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let title = t!("arknights.views.game");
        let head = if self.compact.is_some() {
            self.compact_head(title.into(), window, cx)
        } else {
            div()
                .font_family(theme::FONT_DISPLAY)
                .text_size(text::TITLE)
                .font_weight(FontWeight::SEMIBOLD)
                .child(title)
                .into_any_element()
        };
        div()
            .size_full()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(head)
            .child(div().flex_1().min_h_0().child(page))
            .into_any_element()
    }

    /// The way back and the window's own buttons, above what is open in a narrow window.
    fn compact_head(&self, title: SharedString, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let controls = self.compact.as_ref().and_then(|options| options.controls.clone());
        div()
            .w_full()
            .px(px(8.))
            .pt(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .child(IconButton::new("back", Lucide::ArrowLeft, t!("overlay.library.back")).size(px(36.)).on_click(
                cx.listener(|this, _, window, cx| {
                    if !this.close_part(cx) {
                        let tab = match &this.target {
                            Target::Item(id) => {
                                this.library.read(cx).directory().item(id).map(|item| item.tab).unwrap_or_default()
                            }
                            Target::Story(_) => Tab::Story,
                            _ => Tab::Operators,
                        };
                        (this.links.open.clone())(Target::Tab(tab), None, window, cx);
                    }
                }),
            ))
            .child(div().min_w_0().truncate().text_size(text::LARGE).font_weight(FontWeight::SEMIBOLD).child(title))
            .child(div().flex_1().h(px(36.)).window_control_area(WindowControlArea::Drag))
            .children(controls.map(|controls| controls(window, cx)))
            .into_any_element()
    }
}
