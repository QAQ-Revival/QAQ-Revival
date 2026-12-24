//! What the overview itself does: putting cards into another order, and what it says when it has
//! none to show.

use qaqr_core::{
    characters::shelves::CHARACTERS,
    view::{categories::tab_label, character_list::Place},
};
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
        let Some((heading, count)) = self.sections.get(moved.section).cloned() else { return };
        let first: usize = self.sections[..moved.section].iter().map(|section| section.1).sum();
        // At the end of a section the card goes behind its last one.
        let end = first + count;
        let neighbour = if moved.before < end {
            name_at(moved.before).map(|other| (other, true))
        } else {
            end.checked_sub(1).filter(|last| *last >= first).and_then(name_at).map(|other| (other, false))
        };
        let now = library.character(&name).and_then(|character| character.place.clone());
        let place = match &heading {
            Heading::Kind(place) if now.as_ref() != Some(place) => Some(place.clone()),
            Heading::Tab(tab) if now.is_none_or(|now| now.tab != **tab) => library.layout().place_for_new(Some(tab)).cloned(),
            _ => None,
        };
        // Before the library is sorted on disk there is nowhere else to go.
        let place = place.filter(|place| library.layout().places.contains(place));
        let (moved, ordered) = self.library.update(cx, |library, cx| {
            let ordered = match &neighbour {
                Some((other, true)) => library.move_character(&name, Place::Before(other), cx),
                Some((other, false)) => library.move_character(&name, Place::After(other), cx),
                None => Task::ready(Ok(())),
            };
            (place.map_or(Task::ready(Ok(())), |place| library.set_place(&name, place, cx)), ordered)
        });
        let saved = async move {
            moved.await?;
            ordered.await
        };
        cx.spawn_in(window, async move |_, cx| {
            if let Err(error) = saved.await {
                let _ = cx.update(|window, cx| Toast::error(&error).show_in(window, cx));
            }
        })
        .detach();
    }

    /// A library from before there were tabs is sorted into them, which its characters wait for.
    pub(super) fn sorting(&self, done: Option<f32>, cx: &App) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.))
            .child(div().text_color(cx.tokens().fg2).child(t!("desktop.library.sorting")))
            .child(div().w(px(280.)).child(ProgressBar::new(done)))
            .into_any_element()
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
        let open = library.tab().filter(|_| loaders.filter.is_empty());
        if let Some(tab) = open.filter(|tab| *tab != CHARACTERS) {
            let place = library.layout().place_for_new(Some(tab)).cloned();
            return EmptyState::new(Lucide::FolderOpen, t!("characters.categories.emptyTitle", title = tab_label(tab)))
                .detail(t!("characters.categories.emptyHint"))
                .action(
                    Button::new("add-first", t!("characters.categories.add"))
                        .icon(Lucide::FolderPlus)
                        .on_click(move |_, window, cx| groups::add(place.clone(), window, cx)),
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
