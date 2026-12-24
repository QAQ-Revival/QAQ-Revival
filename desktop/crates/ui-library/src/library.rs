//! The characters of the current game, shared by the overview, the list beside a character, the
//! import and the pages of Arknights.
//!
//! ```ignore
//! let library = cx.library();
//! cx.subscribe(&library, |page, _, event: &LibraryEvent, cx| …).detach();
//! library.read(cx).characters();
//! ```

use std::{collections::HashMap, rc::Rc, time::Duration};

use gpui_kit::{App, AppContext, Context, Entity, EventEmitter, Global, SharedString, Task};
use qaqr_core::{
    api::{
        characters::{self, CharacterSummary, Characters, LoaderCounts, ModCounts},
        games::GameInfo,
    },
    desktop::notifications::{ChangeReason, MODS_CHANGED, ModsChanged},
    error::{Result, error_code},
    task,
    view::{
        categories::LibraryCategories,
        character_list::{CharacterIndex, CharacterPreferences, CharacterRow, move_name},
        loaders::LoaderFilter,
    },
};
use qaqr_ui::session::{SessionEvent, SessionExt as _};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum LoadState {
    /// Nothing was read yet.
    #[default]
    Loading,
    Ready,
    /// The game has no Mods folder, or it is gone.
    MissingFolder,
    Failed(SharedString),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryEvent {
    /// Another game is shown.
    Game,
    /// Characters, their counts or their order are different.
    Characters,
    /// The loader filter or the loaders are different.
    Loaders,
    /// Pinned characters, the sorting or the categories are different.
    Arrangement,
}

#[derive(Clone)]
struct Listed {
    characters: Rc<Vec<CharacterSummary>>,
    index: Rc<CharacterIndex>,
    hidden: usize,
}

impl Listed {
    fn new(found: Characters) -> Self {
        let index = CharacterIndex::new(&found.characters);
        Self { characters: Rc::new(found.characters), index: Rc::new(index), hidden: found.hidden_count }
    }
}

impl Default for Listed {
    fn default() -> Self {
        Self::new(Characters::default())
    }
}

#[derive(Default)]
pub struct Library {
    game: Option<GameInfo>,
    listed: Listed,
    state: LoadState,
    preferences: CharacterPreferences,
    /// Nothing for Arknights, which has categories of its own.
    categories: Option<LibraryCategories>,
    loaders: LoaderFilter,
    /// The lists of the games shown before, so that going back to one is immediate.
    earlier: HashMap<String, Listed>,
    reading: Option<Task<()>>,
    /// Something changed while the list was being read.
    again: bool,
    waiting: Option<Task<()>>,
    /// The character whose page reports its own counts.
    open: Option<SharedString>,
    /// A change of the open character was left to its page.
    stale: bool,
}

impl EventEmitter<LibraryEvent> for Library {}

struct Current(Entity<Library>);

impl Global for Current {}

pub trait LibraryExt {
    fn library(&mut self) -> Entity<Library>;
}

impl LibraryExt for App {
    fn library(&mut self) -> Entity<Library> {
        if !self.has_global::<Current>() {
            let library = self.new(Library::new);
            self.set_global(Current(library));
        }
        self.global::<Current>().0.clone()
    }
}

/// What tells one library from another: the game and the folder its Mods are in.
fn scope(game: &GameInfo) -> String {
    format!("{}|{}|{}", game.id, game.mod_folder_path, game.primary_loader.as_deref().unwrap_or_default())
}

impl Library {
    fn new(cx: &mut Context<Self>) -> Self {
        let session = cx.session();
        cx.subscribe(&session, |library, _, event: &SessionEvent, cx| {
            if *event != SessionEvent::RouteChanged {
                library.follow_game(cx);
            }
        })
        .detach();
        cx.spawn(async |library, cx| {
            let mut changes = MODS_CHANGED.stream();
            while let Some(change) = changes.next().await {
                if library.update(cx, |library, cx| library.mods_changed(change, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut library = Self::default();
        library.follow_game(cx);
        library
    }

    fn follow_game(&mut self, cx: &mut Context<Self>) {
        let game = cx.session().read(cx).game().cloned();
        if game == self.game {
            return;
        }
        let old = self.game.as_ref().map(scope);
        let new = game.as_ref().map(scope);
        self.game = game;
        if old == new {
            self.load_loaders(cx);
            return;
        }
        if let Some(old) = old
            && self.state == LoadState::Ready
        {
            self.earlier.insert(old, self.listed.clone());
        }
        let known = new.and_then(|scope| self.earlier.get(&scope).cloned());
        self.state = if known.is_some() { LoadState::Ready } else { LoadState::Loading };
        self.listed = known.unwrap_or_default();
        let id = self.game_id().to_owned();
        self.preferences = CharacterPreferences::load(&id);
        self.categories = LibraryCategories::load(&id);
        self.load_loaders(cx);
        self.stale = false;
        // An answer about the former game must not arrive any more.
        self.reading = None;
        self.waiting = None;
        self.again = false;
        cx.emit(LibraryEvent::Game);
        cx.notify();
        if self.game.is_some() {
            self.reload(cx);
        }
    }

    fn load_loaders(&mut self, cx: &mut Context<Self>) {
        let loaders = self.game.as_ref().map(LoaderFilter::load).unwrap_or_default();
        if loaders != self.loaders {
            self.loaders = loaders;
            cx.emit(LibraryEvent::Loaders);
            cx.notify();
        }
    }

    fn mods_changed(&mut self, change: ModsChanged, cx: &mut Context<Self>) {
        let other_game = !change.game_id.is_empty() && change.game_id != self.game_id();
        if other_game || change.reason == ChangeReason::Preview {
            return;
        }
        if !change.full_refresh && self.open.as_deref() == Some(change.character_name.as_str()) {
            self.stale = true;
            return;
        }
        // Changes come in groups; one reading serves them all.
        let delay = if change.full_refresh || change.reason == ChangeReason::PresetApplied { 120 } else { 40 };
        self.waiting = Some(cx.spawn(async move |library, cx| {
            cx.background_executor().timer(Duration::from_millis(delay)).await;
            let _ = library.update(cx, |library, cx| library.reload(cx));
        }));
    }

    /// Reads the list again. What is shown stays until the answer is there.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if self.reading.is_some() {
            self.again = true;
            return;
        }
        self.stale = false;
        self.reading = Some(cx.spawn(async |library, cx| {
            let found = task::attempt(characters::get_characters).await;
            let _ = library.update(cx, |library, cx| library.receive(found, cx));
        }));
    }

    /// Reads everything again and says how it went, for the user who asked for it.
    pub fn refresh(&mut self, cx: &mut Context<Self>) -> Task<Result<()>> {
        cx.spawn(async |library, cx| {
            let found = task::attempt(characters::refresh_characters).await;
            let failed = found.as_ref().err().map(|error| qaqr_core::error::Error::msg(format!("{error:#}")));
            library.update(cx, |library, cx| library.receive(found, cx))?;
            failed.map_or(Ok(()), Err)
        })
    }

    fn receive(&mut self, found: Result<Characters>, cx: &mut Context<Self>) {
        self.reading = None;
        match found {
            Ok(found) => {
                let changed = self.state != LoadState::Ready
                    || *self.listed.characters != found.characters
                    || self.listed.hidden != found.hidden_count;
                self.state = LoadState::Ready;
                if changed {
                    self.listed = Listed::new(found);
                    cx.emit(LibraryEvent::Characters);
                }
            }
            Err(error) => {
                log::warn!("characters: {error:#}");
                let missing = matches!(error_code(&error), Some("MODS_PATH_NOT_SET" | "MODS_PATH_NOT_FOUND"));
                self.state = if missing { LoadState::MissingFolder } else { LoadState::Failed(error.to_string().into()) };
                self.listed = Listed::default();
                cx.emit(LibraryEvent::Characters);
            }
        }
        cx.notify();
        if std::mem::take(&mut self.again) {
            self.reload(cx);
        }
    }

    pub fn state(&self) -> &LoadState {
        &self.state
    }

    pub fn game(&self) -> Option<&GameInfo> {
        self.game.as_ref()
    }

    /// Empty while no game is known.
    pub fn game_id(&self) -> &str {
        self.game.as_ref().map_or("", |game| &game.id)
    }

    /// In the order the service keeps them.
    pub fn characters(&self) -> &Rc<Vec<CharacterSummary>> {
        &self.listed.characters
    }

    pub fn character(&self, name: &str) -> Option<&CharacterSummary> {
        self.listed.characters.iter().find(|character| character.name == name)
    }

    pub fn index(&self) -> &CharacterIndex {
        &self.listed.index
    }

    pub fn hidden_count(&self) -> usize {
        self.listed.hidden
    }

    pub fn preferences(&self) -> &CharacterPreferences {
        &self.preferences
    }

    pub fn categories(&self) -> Option<&LibraryCategories> {
        self.categories.as_ref()
    }

    pub fn loaders(&self) -> &LoaderFilter {
        &self.loaders
    }

    /// A row of this character with the counts the loader filter leaves.
    pub fn row(&self, index: usize) -> CharacterRow {
        let character = &self.listed.characters[index];
        CharacterRow { index, counts: self.loaders.counts(character.counts, &character.loaders) }
    }

    /// Shows the Mods of one loader, or of all for an empty `filter`.
    pub fn select_loader(&mut self, filter: &str, cx: &mut Context<Self>) {
        if self.loaders.filter != filter {
            let game = self.game_id().to_owned();
            self.loaders.select(&game, filter);
            cx.emit(LibraryEvent::Loaders);
            cx.notify();
        }
    }

    /// Changes how the characters are arranged.
    pub fn arrange(&mut self, change: impl FnOnce(&mut CharacterPreferences), cx: &mut Context<Self>) {
        change(&mut self.preferences);
        cx.emit(LibraryEvent::Arrangement);
        cx.notify();
    }

    /// Changes which category folders belong to.
    pub fn categorize(&mut self, change: impl FnOnce(&mut LibraryCategories), cx: &mut Context<Self>) {
        if let Some(categories) = &mut self.categories {
            change(categories);
            cx.emit(LibraryEvent::Arrangement);
            cx.notify();
        }
    }

    /// Puts a character where another one is and saves the order.
    pub fn move_character(&mut self, dragged: &str, target: &str, cx: &mut Context<Self>) -> Task<Result<()>> {
        let names: Vec<_> = self.listed.characters.iter().map(|character| character.name.clone()).collect();
        let Some(order) = move_name(&names, dragged, target) else { return Task::ready(Ok(())) };
        let mut characters = Vec::clone(&self.listed.characters);
        characters.sort_by_key(|character| order.iter().position(|name| *name == character.name));
        self.listed = Listed::new(Characters { characters, hidden_count: self.listed.hidden });
        self.preferences.custom_order = true;
        cx.emit(LibraryEvent::Characters);
        cx.notify();
        cx.spawn(async |library, cx| {
            let saved = task::attempt(move || characters::save_character_order(order)).await;
            library.update(cx, |library, cx| match &saved {
                Ok(()) => library.preferences.set_custom_order(),
                Err(_) => library.reload(cx),
            })?;
            saved
        })
    }

    /// The page of this character is open and reports the counts itself; `None` for the overview.
    pub fn set_open(&mut self, character: Option<SharedString>, cx: &mut Context<Self>) {
        if self.open != character {
            self.open = character;
            if std::mem::take(&mut self.stale) {
                self.reload(cx);
            }
        }
    }

    /// The counts of a character as its page knows them, without reading the disk.
    pub fn set_counts(&mut self, name: &str, counts: ModCounts, loaders: Vec<LoaderCounts>, cx: &mut Context<Self>) {
        let characters = Rc::make_mut(&mut self.listed.characters);
        let Some(character) = characters.iter_mut().find(|character| character.name == name) else { return };
        if character.counts != counts || character.loaders != loaders {
            character.counts = counts;
            character.loaders = loaders;
            cx.emit(LibraryEvent::Characters);
            cx.notify();
        }
    }
}
