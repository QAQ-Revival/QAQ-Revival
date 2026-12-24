//! The Mods of a character and what can be done to them, without drawing.

mod editing;
mod loading;
mod sections;
mod switching;

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    rc::Rc,
};

use qaqr_core::{
    api::{
        appearance::AppearanceSection,
        mods::{Mod, ShownPreview},
        presets::IniBackup,
    },
    characters::directories::{LoaderCounts, ModCounts},
    view::{
        collections::{self, Card, Collection, CollectionChoices, CollectionView},
        loaders::{self, LoaderFilter},
        names,
        mod_list::{self, ModFilter, ModOrder, ModPagePreferences, ModSort, SectionCounts},
        overlap::{self, ExclusiveMode, LoaderConflict},
        switches::{SwitchState, Switches},
    },
};
use qaqr_ui::{collection::ScrollPlace, prelude::*};

use crate::mods::say;

pub use sections::SectionEdit;

/// Which Mods to show.
#[derive(Clone, Debug)]
pub struct ModsTarget {
    pub character: SharedString,
    /// The Mod to select.
    pub game_mod: Option<SharedString>,
    pub loaders: LoaderFilter,
}

#[derive(Clone, Debug)]
pub enum CharacterModsEvent {
    /// The user chose another loader here.
    LoadersChanged(LoaderFilter),
    /// What the character has now, after every read and every switch.
    Counts(ModCounts, Vec<LoaderCounts>),
    /// Another Mod is selected, or none.
    Selected,
    /// Scroll to this Mod: it was asked for, renamed or pinned.
    Reveal(SharedString),
    /// Other Mods are listed than before: another outfit or loader.
    ListChanged,
    /// The keys or pictures of a Mod have to be read again.
    DetailsChanged(SharedString),
    /// A Mod shows another of its pictures.
    PreviewShown(SharedString, ShownPreview),
    /// The user wants to give a Mod to another character. A dialog of the page asks for it.
    MoveRequested(SharedString),
    /// The search was lifted; its field has to be emptied.
    QueryCleared,
    /// The list is there for the first time.
    Loaded,
}

/// What is known of the backups of a Mod's scripts.
#[derive(Clone, Debug)]
pub enum Backups {
    Reading,
    Read(Rc<Vec<IniBackup>>),
    Failed(SharedString),
}

/// What is remembered of a character's page until the program ends, by game and character.
#[derive(Default)]
struct Visits(HashMap<(SharedString, SharedString), Visit>);

#[derive(Clone, Debug, Default)]
struct Visit {
    selected: Option<SharedString>,
    place: ScrollPlace,
}

impl Global for Visits {}

/// The outfit, the versions or the way of enabling were chosen in one window. Others that show the
/// same character follow.
#[derive(Default)]
struct LastChoice {
    of: Option<(SharedString, SharedString)>,
    by: Option<EntityId>,
}

impl Global for LastChoice {}

/// The Mods of one character. Make a new one for another character.
///
/// It reads the list, follows every change made elsewhere, keeps what the user filters, selects
/// and sorts by, and carries out what is done to the Mods. A switch shows at once and goes back
/// when it is refused.
pub struct CharacterMods {
    game_id: SharedString,
    character: SharedString,
    overlay: bool,
    loaders: LoaderFilter,

    mods: Vec<Mod>,
    sections: Vec<AppearanceSection>,
    aliases: Vec<String>,
    /// What a title may begin with to name the character.
    character_keys: Vec<String>,
    /// The listed Mods belong to more than one loader.
    mixed_loaders: bool,
    covers_deferred: bool,
    /// Raised when a picture that was not read with the list changes.
    cover_revision: u64,

    switches: Switches,
    order: ModOrder,
    choices: CollectionChoices,
    preferences: ModPagePreferences,
    sort: ModSort,
    section: SharedString,
    query: SharedString,
    tag_filter: BTreeSet<String>,
    front: Vec<String>,

    /// The collections of the listed Mods; their versions share a card only when the user wants it.
    grouped: CollectionView,
    cards: Vec<Card>,
    section_counts: Vec<SectionCounts>,
    counts: (ModCounts, Vec<LoaderCounts>),
    tags: Rc<Vec<(String, String)>>,
    loader_conflicts: Vec<LoaderConflict>,

    selected: Option<SharedString>,
    /// Several Mods are being chosen, by name.
    choosing: bool,
    chosen: Selection<SharedString>,
    backups: Option<(SharedString, Backups)>,
    /// To be selected and shown once it is in the list.
    wanted: Option<SharedString>,
    /// The Mod [`Self::reveal_next_enabled`] showed last.
    last_enabled: Option<SharedString>,

