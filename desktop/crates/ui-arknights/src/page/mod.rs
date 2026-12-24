//! The Arknights library: everything the game has, by kind, and the page of each thing.
//!
//! In the manager a thing's page has its parts beside the versions of the open one. In a narrow
//! window they follow each other, with a way back in the header.

mod detail;
mod filters;
mod overview;
mod parts;
mod picker;
mod siblings;
mod tiles;

use std::rc::Rc;

use qaqr_core::api::arknights_preview::SubjectCategory;
use qaqr_core::{
    api::arknights::{ModName, is_category_folder},
    games::arknights::view::{
        items::{item_id, subject_key},
        listed::Tab,
        stories::UNASSIGNED,
    },
};
use qaqr_ui::{file_drop::FileDrop, prelude::*, session::LibraryTarget};
use qaqr_ui_library::imports::{self, ImportTarget};

use crate::{
    library::{ArknightsLibrary, GAME},
    preview::stop_sounds,
};
use detail::Detail;
use overview::Overview;

/// A page of the library.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// The things of a kind.
    Tab(Tab),
    Operator(SharedString),
    Story(SharedString),
    /// A thing that is listed by itself, by its id `item:…`.
    Item(SharedString),
}

/// What to show first on a page.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Focus {
    Part(String),
    /// The part of this version.
    Mod(String),
}

/// Leads from a page to others.
#[derive(Clone)]
pub struct Links {
    pub open: Rc<dyn Fn(Target, Option<Focus>, &mut Window, &mut App)>,
    /// Opens a version in the manager, for the window in the game.
    pub open_in_manager: Option<Rc<dyn Fn(ModName, &mut Window, &mut App)>>,
}

/// What a narrow window adds to the page.
#[derive(Clone, Default)]
pub struct CompactOptions {
    /// Buttons at the right end of the header.
    pub controls: Option<Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>>,
    pub open_in_manager: Option<Rc<dyn Fn(ModName, &mut Window, &mut App)>>,
}

impl Target {
    /// The route of the page in the manager.
    fn route(&self, focus: Option<&Focus>) -> Route {
        let mut target = LibraryTarget::default();
        match self {
            Self::Tab(tab) => target.resource = Some(format!("tab:{}", tab.as_str()).into()),
            Self::Operator(name) => target.character = Some(name.clone()),
            Self::Story(id) => target.resource = Some(format!("story:{id}").into()),
            Self::Item(id) => target.resource = Some(id.clone()),
        }
        target.game_mod = match focus {
            Some(Focus::Mod(name)) => Some(name.clone().into()),
            Some(Focus::Part(key)) => Some(format!("part:{key}").into()),
            None => None,
        };
        Route::Library(target)
    }

    /// The page a route means, nothing for the start of the library.
    fn of_route(target: &LibraryTarget) -> Option<(Self, Option<Focus>)> {
        let focus = target.game_mod.as_ref().map(|name| match name.strip_prefix("part:") {
            Some(key) => Focus::Part(key.to_owned()),
            None => Focus::Mod(name.to_string()),
        });
        if let Some(resource) = &target.resource {
            let page = if let Some(tab) = resource.strip_prefix("tab:") {
                Self::Tab(Tab::parse(tab)?)
            } else if let Some(story) = resource.strip_prefix("story:") {
                Self::Story(story.to_owned().into())
            } else {
                Self::Item(resource.clone())
            };
            return Some((page, focus));
        }
        Some((Self::Operator(target.character.clone()?), focus))
    }

    /// The page that shows a version: of an operator its own, else what the version is of.
    pub fn of_mod(name: &ModName, cx: &mut App) -> (Self, Option<Focus>) {
        let focus = Some(Focus::Mod(name.mod_name.clone()));
        if !is_category_folder(&name.character_name) {
            return (Self::Operator(name.character_name.clone().into()), focus);
        }
        let library = ArknightsLibrary::global(cx);
        let directory = library.read(cx).directory().clone();
        let Some(entry) = directory.game_mod(name) else { return (Self::Tab(Tab::All), None) };
        let Some(subject) = entry.subjects.first() else { return (Self::Tab(Tab::Other), None) };
        if matches!(subject.category, SubjectCategory::Story | SubjectCategory::Cg) {
            let story = directory.book.shown_in(entry, subject).story_ids.into_iter().next();
            return (Self::Story(story.unwrap_or_else(|| UNASSIGNED.to_owned()).into()), focus);
        }
        (Self::Item(item_id(&subject_key(entry, &subject.key)).into()), focus)
    }
}

