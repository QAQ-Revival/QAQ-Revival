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
    characters::shelves::CHARACTERS,
    error::{Result, error_code},
    support::jobs::{JOBS_CHANGED, JobStatus},
    t, task,
    view::{
        categories::{LibraryLayout, Place, character_label, heading, tab_label},
        character_list::{self, CharacterIndex, CharacterPreferences, CharacterRow, place_name},
        loaders::LoaderFilter,
    },
};
use qaqr_ui::{
    icon::Lucide,
    menu::{Menu, MenuItem},
    session::{SessionEvent, SessionExt as _},
};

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
    /// Pinned characters, the sorting or the tab on view are different.
    Arrangement,
}

#[derive(Clone)]
struct Listed {
    characters: Rc<Vec<CharacterSummary>>,
    index: Rc<CharacterIndex>,
    layout: Rc<LibraryLayout>,
    hidden: usize,
}

impl Listed {
    fn new(found: Characters) -> Self {
        let index = CharacterIndex::new(&found.characters);
        let layout = found.library.as_ref().map(LibraryLayout::new).unwrap_or_default();
        Self {
            characters: Rc::new(found.characters),
            index: Rc::new(index),
            layout: Rc::new(layout),
            hidden: found.hidden_count,
        }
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
    /// The tab on view; nothing for all of them.
    tab: Option<String>,
    /// How far the folders of an older library are sorted into tabs, while that goes on.
    sorting: Option<Option<f32>>,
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

pub(crate) struct Current(pub(crate) Entity<Library>);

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

/// The tabs of the library as a menu. `chosen` follows the choice, for a list that has to go back
/// to its beginning.
pub fn tab_menu(library: &Entity<Library>, chosen: impl Fn(&mut App) + Clone + 'static, cx: &App) -> Menu {
    let state = library.read(cx);
    let shown = state.tab();
    let entry = |label: String, tab: Option<&str>| {
        let (library, chosen, tab_name) = (library.clone(), chosen.clone(), tab.map(str::to_owned));
        MenuItem::choice(label, tab == shown).on_click(move |_, _, cx| {
            library.update(cx, |library, cx| library.select_tab(tab_name.as_deref(), cx));
            chosen(cx);
        })
    };
    let tabs = state.layout().tabs().map(|tab| entry(tab_label(tab), Some(tab)));
    Menu::new().item(entry(t!("characters.categories.all"), None)).separator().items(tabs)
}

/// What stands over a group of folders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heading {
    /// The group is all there is on the page.
    None,
    Tab(SharedString),
    Kind(Place),
}

impl Heading {
    pub fn label(&self) -> String {
        match self {
            Heading::None => String::new(),
            Heading::Tab(tab) => tab_label(tab),
            Heading::Kind(place) => heading(place),
        }
    }
}

/// The job that sorts an older library into its tabs.
const SORT_JOB: &str = "library-sort";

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
        // Sorting an older library can take a while, and the list has to wait for it.
        cx.spawn(async |library, cx| {
            let mut changes = JOBS_CHANGED.stream();
            while let Some(jobs) = changes.latest().await {
                let job = jobs.iter().find(|job| job.kind == SORT_JOB && job.status == JobStatus::Running);
                let sorting = job.map(|job| {
                    let progress = job.progress.as_ref().filter(|progress| progress.total > 0)?;
                    Some(progress.done as f32 / progress.total as f32)
                });
                let update = library.update(cx, |library, cx| {
                    if library.sorting != sorting {
                        library.sorting = sorting;
                        cx.notify();
                    }
                });
                if update.is_err() {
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
        self.tab = None;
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
                    || *self.listed.layout != found.library.as_ref().map(LibraryLayout::new).unwrap_or_default()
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

    /// The tabs, and what they are divided into. Arknights has none here.
    pub fn layout(&self) -> &LibraryLayout {
        &self.listed.layout
    }

    /// The tab the user chose, nothing for all of them.
    pub fn tab(&self) -> Option<&str> {
        self.listed.layout.tab(self.tab.as_deref())
    }

    /// Whether a folder belongs to the tab on view.
    pub fn is_on_view(&self, character: &CharacterSummary) -> bool {
        self.tab().is_none_or(|tab| character.place.as_ref().is_some_and(|place| place.tab == tab))
    }

    /// The name on a folder's card and row.
    pub fn title(&self, character: &CharacterSummary) -> SharedString {
        character_label(character).into()
    }

    /// What stands for a folder without a picture. Nothing for a character, whose initials do.
    pub fn symbol(&self, character: &CharacterSummary) -> Option<Lucide> {
        Some(match character.place.as_ref()?.tab.as_str() {
            CHARACTERS => return None,
            "NPC" => Lucide::UsersRound,
            "武器" => Lucide::Sword,
            "场景与载具" => Lucide::Mountain,
            "界面" => Lucide::PanelsTopLeft,
            "公用" => Lucide::Boxes,
            "功能" => Lucide::SlidersHorizontal,
            _ => Lucide::Folder,
        })
    }

    /// Running while an older library is sorted into its tabs, with how much of it is done.
    pub fn sorting(&self) -> Option<Option<f32>> {
        self.sorting
    }

    /// Puts rows under their headings, in the order they come. With `by_kind` a tab that has kinds
    /// is divided by them. `keep_empty` lists the kinds of the open tab that have nothing in them.
    pub fn divide(
        &self,
        rows: Vec<CharacterRow>,
        by_kind: bool,
        keep_empty: bool,
    ) -> (Vec<CharacterRow>, Vec<(Heading, usize)>) {
        let layout = &self.listed.layout;
        let open = self.tab();
        let characters = || rows.iter().map(|row| &self.listed.characters[row.index]);
        let tabs: Vec<&str> = open.map_or_else(|| layout.tabs().collect(), |tab| vec![tab]);
        let mut ordered = Vec::with_capacity(rows.len());
        let mut sections = Vec::new();
        let mut add = |heading: Heading, members: Vec<usize>| {
            sections.push((heading, members.len()));
            ordered.extend(members.into_iter().map(|position| rows[position]));
        };
        for tab in tabs {
            let whole = if open.is_none() { Heading::Tab(tab.to_owned().into()) } else { Heading::None };
            let groups = layout.groups(tab, characters());
            if !by_kind {
                let mut members: Vec<usize> = groups.into_iter().flat_map(|group| group.1).collect();
                members.sort_unstable();
                if !members.is_empty() {
                    add(whole, members);
                }
                continue;
            }
            for (place, members) in groups {
                if !members.is_empty() || (keep_empty && open.is_some() && place.is_some()) {
                    add(place.map_or_else(|| whole.clone(), Heading::Kind), members);
                }
            }
        }
        // What lies in no tab is listed all the same.
        let lost: Vec<usize> = (0..rows.len())
            .filter(|position| {
                let place = self.listed.characters[rows[*position].index].place.as_ref();
                place.is_none_or(|place| layout.tab(Some(&place.tab)).is_none())
            })
            .collect();
        if !lost.is_empty() {
            add(Heading::None, lost);
        }
        (ordered, sections)
    }

    pub fn select_tab(&mut self, tab: Option<&str>, cx: &mut Context<Self>) {
        if self.tab.as_deref() != tab {
            self.tab = tab.map(str::to_owned);
            cx.emit(LibraryEvent::Arrangement);
            cx.notify();
        }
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

    fn change(&mut self, name: &str, change: impl FnOnce(&mut CharacterSummary)) {
        if let Some(character) = Rc::make_mut(&mut self.listed.characters).iter_mut().find(|entry| entry.name == name) {
            change(character);
        }
    }

    /// Moves a folder into another tab or kind, on disk too. The page shows it there at once.
    pub fn set_place(&mut self, name: &str, place: Place, cx: &mut Context<Self>) -> Task<Result<()>> {
        self.change(name, |character| {
            character.place = Some(place.clone());
            character.loose = false;
        });
        cx.emit(LibraryEvent::Characters);
        cx.notify();
        let name = name.to_owned();
        cx.spawn(async move |library, cx| {
            let moved = task::attempt(move || characters::set_character_place(&name, &place)).await;
            library.update(cx, |library, cx| library.reload(cx))?;
            moved
        })
    }

    /// Puts a character beside another one and saves the order.
    pub fn move_character(
        &mut self,
        name: &str,
        beside: character_list::Place,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let names: Vec<_> = self.listed.characters.iter().map(|character| character.name.clone()).collect();
        let Some(order) = place_name(&names, name, beside) else { return Task::ready(Ok(())) };
        let mut characters = Vec::clone(&self.listed.characters);
        characters.sort_by_key(|character| order.iter().position(|name| *name == character.name));
        self.listed.index = Rc::new(CharacterIndex::new(&characters));
        self.listed.characters = Rc::new(characters);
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

#[cfg(test)]
mod tests {
    use super::*;
    use qaqr_core::characters::shelves::{LibraryShelves, LibraryTab};

    fn library(tab: Option<&str>, folders: &[(&str, &str, Option<&str>)]) -> Library {
        let characters = folders.iter().map(|(name, tab, kind)| CharacterSummary {
            name: (*name).into(),
            counts: ModCounts::default(),
            cover: None,
            loaders: Vec::new(),
            skin_count: 0,
            search_terms: Vec::new(),
            parts: None,
            place: Some(Place { tab: (*tab).into(), kind: kind.map(str::to_owned) }),
            loose: false,
        });
        let kinds = ["大世界", "滑翔翼", "载具"].map(str::to_owned).to_vec();
        let tabs = [(CHARACTERS, None), ("武器", None), ("场景与载具", Some(kinds)), ("我的分类", None)];
        let tabs = tabs.map(|(name, kinds)| LibraryTab { name: name.into(), kinds }).to_vec();
        Library {
            listed: Listed::new(Characters {
                characters: characters.collect(),
                hidden_count: 0,
                library: Some(LibraryShelves { tabs, sorted: true }),
            }),
            tab: tab.map(str::to_owned),
            ..Default::default()
        }
    }

    fn divided(library: &Library, by_kind: bool, keep_empty: bool) -> (Vec<String>, Vec<(String, usize)>) {
        let characters = library.characters();
        let on_view = (0..characters.len()).filter(|index| library.is_on_view(&characters[*index]));
        let (rows, sections) = library.divide(on_view.map(|index| library.row(index)).collect(), by_kind, keep_empty);
        let names = rows.iter().map(|row| characters[row.index].name.clone()).collect();
        (names, sections.into_iter().map(|(heading, count)| (heading.label(), count)).collect())
    }

    #[test]
    fn folders_stand_under_their_tab_and_an_open_tab_shows_every_kind() {
        let folders = [
            ("风之翼", "场景与载具", Some("滑翔翼")),
            ("今汐", CHARACTERS, None),
            ("海滩", "场景与载具", Some("大世界")),
            ("杂物", "我的分类", None),
            ("长离", CHARACTERS, None),
        ];
        let names = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        let sections = |sections: &[(&str, usize)]| -> Vec<(String, usize)> {
            sections.iter().map(|(name, count)| (t!(*name), *count)).collect()
        };
        // All tabs together keep the order the rows came in. A tab the user made has its folder's name.
        let (rows, found) = divided(&library(None, &folders), false, true);
        assert_eq!(rows, names(&["今汐", "长离", "风之翼", "海滩", "杂物"]));
        let tabs = [("characters.categories.characters", 2), ("characters.categories.world", 2), ("我的分类", 1)];
        assert_eq!(found, sections(&tabs));

        let world = library(Some("场景与载具"), &folders);
        let (rows, found) = divided(&world, true, true);
        assert_eq!(rows, names(&["海滩", "风之翼"]));
        let kinds = [("characters.kinds.scenes", 1), ("characters.kinds.gliders", 1), ("characters.kinds.vehicles", 0)];
        assert_eq!(found, sections(&kinds));
        // A search leaves out what has nothing in it.
        assert_eq!(divided(&world, true, false).1, sections(&kinds[..2]));

        let characters = library(Some(CHARACTERS), &folders);
        assert_eq!(divided(&characters, true, true), (names(&["今汐", "长离"]), vec![(String::new(), 2)]));
        // A tab that is gone counts as all of them.
        assert_eq!(library(Some("旧分类"), &folders).tab(), None);
    }
}