    loaded: bool,
    error: Option<SharedString>,
    reading: bool,
    read_again: bool,
    confirming: bool,
    section_busy: bool,
    _listeners: Vec<Task<()>>,
    _choices: Subscription,
    _session: Subscription,
}

impl EventEmitter<CharacterModsEvent> for CharacterMods {}

const OVERLAY_COLLECTIONS: &str = "qaqm.overlay.collectionsEnabled";

impl CharacterMods {
    /// `overlay` is true in the in-game window.
    pub fn new(target: ModsTarget, overlay: bool, cx: &mut Context<Self>) -> Self {
        cx.default_global::<LastChoice>();
        let session = cx.session();
        let game_id: SharedString = session.read(cx).game_id().unwrap_or_default().to_owned().into();
        let mut preferences = ModPagePreferences::load(&game_id, &target.character);
        if overlay {
            preferences.collections = qaqr_core::prefs::flag(OVERLAY_COLLECTIONS, true);
        }
        let mut this = Self {
            choices: CollectionChoices::load(&game_id, &target.character),
            section: mod_list::load_section(&game_id, &target.character).into(),
            preferences,
            sort: ModSort::load(),
            game_id,
            character: target.character,
            overlay,
            loaders: target.loaders,
            mods: Vec::new(),
            sections: Vec::new(),
            aliases: Vec::new(),
            character_keys: Vec::new(),
            mixed_loaders: false,
            covers_deferred: false,
            cover_revision: 0,
            switches: Switches::default(),
            order: ModOrder::default(),
            query: SharedString::default(),
            tag_filter: BTreeSet::new(),
            front: Vec::new(),
            grouped: CollectionView::default(),
            cards: Vec::new(),
            section_counts: Vec::new(),
            counts: Default::default(),
            tags: Rc::default(),
            loader_conflicts: Vec::new(),
            selected: None,
            choosing: false,
            chosen: Selection::default(),
            backups: None,
            wanted: target.game_mod,
            last_enabled: None,
            loaded: false,
            error: None,
            reading: false,
            read_again: false,
            confirming: false,
            section_busy: false,
            _listeners: Self::listen(cx),
            _choices: cx.observe_global::<LastChoice>(Self::follow_choice),
            _session: cx.subscribe(&session, |this, session, event, cx| {
                if matches!(event, SessionEvent::GamesChanged)
                    && let Some(game) = session.read(cx).game().filter(|game| *game.id == *this.game_id)
                {
                    this.set_loaders(LoaderFilter::load(game), cx);
                }
            }),
        };
        this.sections = loading::with_base_section(Vec::new());
        this.reload(cx);
        this
    }

    // What a page draws.

    pub fn game_id(&self) -> &SharedString {
        &self.game_id
    }

    pub fn character(&self) -> &SharedString {
        &self.character
    }

    pub fn is_overlay(&self) -> bool {
        self.overlay
    }

    pub fn mods(&self) -> &[Mod] {
        &self.mods
    }

    pub fn get(&self, name: &str) -> Option<&Mod> {
        self.mods.iter().find(|item| item.name == name)
    }

    /// The Mods to list, filtered and in order. A card may stand for several versions.
    pub fn cards(&self) -> &[Card] {
        &self.cards
    }

    /// The Mod of a card and the versions it stands for.
    pub fn card(&self, card: usize) -> Option<(&Mod, Option<&Collection>)> {
        let card = self.cards.get(card)?;
        Some((self.mods.get(card.index)?, card.collection.and_then(|index| self.grouped.collections.get(index))))
    }

    /// The title of a Mod as the lists of its character show it, without the character's name.
    pub fn short_title(&self, item: &Mod) -> SharedString {
        names::without_character(&item.display_name, &self.character_keys).to_owned().into()
    }

    /// The titles of the Mods this one conflicts with.
    pub fn overlapped(&self, item: &Mod) -> String {
        let names = item.conflicts.iter().flat_map(|conflict| &conflict.mods).filter(|name| **name != item.name);
        let titles: BTreeSet<_> =
            names.map(|name| self.get(name).map_or_else(|| name.clone().into(), |item| self.short_title(item))).collect();
        titles.iter().map(SharedString::as_str).collect::<Vec<_>>().join(&t!("common.listSeparator"))
    }