/// Opens a page of the Arknights library in the manager.
pub fn open(target: Target, focus: Option<Focus>, cx: &mut App) {
    session::open(target.route(focus.as_ref()), cx);
}

/// The page. The window keeps it alive while another page is shown.
pub struct ArknightsPage {
    library: Entity<ArknightsLibrary>,
    overview: Entity<Overview>,
    detail: Option<Entity<Detail>>,
    shown: Target,
    /// The pages before this one, for a narrow window.
    history: Vec<Target>,
    compact: Option<CompactOptions>,
    links: Links,
}

impl ArknightsPage {
    /// The page of the manager. It follows the window's route.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let open =
            Rc::new(|target: Target, focus: Option<Focus>, _: &mut Window, cx: &mut App| open(target, focus, cx));
        let mut this = Self::build(None, Links { open, open_in_manager: None }, window, cx);
        // The user may come back from Explorer.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.library.update(cx, |library, cx| library.look_for_changes(cx));
            }
        })
        .detach();
        cx.subscribe_in(&cx.session(), window, |this, session, event: &SessionEvent, window, cx| match event {
            // A route that was opened before the games were read is followed once they are.
            SessionEvent::RouteChanged | SessionEvent::GameSwitched => {
                let target = match session.read(cx).route() {
                    Route::Library(target) if session.read(cx).is_game(GAME) => target.clone(),
                    _ => return stop_sounds(cx),
                };
                this.follow(&target, window, cx);
            }
            _ => {}
        })
        .detach();
        if let Route::Library(target) = cx.session().read(cx).route().clone() {
            this.follow(&target, window, cx);
        }
        this
    }

    /// The same library in one column, for the window in the game. It has a history of its own.
    pub fn compact(options: CompactOptions, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = cx.weak_entity();
        let open = Rc::new(move |target: Target, focus: Option<Focus>, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.show(target, focus, window, cx));
        });
        let links = Links { open, open_in_manager: options.open_in_manager.clone() };
        let mut this = Self::build(Some(options), links, window, cx);
        this.shown = Target::Tab(Tab::Operators);
        this.overview.update(cx, |overview, cx| overview.select(Tab::Operators, cx));
        this
    }

    fn build(compact: Option<CompactOptions>, links: Links, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let library = ArknightsLibrary::global(cx);
        let overview = cx.new(|cx| Overview::new(compact.clone(), links.clone(), window, cx));
        // Heard wherever the focus is; right after a page was opened nothing has it.
        let (own, narrow) = (window.window_handle(), compact.is_some());
        cx.observe_keystrokes(move |this: &mut Self, event, window, cx| {
            if event.keystroke.key != "f5" || window.window_handle() != own {
                return;
            }
            let session = cx.session();
            let session = session.read(cx);
            if narrow || (session.is_game(GAME) && matches!(session.route(), Route::Library(_))) {
                this.overview.update(cx, |overview, cx| overview.refresh(window, cx));
            }
        })
        .detach();
        Self { library, overview, detail: None, shown: Target::Tab(Tab::All), history: Vec::new(), compact, links }
    }

    fn follow(&mut self, target: &LibraryTarget, window: &mut Window, cx: &mut Context<Self>) {
        match Target::of_route(target) {
            Some((target, focus)) => self.go(target, focus, window, cx),
            // The library's own tab: back to where the lists were left.
            None => {
                let tab = self.overview.read(cx).tab();
                self.go(Target::Tab(tab), None, window, cx);
            }
        }
    }

    /// Opens a page and remembers the present one for [`go_back`](Self::go_back).
    pub fn show(&mut self, target: Target, focus: Option<Focus>, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown != target {
            self.history.push(self.shown.clone());
        }
        self.go(target, focus, window, cx);
    }

    fn go(&mut self, target: Target, focus: Option<Focus>, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown != target {
            stop_sounds(cx);
        }
        match &target {
            Target::Tab(tab) => {
                self.detail = None;
                self.overview.update(cx, |overview, cx| overview.select(*tab, cx));
            }
            _ => {
                let kept = self.detail.clone().filter(|detail| {
                    *detail.read(cx).target() == target || detail.update(cx, |detail, cx| detail.switch(&target, cx))
                });
                if let Some(detail) = kept {
                    if let Some(focus) = focus {
                        detail.update(cx, |detail, cx| detail.focus(focus, cx));
                    }
                } else {
                    let (links, compact) = (self.links.clone(), self.compact.clone());
                    let wanted = target.clone();
                    self.detail = Some(cx.new(|cx| Detail::new(wanted, focus, links, compact, window, cx)));
                }
            }
        }
        self.shown = target;
        cx.notify();
    }

    /// Goes one step back: from a version to its thing, from a thing to the list. False at the
    /// start.
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(detail) = &self.detail
            && detail.update(cx, |detail, cx| detail.close_part(cx))
        {
            return true;
        }
        match self.history.pop() {
            Some(target) => {
                self.go(target, None, window, cx);
                true
            }
            None if self.detail.is_some() => {
                let tab = self.overview.read(cx).tab();
                self.go(Target::Tab(tab), None, window, cx);
                true
            }
            None => false,
        }
    }

    /// Movement and sound stop while the window is hidden. Shown again, it looks for changes.
    pub fn suspend(&mut self, suspended: bool, cx: &mut Context<Self>) {
        if !suspended {
            self.library.update(cx, |library, cx| library.look_for_changes(cx));
        } else {
            stop_sounds(cx);
            if let Some(detail) = &self.detail {
                detail.update(cx, |detail, cx| detail.suspend(cx));
            }
        }
    }

    fn drop_area(&self) -> FileDrop {
        let target = match &self.shown {
            Target::Operator(name) => Some(name.clone()),
            _ => None,
        };
        let named = target.clone();
        FileDrop::new("files").target(
            move |paths, cx| Some(imports::drop_plan(paths, named.as_ref(), cx)),
            move |paths, window, cx| {
                let target = ImportTarget { character: target.clone(), ..Default::default() };
                imports::start(paths.to_vec(), target, window, cx);
            },
        )
    }
}

