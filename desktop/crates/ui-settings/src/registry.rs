//! What a page of settings is, and how the pages of each area reach the frame.
//!
//! The frame draws the navigation, the title bar, the scrolling and the width. A page is an entity
//! that draws its groups inside [`groups`] and is registered under its id by the `pages()` of its
//! module:
//!
//! ```ignore
//! PageDef::game("genshin-anticrash", |game, window, cx| cx.new(|cx| AntiErrorPage::new(game, window, cx)).into())
//!     .finds("", &["settings.genshin.antiError.title"])
//! ```

use std::rc::Rc;

use qaqr_core::api::games::GameInfo;
use qaqr_ui::prelude::*;

/// A page of settings.
pub trait SettingsPart: Render + Sized {
    /// Adds a line of description and actions to the title bar. Drawn with every frame.
    fn head(&mut self, head: Head, _: &mut Window, _: &mut Context<Self>) -> Head {
        head
    }

    /// Called with `true` on every visit and whenever a link asks for a part of the page, with
    /// `false` when the page is left. The page stays alive in between.
    fn shown(&mut self, _shown: bool, _focus: Option<SharedString>, _: &mut Window, _: &mut Context<Self>) {}
}

/// The title bar of a page. The content scrolls beneath it.
pub struct Head {
    pub(crate) title: SharedString,
    pub(crate) description: Option<SharedString>,
    pub(crate) actions: Vec<AnyElement>,
}

impl Head {
    pub(crate) fn new(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), description: None, actions: Vec::new() }
    }
    /// Replaces the title from the navigation.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }
    /// One line at the top of the content.
    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }
    /// A control at the right end of the bar, after those added before.
    pub fn action(mut self, element: impl IntoElement) -> Self {
        self.actions.push(element.into_any_element());
        self
    }
}

type DrawHead = Rc<dyn Fn(Head, &mut Window, &mut App) -> Head>;
type TellShown = Rc<dyn Fn(bool, Option<SharedString>, &mut Window, &mut App)>;
type Build = Rc<dyn Fn(&GameInfo, &mut Window, &mut App) -> OpenPage>;

/// A page that was visited.
#[derive(Clone)]
pub struct OpenPage {
    pub(crate) view: AnyView,
    pub(crate) head: DrawHead,
    pub(crate) shown: TellShown,
}

impl<T: SettingsPart> From<Entity<T>> for OpenPage {
    fn from(page: Entity<T>) -> Self {
        let (drawn, told) = (page.clone(), page.clone());
        Self {
            view: page.into(),
            head: Rc::new(move |head, window, cx| drawn.update(cx, |page, cx| page.head(head, window, cx))),
            shown: Rc::new(move |shown, focus, window, cx| {
                told.update(cx, |page, cx| page.shown(shown, focus, window, cx));
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Layout {
    #[default]
    Column,
    Wide,
    Fill,
}

/// How the frame gets a page. The navigation tables name it and say where it belongs.
#[derive(Clone)]
pub struct PageDef {
    pub(crate) id: &'static str,
    pub(crate) build: Build,
    pub(crate) layout: Layout,
    /// Keys of the texts the search finds, with the part of the page they are in.
    pub(crate) finds: Vec<(&'static str, &'static [&'static str])>,
}

impl PageDef {
    /// A page about a game. It is built on its first visit and dropped when another game becomes
    /// current.
    pub fn game(id: &'static str, build: impl Fn(&GameInfo, &mut Window, &mut App) -> OpenPage + 'static) -> Self {
        Self { id, build: Rc::new(build), layout: Layout::Column, finds: Vec::new() }
    }

    /// A page about the program. It is built on its first visit and kept.
    pub fn program(id: &'static str, build: impl Fn(&mut Window, &mut App) -> OpenPage + 'static) -> Self {
        Self::game(id, move |_, window, cx| build(window, cx))
    }

    /// Fills the island instead of keeping to one narrow column.
    pub fn wide(mut self) -> Self {
        self.layout = Layout::Wide;
        self
    }

    /// Gives the page the whole island below the title bar. It scrolls by itself.
    pub fn fill(mut self) -> Self {
        self.layout = Layout::Fill;
        self
    }

    /// Lets the search find these rows by the keys of their titles. `part` is handed to
    /// [`SettingsPart::shown`] when one is chosen, unless it is empty.
    pub fn finds(mut self, part: &'static str, keys: &'static [&'static str]) -> Self {
        self.finds.push((part, keys));
        self
    }
}

/// The column of a page's groups.
pub fn groups() -> Div {
    div().w_full().flex().flex_col().gap(px(28.))
}