    /// Whether the loader of a listed Mod says something: they have different ones.
    pub fn has_mixed_loaders(&self) -> bool {
        self.mixed_loaders
    }

    /// The card a Mod is on, also when it shows another version.
    pub fn position(&self, name: &str) -> Option<usize> {
        let index = self.mods.iter().position(|item| item.name == name)?;
        let holds = |card: &Card| {
            card.index == index
                || card
                    .collection
                    .and_then(|collection| self.grouped.collections.get(collection))
                    .is_some_and(|collection| collection.variants.iter().any(|variant| variant.index == index))
        };
        self.cards.iter().position(holds)
    }

    /// The versions of a Mod, whether or not versions share a card.
    pub fn collection_of(&self, name: &str) -> Option<&Collection> {
        self.grouped.of(self.mods.iter().position(|item| item.name == name)?)
    }

    pub fn sections(&self) -> &[AppearanceSection] {
        &self.sections
    }

    /// In the order of [`Self::sections`].
    pub fn section_counts(&self) -> &[SectionCounts] {
        &self.section_counts
    }

    /// The id of the open outfit.
    pub fn section(&self) -> &SharedString {
        &self.section
    }

    pub fn open_section_definition(&self) -> Option<&AppearanceSection> {
        self.sections.iter().find(|section| *section.section_id == *self.section)
    }

    /// A section is being saved, deleted or given a Mod.
    pub fn is_section_busy(&self) -> bool {
        self.section_busy
    }

    pub fn state(&self, item: &Mod) -> SwitchState {
        self.switches.state(item, &self.loaders)
    }

    /// All Mods of the character, and those of each loader. Mods of a loader that is off count.
    pub fn counts(&self) -> &(ModCounts, Vec<LoaderCounts>) {
        &self.counts
    }

    pub fn loaders(&self) -> &LoaderFilter {
        &self.loaders
    }

    pub fn tags(&self) -> &Rc<Vec<(String, String)>> {
        &self.tags
    }

    /// The tags to filter by, in lower case.
    pub fn tag_filter(&self) -> &BTreeSet<String> {
        &self.tag_filter
    }

    pub fn query(&self) -> &SharedString {
        &self.query
    }

    /// Something besides the outfit hides Mods.
    pub fn is_filtered(&self) -> bool {
        self.filter().is_active()
    }

    pub fn sort(&self) -> ModSort {
        self.sort
    }

    pub fn exclusive(&self) -> ExclusiveMode {
        self.preferences.exclusive
    }

    /// Versions of one Mod share a card.
    pub fn shows_collections(&self) -> bool {
        self.preferences.collections
    }

    pub fn selected(&self) -> Option<&Mod> {
        self.get(self.selected.as_deref()?)
    }

    /// True while a click adds a Mod to the chosen ones or takes it away.
    pub fn is_choosing(&self) -> bool {
        self.choosing
    }

    pub fn chosen(&self) -> &Selection<SharedString> {
        &self.chosen
    }

    /// The chosen Mods as they are listed.
    pub fn chosen_in_order(&self) -> Vec<SharedString> {
        self.names().filter(|name| self.chosen.contains(name)).collect()
    }

    fn names(&self) -> impl Iterator<Item = SharedString> {
        (0..self.cards.len()).filter_map(|card| self.card(card)).map(|(item, _)| item.name.clone().into())
    }

    /// False until the list was read once.
    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    pub fn is_reading(&self) -> bool {
        self.reading
    }

    /// Why the list could not be read.
    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    /// Mods that wait for [`Self::confirm_conflicts`].
    pub fn pending_count(&self) -> usize {
        self.mods.iter().filter(|item| item.pending_enabled).count()
    }

    pub fn is_confirming(&self) -> bool {
        self.confirming
    }

    /// Outfits that Mods of several loaders change at once.
    pub fn loader_conflicts(&self) -> &[LoaderConflict] {
        &self.loader_conflicts
    }

    /// False when it is known that a Mod has no picture.
    pub fn has_cover(&self, item: &Mod) -> bool {
        self.covers_deferred || item.preview.is_some()
    }

    /// The picture of a Mod, nothing when it has none. Lists of many Mods read it only now.
    pub fn cover(&self, item: &Mod) -> Option<Picture> {
        if let Some(image) = &item.preview {
            return Some(Picture::source(image));
        }
        if !self.covers_deferred {
            return None;
        }
        let (character, name) = (self.character.to_string(), item.name.clone());
        let key = ("mod-cover", self.game_id.clone(), character.clone(), name.clone(), item.added_at, self.cover_revision);
        Some(Picture::loaded(key, move || {
            let cover = qaqr_core::api::mods::mod_cover(&character, &name)?;
            cover.ok_or_else(|| anyhow::anyhow!("{name} has no picture"))?.load()
        }))
    }

