//! What the overview itself does: putting cards into another order, and what it says when it has
//! none to show.

use qaqr_core::view::{categories::LibraryCategory, character_list::Place};
use qaqr_ui::prelude::*;

use super::{Overview, groups};
use crate::{
    imports::{self, ImportTarget},
    library::{Heading, LibraryExt as _},
};

impl Overview {
    /// A card was dropped between others, perhaps those below another heading.
    pub(super) fn move_character(&mut self, moved: &Moved, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let characters = library.characters();
        let name_at = |item: usize| self.rows.get(item).map(|row| characters[row.index].name.clone());
        let Some(name) = moved.items.first().and_then(|item| name_at(*item)) else { return };
        let Some((heading, count)) = self.sections.get(moved.section).copied() else { return };
        let first: usize = self.sections[..moved.section].iter().map(|section| section.1).sum();
        // At the end of a section the card goes behind its last one.
        let end = first + count;
        let neighbour = if moved.before < end {
            name_at(moved.before).map(|other| (other, true))
        } else {
            end.checked_sub(1).filter(|last| *last >= first).and_then(name_at).map(|other| (other, false))
        };
        let now = library.categories().map(|categories| categories.place_of(&name)).unwrap_or_default();
        let place = match heading {
            Heading::Kind(place) if place != now => Some(place),
            Heading::Tab(tab) if tab != now.category => library.layout().place_for_new(Some(tab)),
            _ => None,
        };
        let saved = self.library.update(cx, |library, cx| {
            if place.is_some() {
                library.categorize(|categories| categories.assign(&name, place), cx);
            }
            match &neighbour {
                Some((other, true)) => library.move_character(&name, Place::Before(other), cx),
                Some((other, false)) => library.move_character(&name, Place::After(other), cx),
                None => Task::ready(Ok(())),
            }
        });
        cx.spawn_in(window, async move |_, cx| {
            if let Err(error) = saved.await {
                let _ = cx.update(|window, cx| Toast::error(&error).show_in(window, cx));
            }
        })
        .detach();
    }

    pub(super) fn missing_folder(&self, cx: &mut Context<Self>) -> AnyElement {
        let library = self.library.read(cx);
        let name = library.game().map(|game| game.name.clone()).unwrap_or_default();
        EmptyState::new(Lucide::FolderX, t!("characters.errors.modsFolderUnset", name = name))
            .action(
                Button::new("settings", t!("characters.actions.openGameSettings"))
                    .primary()
                    .on_click(|_, _, cx| session::open(Route::GameSettings(Some("game-paths".into())), cx)),
            )
            .into_any_element()
    }

    pub(super) fn failed(&self, error: SharedString) -> AnyElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(InlineError::new(error).on_retry(|_, cx| cx.library().update(cx, |library, cx| library.reload(cx))))
            .into_any_element()
    }

    /// No character fits the search or the filter.
    pub(super) fn nothing(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.query.is_empty() {
            return EmptyState::new(Lucide::SearchX, t!("characters.search.noMatches"))
                .action(
                    Button::new("clear", t!("common.actions.clearSearch"))
                        .on_click(cx.listener(|this, _, _, cx| this.search(SharedString::default(), cx))),
                )
                .into_any_element();
        }
        let library = self.library.read(cx);
        let loaders = library.loaders();
        // Folders are only listed without Mods while no loader is chosen.
        let open = library.category().filter(|_| loaders.filter.is_empty());
        if let Some(tab) = open.filter(|tab| *tab != LibraryCategory::Characters) {
            let place = library.layout().place_for_new(Some(tab));
            return EmptyState::new(Lucide::FolderOpen, t!("characters.categories.emptyTitle", title = tab.label()))
                .detail(t!("characters.categories.emptyHint"))
                .action(
                    Button::new("add-first", t!("characters.categories.add"))
                        .icon(Lucide::FolderPlus)
                        .on_click(move |_, window, cx| groups::add(place, window, cx)),
                )
                .into_any_element();
        }
        let text = match loaders.loaders.iter().find(|loader| loader.id == loaders.filter) {
            Some(loader) => t!("characters.filter.noLoaderMods", loader = loader.label),
            None => t!("desktop.library.empty"),
        };
        EmptyState::new(Lucide::Shirt, text)
            .detail(t!("desktop.library.emptyHint"))
            .action(
                Button::new("import-first", t!("characters.import.title"))
                    .primary()
                    .icon(Lucide::Plus)
                    .on_click(|_, window, cx| imports::open(ImportTarget::default(), window, cx)),
            )
            .into_any_element()
    }
}