impl Render for ArknightsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let failed = self.library.read(cx).error().cloned();
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(failed.map(|error| {
                Notice::new(Tone::Danger, error).action(
                    Button::new("again", t!("common.actions.retry")).small().on_click({
                        let library = self.library.clone();
                        move |_, _, cx| library.update(cx, |library, cx| library.read_again(None, cx))
                    }),
                )
            }))
            .child(div().flex_1().min_h_0().map(|page| match &self.detail {
                Some(detail) => page.child(detail.clone()),
                None => page.child(self.overview.clone()),
            }))
            .child(self.drop_area())
    }
}

#[cfg(test)]
mod tests {
    use super::{Focus, LibraryTarget, Route, Tab, Target};

    #[test]
    fn a_route_leads_to_the_page_it_was_made_from() {
        let pages = [
            (Target::Tab(Tab::Namecards), None),
            (Target::Operator("能天使".into()), Some(Focus::Mod("原皮 · 立绘›A".into()))),
            (Target::Story("main_1".into()), Some(Focus::Part("avg/images/75_i02.ab".into()))),
            (Target::Item("item:arts/ui/namecardskin/[uc]nc_a.ab".into()), None),
        ];
        for (page, focus) in pages {
            let Route::Library(target) = page.route(focus.as_ref()) else { panic!("another page") };
            assert_eq!(Target::of_route(&target), Some((page, focus)));
        }
        assert_eq!(Target::of_route(&LibraryTarget::default()), None);
    }
}