    // What the user filters and selects by.

    fn filter(&self) -> ModFilter<'_> {
        ModFilter {
            sections: &self.sections,
            section: &self.section,
            loaders: &self.loaders,
            query: &self.query,
            tags: &self.tag_filter,
        }
    }

    /// Finds the listed Mods and their order again.
    fn arrange(&mut self) {
        let order = self.order.arrange(&self.mods, &self.filter(), self.sort);
        self.grouped = collections::collect(&self.mods, &order, &self.character, &self.aliases, &self.choices);
        self.cards = if self.preferences.collections {
            self.grouped.cards.clone()
        } else {
            order.into_iter().map(|index| Card { index, collection: None }).collect()
        };
        if !self.front.is_empty() {
            let place = |card: &Card| {
                let name = &self.mods[card.index].name;
                self.front.iter().position(|front| front == name).unwrap_or(usize::MAX)
            };
            self.cards.sort_by_key(place);
        }
        let mut loaders = self.cards.iter().map(|card| &self.mods[card.index].loader);
        let first = loaders.next();
        self.mixed_loaders = loaders.any(|loader| Some(loader) != first);
        self.count();
    }

    /// Counts again after a switch, which changes no order.
    fn count(&mut self) {
        let switches = &self.switches;
        let on = |item: &Mod| switches.wanted(&item.name).unwrap_or(item.enabled);
        self.section_counts = mod_list::section_counts(&self.mods, &self.sections, &self.loaders, on);
        let marks = self.mods.iter().map(|item| (item.loader.as_deref().unwrap_or_default(), on(item)));
        self.counts = loaders::count_mods(marks);
        self.loader_conflicts = overlap::loader_conflicts(&self.mods, &self.loaders.loaders);
    }

    fn emit_counts(&self, cx: &mut Context<Self>) {
        cx.emit(CharacterModsEvent::Counts(self.counts.0, self.counts.1.clone()));
    }

    fn set_selected(&mut self, name: Option<SharedString>, cx: &mut Context<Self>) {
        if self.selected == name {
            return;
        }
        self.selected = name;
        if self.selected.is_some() && !self.overlay {
            let key = self.key();
            cx.default_global::<Visits>().0.entry(key).or_default().selected = self.selected.clone();
        }
        cx.emit(CharacterModsEvent::Selected);
        cx.notify();
    }

    /// Selects a Mod, or none. With versions on one card it shows this one from now on.
    pub fn select(&mut self, name: Option<SharedString>, cx: &mut Context<Self>) {
        if let Some(name) = &name
            && let Some(card) = self.position(name)
            && let Some((shown, Some(collection))) = self.card(card)
            && shown.name != **name
        {
            let identity = collection.identity.clone();
            self.choices.show(&identity, name);
            self.arrange();
        }
        self.set_selected(name, cx);
    }

    /// Keeps the selection when it is still listed, otherwise takes the first Mod.
    fn reselect(&mut self, cx: &mut Context<Self>) {
        let kept = self.selected.clone().filter(|name| self.position(name).is_some());
        let visited = || self.visit(cx).selected.filter(|name| self.position(name).is_some());
        let first = || (!self.overlay).then(|| self.card(0).map(|card| card.0.name.clone().into())).flatten();
        let next = kept.or_else(visited).or_else(first);
        self.set_selected(next, cx);
    }

    fn key(&self) -> (SharedString, SharedString) {
        (self.game_id.clone(), self.character.clone())
    }

    fn visit(&self, cx: &App) -> Visit {
        cx.try_global::<Visits>().and_then(|visits| visits.0.get(&self.key()).cloned()).unwrap_or_default()
    }

    /// Where the list stood when the character was left.
    pub fn last_place(&self, cx: &App) -> ScrollPlace {
        self.visit(cx).place
    }

    pub fn remember_place(&self, place: ScrollPlace, cx: &mut App) {
        cx.default_global::<Visits>().0.entry(self.key()).or_default().place = place;
    }

    /// Tells other windows with this character that something was chosen and stored.
    fn tell_choice(&self, cx: &mut Context<Self>) {
        cx.set_global(LastChoice { of: Some(self.key()), by: Some(cx.entity_id()) });
    }

    fn follow_choice(&mut self, cx: &mut Context<Self>) {
        let last = cx.global::<LastChoice>();
        if last.by == Some(cx.entity_id()) || last.of != Some(self.key()) {
            return;
        }
        let preferences = ModPagePreferences::load(&self.game_id, &self.character);
        self.preferences.exclusive = preferences.exclusive;
        self.choices = CollectionChoices::load(&self.game_id, &self.character);
        let section = mod_list::load_section(&self.game_id, &self.character);
        if self.sections.iter().any(|known| known.section_id == section) && *self.section != *section {
            self.section = section.into();
            return self.list_others(cx);
        }
        self.arrange();
        cx.notify();
    }

    /// Selects a version of a Mod and lets its card show it from now on, also next time.
    pub fn choose_version(&mut self, identity: &str, name: &str, cx: &mut Context<Self>) {
        self.choices.choose(&self.game_id, &self.character, identity, name);
        self.tell_choice(cx);
        self.arrange();
        self.set_selected(Some(name.to_owned().into()), cx);
        cx.emit(CharacterModsEvent::Reveal(name.to_owned().into()));
        cx.notify();
    }

    /// Selects a Mod and scrolls to it, wherever in the character it is. Filters that hide it are
    /// cleared.
    pub fn show(&mut self, name: SharedString, cx: &mut Context<Self>) {
        let Some(item) = self.get(&name) else {
            self.wanted = Some(name);
            return self.reload(cx);
        };
        let section = mod_list::section_of(item, &self.sections).to_owned();
        let loader = item.loader.clone().unwrap_or_default();
        self.wanted = None;
        if !self.loaders.matches(&loader) {
            self.loaders.select(&self.game_id, "");
            cx.emit(CharacterModsEvent::LoadersChanged(self.loaders.clone()));
        }
        if *self.section != *section {
            self.section = section.into();
            mod_list::save_section(&self.game_id, &self.character, &self.section);
        }
        self.arrange();
        if self.position(&name).is_none() {
            self.query = SharedString::default();
            cx.emit(CharacterModsEvent::QueryCleared);
            self.tag_filter.clear();
            self.arrange();
        }
        self.stop_choosing();
        self.select(Some(name.clone()), cx);
        cx.emit(CharacterModsEvent::Reveal(name));
        cx.notify();
    }

    /// Goes to the next enabled Mod of the list, from the last one back to the first.
    pub fn reveal_next_enabled(&mut self, cx: &mut Context<Self>) {
        let enabled: Vec<SharedString> = (0..self.cards.len())
            .filter_map(|card| self.card(card))
            .filter(|(item, _)| self.state(item).on)
            .map(|(item, _)| item.name.clone().into())
            .collect();
        let last = self.last_enabled.as_ref().and_then(|last| enabled.iter().position(|name| name == last));
        let next = last.map_or(0, |last| (last + 1) % enabled.len().max(1));
        let Some(name) = enabled.get(next).cloned() else {
            return say::info(t!("mods.library.noEnabledMods"), cx);
        };
        self.last_enabled = Some(name.clone());
        self.select(Some(name.clone()), cx);
        cx.emit(CharacterModsEvent::Reveal(name));
    }

    pub fn open_section(&mut self, id: &str, cx: &mut Context<Self>) {
        if *self.section == *id {
            return;
        }
        self.section = id.to_owned().into();
        mod_list::save_section(&self.game_id, &self.character, id);
        self.tell_choice(cx);
        self.list_others(cx);
    }

    fn list_others(&mut self, cx: &mut Context<Self>) {
        self.stop_choosing();
        self.last_enabled = None;
        self.arrange();
        self.reselect(cx);
        cx.emit(CharacterModsEvent::ListChanged);
        cx.notify();
    }

    /// Shows the Mods of one loader, of all for an empty id, and remembers it for the game.
    pub fn choose_loader(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.loaders.filter == id {
            return;
        }
        self.loaders.select(&self.game_id, id);
        cx.emit(CharacterModsEvent::LoadersChanged(self.loaders.clone()));
        self.list_others(cx);
    }

    /// Follows a choice made elsewhere, or loaders that were switched. Emits no `LoadersChanged`.
    pub fn set_loaders(&mut self, loaders: LoaderFilter, cx: &mut Context<Self>) {
        if self.loaders != loaders {
            let other_filter = self.loaders.filter != loaders.filter;
            self.loaders = loaders;
            if other_filter {
                self.list_others(cx);
            } else {
                self.arrange();
                cx.notify();
            }
        }
    }

    pub fn set_query(&mut self, query: impl Into<SharedString>, cx: &mut Context<Self>) {
        let query = query.into();
        if self.query != query {
            self.query = query;
            self.arrange();
            cx.notify();
        }
    }

    /// Filters by a tag, or no longer.
    pub fn toggle_tag(&mut self, tag: &str, cx: &mut Context<Self>) {
        let tag = tag.trim().to_lowercase();
        if !tag.is_empty() && !self.tag_filter.remove(&tag) {
            self.tag_filter.insert(tag);
        }
        self.arrange();
        cx.notify();
    }

    pub fn clear_tags(&mut self, cx: &mut Context<Self>) {
        self.tag_filter.clear();
        self.arrange();
        cx.notify();
    }

    /// Lifts everything but the outfit that hides Mods.
    pub fn clear_filters(&mut self, cx: &mut Context<Self>) {
        self.query = SharedString::default();
        cx.emit(CharacterModsEvent::QueryCleared);
        self.tag_filter.clear();
        if self.loaders.filter.is_empty() {
            self.arrange();
            cx.notify();
        } else {
            self.choose_loader("", cx);
        }
    }

    pub fn set_sort(&mut self, sort: ModSort, cx: &mut Context<Self>) {
        self.sort = sort;
        sort.save();
        self.arrange();
        cx.notify();
    }

    /// Moves the Mods that are enabled now to the front of the open outfit.
    pub fn prioritize_enabled(&mut self, cx: &mut Context<Self>) {
        let mut order = std::mem::take(&mut self.order);
        order.prioritize_enabled(&self.mods, &self.filter());
        self.order = order;
        self.arrange();
        cx.notify();
    }

    /// Lists these Mods before all others, pinned ones too.
    pub fn set_front(&mut self, names: Vec<String>, cx: &mut Context<Self>) {
        if self.front != names {
            self.front = names;
            self.arrange();
            cx.notify();
        }
    }

    pub fn set_exclusive(&mut self, mode: ExclusiveMode, cx: &mut Context<Self>) {
        self.preferences.exclusive = mode;
        self.save_preferences();
        self.tell_choice(cx);
        match mode {
            ExclusiveMode::Off => {}
            ExclusiveMode::Character => say::success(t!("mods.library.singleSelectEnabled"), cx),
            ExclusiveMode::Part => say::success(t!("mods.library.partSelectEnabled"), cx),
        }
        cx.notify();
    }

    pub fn set_collections(&mut self, on: bool, cx: &mut Context<Self>) {
        self.preferences.collections = on;
        if self.overlay {
            qaqr_core::prefs::set_flag(OVERLAY_COLLECTIONS, on);
        } else {
            self.save_preferences();
        }
        self.arrange();
        cx.notify();
    }

    fn save_preferences(&self) {
        let mut preferences = self.preferences;
        if self.overlay {
            // The window keeps its own choice of collections; the page's stays as it is.
            preferences.collections = ModPagePreferences::load(&self.game_id, &self.character).collections;
        }
        preferences.save(&self.game_id, &self.character);
    }

    // Several Mods at once.

    pub fn start_choosing(&mut self, cx: &mut Context<Self>) {
        self.choosing = true;
        cx.notify();
    }

    /// Adds a Mod to the chosen ones or takes it away; with Shift everything from the last one to
    /// it. The first choice begins with the Mod that is selected.
    pub fn choose(&mut self, name: SharedString, modifiers: Modifiers, cx: &mut Context<Self>) {
        if !self.choosing {
            self.choosing = true;
            if let Some(selected) = self.selected.clone().filter(|selected| *selected != name) {
                self.chosen.toggle(selected);
            }
        }
        if modifiers.shift {
            let order: Vec<_> = self.names().collect();
            self.chosen.pick(name, modifiers, order);
        } else {
            self.chosen.toggle(name);
        }
        cx.notify();
    }

    pub fn choose_all(&mut self, cx: &mut Context<Self>) {
        let names: HashSet<_> = self.names().collect();
        self.choosing = true;
        self.chosen.choose_all(names);
        cx.notify();
    }

    /// Ends choosing.
    pub fn choose_none(&mut self, cx: &mut Context<Self>) {
        self.stop_choosing();
        cx.notify();
    }

    fn stop_choosing(&mut self) {
        self.choosing = false;
        self.chosen.clear();
    }

    pub fn request_move(&mut self, name: &str, cx: &mut Context<Self>) {
        cx.emit(CharacterModsEvent::MoveRequested(name.to_owned().into()));
    }
}
