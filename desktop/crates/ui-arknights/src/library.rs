//! What the pages of Arknights draw from: everything the game has with the Mods for it. The
//! manager and the in-game window share it.
//!
//! ```ignore
//! let library = ArknightsLibrary::global(cx);
//! cx.observe(&library, |page, _, cx| page.arrange(cx)).detach();
//! library.read(cx).directory().stories
//! ```

use std::{
    collections::{BTreeSet, HashMap},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui_kit::{App, AppContext, AsyncApp, Context, Entity, EventEmitter, Global, SharedString, Task, WeakEntity};
use qaqr_core::{
    api::{
        arknights::{ModName, Quality, QualityChange, QualityRequest, arknights_quality},
        arknights_preview::{
            GameNames, LibraryMod, LibraryRead, StoryCatalogue, arknights_game_bundles, arknights_library,
            arknights_stories,
        },
    },
    desktop::notifications::{ALL_CHARACTERS, ChangeReason, MODS_CHANGED, ModsChanged},
    games::arknights::{
        service,
        view::{
            items::{self, Item},
            listed::OperatorNames,
            roster::{self, Operator},
            stories::{self, StoryBook, StoryGroup},
        },
    },
    task,
};
use qaqr_ui_library::library::{Library, LibraryEvent, LibraryExt as _};

pub const GAME: &str = "arknights";

/// Everything a list can show. Made anew on a worker whenever something changes.
#[derive(Default)]
pub struct Directory {
    pub mods: Vec<Arc<LibraryMod>>,
    /// Names shown of operators, by id.
    pub operators: OperatorNames,
    pub book: Arc<StoryBook>,
    pub stories: Vec<StoryGroup>,
    pub items: Vec<Arc<Item>>,
}

impl Directory {
    pub fn names(&self) -> &GameNames {
        &self.book.catalogue.names
    }
    pub fn story(&self, id: &str) -> Option<&StoryGroup> {
        self.stories.iter().find(|story| story.id == id)
    }
    /// A thing by its id, `item:…`.
    pub fn item(&self, id: &str) -> Option<&Arc<Item>> {
        self.items.iter().find(|item| item.id == id)
    }
    pub fn game_mod(&self, name: &ModName) -> Option<&Arc<LibraryMod>> {
        self.mods.iter().find(|entry| entry.character_name == name.character_name && entry.mod_name == name.mod_name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArknightsEvent {
    /// Things, their Mods or their names are different.
    Changed,
    /// Mods of a character are different, or of all. Its page reads them again.
    Mods(Option<SharedString>),
    /// A Mod has another cover.
    Cover(ModName),
    /// High resolution was switched for something.
    Quality,
}

/// What has to be read or made again.
#[derive(Default)]
struct Stale {
    mods: Option<Reading>,
    stories: bool,
    game: bool,
    directory: bool,
}

enum Reading {
    /// What was kept last time, without a look at the files.
    Kept,
    All,
    Characters(BTreeSet<String>),
}

enum Step {
    Mods(Reading),
    Directory,
    Stories,
    Game,
}

pub struct ArknightsLibrary {
    shared: Entity<Library>,
    active: bool,
    stale: Stale,
    work: Option<Task<()>>,
    looking: Option<Task<()>>,
    waiting: Option<Task<()>>,
    mods: Vec<Arc<LibraryMod>>,
    has_mods: bool,
    story_version: Option<String>,
    book: Arc<StoryBook>,
    stories_ready: bool,
    game_items: Arc<Vec<Arc<Item>>>,
    game_ready: bool,
    directory: Rc<Directory>,
    roster: Rc<HashMap<String, Operator>>,
    error: Option<SharedString>,
    /// Grows with every change of files, so that pictures made before are looked at again.
    revision: u64,
    quality: Option<Rc<Quality>>,
}

#[derive(Clone)]
pub(crate) struct Contents(Rc<Directory>, Rc<HashMap<String, Operator>>);

impl PartialEq for Contents {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0) && Rc::ptr_eq(&self.1, &other.1)
    }
}

impl EventEmitter<ArknightsEvent> for ArknightsLibrary {}

struct Current(Entity<ArknightsLibrary>);

impl Global for Current {}

impl ArknightsLibrary {
    pub fn global(cx: &mut App) -> Entity<Self> {
        if !cx.has_global::<Current>() {
            let library = cx.new(Self::new);
            cx.set_global(Current(library));
        }
        cx.global::<Current>().0.clone()
    }

    fn new(cx: &mut Context<Self>) -> Self {
        let shared = cx.library();
        cx.subscribe(&shared, |this, shared, event: &LibraryEvent, cx| match event {
            LibraryEvent::Game => this.follow_game(cx),
            LibraryEvent::Characters => {
                let names = stories::operator_names(shared.read(cx).characters());
                this.describe_operators(cx);
                if this.active && names != this.directory.operators {
                    this.stale.directory = true;
                    this.go_on(cx);
                }
                cx.notify();
            }
            _ => cx.notify(),
        })
        .detach();
        cx.spawn(async |this, cx| {
            let mut changes = MODS_CHANGED.stream();
            while let Some(change) = changes.next().await {
                if this.update(cx, |this, cx| this.mods_changed(change, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut this = Self {
            shared,
            active: false,
            stale: Stale::default(),
            work: None,
            looking: None,
            waiting: None,
            mods: Vec::new(),
            has_mods: false,
            story_version: None,
            book: Arc::default(),
            stories_ready: false,
            game_items: Arc::default(),
            game_ready: false,
            directory: Rc::default(),
            roster: Rc::default(),
            error: None,
            revision: 0,
            quality: None,
        };
        this.follow_game(cx);
        this
    }

    fn follow_game(&mut self, cx: &mut Context<Self>) {
        self.active = self.shared.read(cx).game_id() == GAME;
        self.revision += 1;
        if self.active {
            self.describe_operators(cx);
            self.stale.mods = Some(if self.has_mods { Reading::All } else { Reading::Kept });
            self.go_on(cx);
            gpui_kit::TaskExt::detach_and_log_err(self.read_quality(None, cx), cx);
        }
        cx.notify();
    }

    fn mods_changed(&mut self, change: ModsChanged, cx: &mut Context<Self>) {
        if !self.active || (!change.game_id.is_empty() && change.game_id != GAME) {
            return;
        }
        if change.reason == ChangeReason::Preview {
            self.revision += 1;
            if let Some(name) = change.mod_name {
                cx.emit(ArknightsEvent::Cover(ModName::new(change.character_name, name)));
            }
            cx.notify();
            return;
        }
        // A single switch updates the counts of all characters too. Only its owner is read again,
        // even when the event is about the whole list.
        let owner = match change.reason {
            ChangeReason::Toggle => change.changed_character.or(Some(change.character_name)),
            _ if change.full_refresh => None,
            _ => Some(change.character_name),
        };
        let owner = owner.filter(|name| !name.is_empty() && name != ALL_CHARACTERS);
        self.revision += 1;
        cx.emit(ArknightsEvent::Mods(owner.clone().map(SharedString::from)));
        self.read_again(owner, cx);
    }

    /// What lists are made of. It is another one only when a list has to be arranged again, not
    /// with every cover that arrives.
    pub(crate) fn contents(&self) -> Contents {
        Contents(self.directory.clone(), self.roster.clone())
    }

    /// Takes over what was changed in Explorer while the user was away.
    pub fn look_for_changes(&mut self, cx: &mut Context<Self>) {
        if !self.active || !self.has_mods || self.looking.is_some() {
            return;
        }
        self.looking = Some(cx.spawn(async |this, cx| {
            let changed = task::attempt(|| Ok(service::tend())).await.unwrap_or(false);
            let _ = this.update(cx, |this, cx| {
                this.looking = None;
                if changed {
                    this.everything_changed(cx);
                    this.shared.update(cx, |shared, cx| shared.refresh(cx)).detach();
                }
            });
        }));
    }

    /// Every page and every list reads its Mods again.
    pub(crate) fn everything_changed(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        cx.emit(ArknightsEvent::Mods(None));
        self.read_again(None, cx);
    }

    /// Reads the Mods of one character again, or all.
    pub fn read_again(&mut self, character: Option<String>, cx: &mut Context<Self>) {
        self.stale.mods = Some(match (self.stale.mods.take(), character) {
            (Some(Reading::Characters(mut names)), Some(name)) => {
                names.insert(name);
                Reading::Characters(names)
            }
            (None, Some(name)) if self.has_mods => Reading::Characters(BTreeSet::from([name])),
            _ => Reading::All,
        });
        // Changes come in groups; one reading serves them all.
        self.waiting = Some(cx.spawn(async |this, cx| {
            cx.background_executor().timer(Duration::from_millis(140)).await;
            let _ = this.update(cx, |this, cx| this.go_on(cx));
        }));
    }

    fn describe_operators(&mut self, cx: &mut Context<Self>) {
        let characters = self.shared.read(cx).characters().clone();
        let names = &self.book.catalogue.names;
        let operators = characters.iter().filter(|character| stories::is_operator(character));
        self.roster =
            Rc::new(operators.map(|character| (character.name.clone(), roster::describe(character, names))).collect());
    }

    fn next_step(&mut self) -> Option<Step> {
        if !self.active {
            return None;
        }
        if let Some(reading) = self.stale.mods.take() {
            return Some(Step::Mods(reading));
        }
        if std::mem::take(&mut self.stale.directory) {
            return Some(Step::Directory);
        }
        if std::mem::take(&mut self.stale.stories) {
            return Some(Step::Stories);
        }
        std::mem::take(&mut self.stale.game).then_some(Step::Game)
    }

    /// Does what is due, one step after the other. What can be shown early is.
    fn go_on(&mut self, cx: &mut Context<Self>) {
        if self.work.is_none() {
            self.work = Some(cx.spawn(async |this, cx| {
                while let Ok(Some(step)) = this.update(cx, |this, _| this.next_step()) {
                    Self::carry_out(&this, step, cx).await;
                }
                let _ = this.update(cx, |this, _| this.work = None);
            }));
        }
    }

    async fn carry_out(this: &WeakEntity<Self>, step: Step, cx: &mut AsyncApp) {
        match step {
            Step::Mods(reading) => {
                let single = match &reading {
                    Reading::Characters(names) if names.len() == 1 => names.first().cloned(),
                    _ => None,
                };
                let wanted = single.clone();
                let kept = matches!(reading, Reading::Kept);
                let found = task::attempt(move || {
                    arknights_library(match &wanted {
                        Some(name) => LibraryRead::Character(name),
                        None if kept => LibraryRead::Quick,
                        None => LibraryRead::Verified,
                    })
                })
                .await;
                let _ = this.update(cx, |this, cx| match found {
                    Ok(found) => {
                        this.error = None;
                        if this.story_version.as_ref().is_some_and(|version| *version != found.story_version)
                            && single.is_some()
                        {
                            // The references of the other Mods are to the scripts of the former version.
                            this.stale.mods = Some(Reading::All);
                            return;
                        }
                        if found.scan.provisional {
                            this.stale.mods.get_or_insert(Reading::All);
                        }
                        this.receive_mods(found.mods, single, found.story_version, found.catalogue, cx);
                    }
                    Err(error) => {
                        log::warn!("the Arknights library was not read: {error:#}");
                        this.error = Some(error.to_string().into());
                        cx.notify();
                    }
                });
            }
            Step::Directory => {
                let Ok(inputs) = this.update(cx, |this, cx| {
                    let operators = stories::operator_names(this.shared.read(cx).characters());
                    (this.mods.clone(), this.book.clone(), this.game_items.clone(), operators)
                }) else {
                    return;
                };
                let (mods, book, game, operators) = inputs;
                let made = task::attempt(move || {
                    let stories = stories::group(&book, &mods, &operators);
                    let (names, refs) = (&book.catalogue.names, &book.catalogue.refs);
                    let items = items::with_mods(&game, &mods, names, refs);
                    Ok(Directory { mods, operators, stories, items, book: book.clone() })
                })
                .await;
                let _ = this.update(cx, |this, cx| {
                    match made {
                        Ok(made) => this.directory = Rc::new(made),
                        Err(error) => this.error = Some(error.to_string().into()),
                    }
                    cx.emit(ArknightsEvent::Changed);
                    cx.notify();
                });
            }
            Step::Stories => {
                let book = task::attempt(|| Ok(StoryBook::new(arknights_stories()))).await;
                let _ = this.update(cx, |this, cx| {
                    if let Ok(book) = book {
                        this.receive_book(Arc::new(book), cx);
                    }
                    this.stories_ready = true;
                    this.stale.directory = true;
                });
            }
            Step::Game => {
                let Ok(book) = this.update(cx, |this, _| this.book.clone()) else { return };
                let items = task::attempt(move || {
                    let bundles = arknights_game_bundles("");
                    Ok(items::from_game(&bundles, &book.catalogue.names, &book.catalogue.refs))
                })
                .await;
                let _ = this.update(cx, |this, _| {
                    this.game_items = Arc::new(items.unwrap_or_default());
                    this.game_ready = true;
                    this.stale.directory = true;
                });
            }
        }
    }

    fn receive_mods(
        &mut self,
        found: Vec<LibraryMod>,
        single: Option<String>,
        version: String,
        catalogue: Option<Arc<StoryCatalogue>>,
        cx: &mut Context<Self>,
    ) {
        let kept = self.mods.iter().filter(|entry| single.as_ref().is_some_and(|name| entry.character_name != *name));
        let mods: Vec<_> = kept.cloned().chain(found.into_iter().map(Arc::new)).collect();
        if !self.has_mods || self.mods != mods {
            self.mods = mods;
            self.has_mods = true;
            self.stale.directory = true;
        }
        if self.story_version.as_ref() != Some(&version) {
            self.story_version = Some(version);
            self.stories_ready = catalogue.is_some();
            self.game_ready = false;
            self.stale.stories = catalogue.is_none();
            self.stale.game = true;
            self.stale.directory = true;
            if let Some(catalogue) = catalogue {
                self.receive_book(Arc::new(StoryBook::new(catalogue)), cx);
            }
        }
    }

    fn receive_book(&mut self, book: Arc<StoryBook>, cx: &mut Context<Self>) {
        self.book = book;
        self.stale.game = true;
        self.describe_operators(cx);
    }

    /// The characters, their counts and what is pinned.
    pub fn shared(&self) -> &Entity<Library> {
        &self.shared
    }
    pub fn directory(&self) -> &Rc<Directory> {
        &self.directory
    }
    pub fn operator(&self, character: &str) -> Option<&Operator> {
        self.roster.get(character)
    }
    /// The Mods were read at least once.
    pub fn has_mods(&self) -> bool {
        self.has_mods
    }
    /// The game's stories and names were read, or cannot be.
    pub fn has_stories(&self) -> bool {
        self.stories_ready
    }
    /// The game's list of bundles was read, or cannot be.
    pub fn has_game(&self) -> bool {
        self.game_ready
    }
    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The choice of high resolution, nothing until it was read.
    pub fn quality(&self) -> Option<&Rc<Quality>> {
        self.quality.as_ref()
    }

    /// Reads the choice, after changing it when asked to.
    pub fn read_quality(
        &mut self,
        change: Option<(Option<String>, QualityChange)>,
        cx: &mut Context<Self>,
    ) -> Task<qaqr_core::error::Result<()>> {
        let (character_name, change) = change.map_or((None, None), |(character, change)| (character, Some(change)));
        cx.spawn(async move |this, cx| {
            let request = QualityRequest { character_name, change };
            let state = task::attempt(move || arknights_quality(&request)).await?;
            this.update(cx, |this, cx| {
                if this.quality.as_deref() != Some(&state.quality) {
                    this.quality = Some(Rc::new(state.quality));
                    this.revision += 1;
                    cx.emit(ArknightsEvent::Quality);
                    cx.notify();
                }
            })
        })
    }
}
