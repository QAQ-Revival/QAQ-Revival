//! The course of one import, from the chosen files to the result. The sheet draws it; the flow goes
//! on when the sheet is put aside.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    rc::Rc,
};

use gpui_kit::{Context, EventEmitter, SharedString, Task};
use qaqr_core::{
    api::imports::{
        self, ALL_CHARACTERS, CharacterTerms, INSTALL_PROGRESS, ImportItem, ImportMode, ImportRequest, ImportResult, Installation,
        ManagedInstallRequest, OTHER_CHARACTER, PREPARE_PROGRESS, PasswordQuestion, Preparation, PrepareProgress, PrepareStatus,
        PreparedStatus, ReviewItem, SelectFilesOptions,
    },
    characters::skins::{AppearanceSection, BASE_APPEARANCE_SECTION_ID, section_definitions},
    error::{Result, anyhow, is_canceled},
    support::events::EventStream,
    t,
    task::{self, CancelToken},
    view::character_list::CharacterPreferences,
};

use super::ImportTarget;
use crate::library::LibraryExt as _;

/// Where the import is. Each asks the user one thing at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Where the Mods come from.
    Source,
    /// Looking into the chosen files.
    Scanning,
    /// Which of the found things to import, and how a folder is meant.
    Choose,
    /// Unpacking and recognising.
    Preparing,
    Passwords,
    /// Under which name and character each Mod is filed.
    Confirm,
    Installing,
    Done,
}

impl Phase {
    /// Work is going on that must not be interrupted.
    pub fn is_busy(self) -> bool {
        matches!(self, Phase::Scanning | Phase::Preparing | Phase::Installing)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowEvent {
    PhaseChanged,
}

/// A row of the last question.
#[derive(Clone, Debug, Default)]
pub struct Row {
    pub item: ReviewItem,
    /// The outfit the user picked. Without one the Mod's name decides.
    pub section: Option<Section>,
    /// The name it gets because its character has a Mod of that name already.
    pub(super) free_name: Option<SharedString>,
    /// What the row needed when it appeared: 0 a character, 1 nothing, 2 it cannot be imported.
    pub(super) group: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub id: String,
    pub name: SharedString,
}

impl Section {
    fn of(section: &AppearanceSection) -> Self {
        let names = [&section.name_zh, &section.name, &section.name_en];
        let name = names.into_iter().find(|name| !name.is_empty()).cloned();
        Self { id: section.section_id.clone(), name: name.unwrap_or_else(|| t!("mods.sections.unnamed")).into() }
    }
}

impl Row {
    pub fn is_ready(&self) -> bool {
        self.item.prepared.status == PreparedStatus::Ready
    }
    pub fn is_managed(&self) -> bool {
        self.item.prepared.managed.is_some()
    }
    /// What the core is asked to install.
    fn request(&self) -> ImportRequest {
        let mut request = self.item.request();
        if self.has_character() {
            request.appearance_section_id = self.section.as_ref().map(|section| section.id.clone());
        }
        request
    }
    /// Has a character of its own, unlike a pack or a component.
    pub fn has_character(&self) -> bool {
        !self.is_managed() && self.item.mode != ImportMode::Integrated
    }
    pub fn is_unmatched(&self) -> bool {
        let name = self.item.character_name.trim();
        self.has_character() && (name.is_empty() || name == OTHER_CHARACTER)
    }
}

/// What became of one source.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub name: SharedString,
    pub character: SharedString,
    pub error: Option<SharedString>,
    pub result: Option<Rc<ImportResult>>,
}

#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub current: SharedString,
}

pub struct ImportFlow {
    pub(super) target: ImportTarget,
    pub(super) phase: Phase,
    pub(super) items: Vec<ImportItem>,
    /// The folder or the files that were chosen, for the head of the list.
    pub(super) origin: SharedString,
    pub(super) steps: Vec<PrepareProgress>,
    pub(super) questions: Vec<PasswordQuestion>,
    pub(super) ready: usize,
    pub(super) rows: Vec<Row>,
    pub(super) progress: Progress,
    pub(super) outcomes: Vec<Outcome>,
    /// Shown above the question it belongs to.
    pub(super) error: Option<SharedString>,
    /// All rows go to one character. Otherwise each has its own.
    pub(super) together: bool,
    checking: Option<Task<()>>,
    /// The outfits of the characters in the rows. A character with only one look has an empty list.
    pub(super) sections: HashMap<String, Rc<Vec<Section>>>,
    game_id: String,
    preparation: Option<Preparation>,
    /// Stops the work that is going on.
    stop: Option<CancelToken>,
    work: Option<Task<()>>,
    listening: Option<Task<()>>,
}

impl EventEmitter<FlowEvent> for ImportFlow {}

impl ImportFlow {
    pub(super) fn new(target: ImportTarget, cx: &mut Context<Self>) -> Self {
        let game_id = cx.library().read(cx).game_id().to_owned();
        Self {
            together: target.character.is_some(),
            checking: None,
            target,
            phase: Phase::Source,
            items: Vec::new(),
            origin: SharedString::default(),
            steps: Vec::new(),
            questions: Vec::new(),
            ready: 0,
            rows: Vec::new(),
            progress: Progress::default(),
            outcomes: Vec::new(),
            error: None,
            sections: HashMap::new(),
            game_id,
            preparation: None,
            stop: None,
            work: None,
            listening: None,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn game_id(&self) -> &str {
        &self.game_id
    }

    fn enter(&mut self, phase: Phase, cx: &mut Context<Self>) {
        if self.phase != phase {
            self.phase = phase;
            cx.emit(FlowEvent::PhaseChanged);
        }
        cx.notify();
    }

    fn fail(&mut self, phase: Phase, error: &qaqr_core::error::Error, cx: &mut Context<Self>) {
        self.error = Some(format!("{error:#}").into());
        self.enter(phase, cx);
    }

    /// Does blocking work and hands its result back.
    fn work<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, Result<T>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.work = Some(cx.spawn(async move |flow, cx| {
            let result = task::attempt(work).await;
            let _ = flow.update(cx, |flow, cx| done(flow, result, cx));
        }));
    }

    fn listen<T: Clone + Send + 'static>(
        &mut self,
        mut events: EventStream<T>,
        receive: impl Fn(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.listening = Some(cx.spawn(async move |flow, cx| {
            while let Some(event) = events.next().await {
                if flow.update(cx, |flow, cx| receive(flow, event, cx)).is_err() {
                    break;
                }
            }
        }));
    }

    // Choosing.

    pub fn pick_folder(&mut self, cx: &mut Context<Self>) {
        self.scan_with(
            || Ok(imports::batch_scan_folder()?.map(|scan| (scan.folder.display().to_string(), scan.items))),
            cx,
        );
    }

    pub fn pick_files(&mut self, cx: &mut Context<Self>) {
        let options = SelectFilesOptions {
            title: t!("characters.import.title"),
            filter_name: t!("characters.import.fileFilter"),
        };
        self.scan_with(move || Ok(imports::batch_select_files(options)?.map(|items| (String::new(), items))), cx);
    }

    /// Looks into dropped files. More of them can be added until the analysis begins.
    pub fn add_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.scan_with(move || Ok(Some((String::new(), imports::batch_scan_paths(&paths)))), cx);
    }

    fn scan_with(
        &mut self,
        scan: impl FnOnce() -> Result<Option<(String, Vec<ImportItem>)>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let before = self.phase;
        if !matches!(before, Phase::Source | Phase::Choose) {
            return;
        }
        self.error = None;
        self.enter(Phase::Scanning, cx);
        self.work(scan, move |flow, found, cx| flow.scanned(before, found, cx), cx);
    }

    fn scanned(&mut self, before: Phase, found: Result<Option<(String, Vec<ImportItem>)>>, cx: &mut Context<Self>) {
        let found = found.and_then(|found| match found {
            Some((_, items)) if items.is_empty() => Err(anyhow!(t!("characters.import.noSupportedFiles"))),
            found => Ok(found),
        });
        match found {
            Err(error) => self.fail(before, &error, cx),
            // The picker was closed.
            Ok(None) => self.enter(before, cx),
            Ok(Some((origin, items))) => {
                let was_empty = self.items.is_empty();
                self.origin = if was_empty { origin.into() } else { SharedString::default() };
                self.take_items(items);
                if self.has_nothing_to_choose() { self.prepare(cx) } else { self.enter(Phase::Choose, cx) }
            }
        }
    }

    fn take_items(&mut self, items: Vec<ImportItem>) {
        for mut item in items {
            if self.items.iter().any(|known| known.path == item.path) {
                continue;
            }
            if let Some(loader) = &self.target.loader {
                item.loader = loader.to_string();
            }
            item.selected = true;
            self.items.push(item);
        }
        if let (Some(name), [item]) = (&self.target.name, self.items.as_mut_slice()) {
            item.name = name.to_string();
        }
    }

    /// One file that can only be read one way is not a question.
    fn has_nothing_to_choose(&self) -> bool {
        matches!(self.items.as_slice(), [item] if item.plan.is_none() && item.managed.is_none())
    }

    pub fn change_item(&mut self, index: usize, change: impl FnOnce(&mut ImportItem), cx: &mut Context<Self>) {
        if let Some(item) = self.items.get_mut(index) {
            change(item);
            cx.notify();
        }
    }

    pub fn select_all_items(&mut self, selected: bool, cx: &mut Context<Self>) {
        for item in &mut self.items {
            for planned in item.planned() {
                item.set_selected(&planned.path, selected);
            }
        }
        cx.notify();
    }

    // Unpacking.

    pub fn prepare(&mut self, cx: &mut Context<Self>) {
        let items = imports::expand(&self.items);
        if items.is_empty() {
            return;
        }
        self.error = None;
        let pending = |item: &ImportItem| PrepareProgress { name: item.name.clone(), ..Default::default() };
        self.steps = items.iter().map(pending).collect();
        self.listen(PREPARE_PROGRESS.stream(), Self::prepare_progress, cx);
        self.preparation = Some(imports::batch_decrypt_all(items));
        self.run_preparation(cx);
    }

    fn prepare_progress(&mut self, progress: PrepareProgress, cx: &mut Context<Self>) {
        if let Some(step) = self.steps.get_mut(progress.index) {
            let name = if progress.name.is_empty() { std::mem::take(&mut step.name) } else { progress.name.clone() };
            *step = PrepareProgress { name, ..progress };
            cx.notify();
        }
    }

    pub(super) fn prepared_count(&self) -> usize {
        self.steps.iter().filter(|step| !matches!(step.status, PrepareStatus::Pending | PrepareStatus::Running)).count()
    }

    fn run_preparation(&mut self, cx: &mut Context<Self>) {
        let Some(mut preparation) = self.preparation.take() else { return };
        let stop = preparation.cancel_token();
        self.stop = Some(stop.clone());
        self.enter(Phase::Preparing, cx);
        self.work(
            move || {
                let questions = preparation.run();
                stop.check()?;
                Ok((preparation, questions))
            },
            |flow, result, cx| match result {
                Err(error) if is_canceled(&error) => flow.enter(Phase::Choose, cx),
                Err(error) => flow.fail(Phase::Choose, &error, cx),
                Ok((preparation, questions)) if questions.is_empty() => flow.review(preparation, cx),
                Ok((preparation, questions)) => {
                    flow.ready = preparation.ready();
                    flow.preparation = Some(preparation);
                    flow.questions = questions;
                    flow.enter(Phase::Passwords, cx);
                }
            },
            cx,
        );
    }

    /// The passwords by the index of their question. Archives without one are left out.
    pub fn answer(&mut self, passwords: BTreeMap<usize, String>, cx: &mut Context<Self>) {
        if let Some(preparation) = &mut self.preparation {
            preparation.answer(passwords);
            self.run_preparation(cx);
        }
    }

    // Filing.

    fn review(&mut self, preparation: Preparation, cx: &mut Context<Self>) {
        self.listening = None;
        let items = imports::expand(&self.items);
        let library = cx.library();
        let characters: Vec<_> = library
            .read(cx)
            .characters()
            .iter()
            .map(|character| CharacterTerms { name: character.name.clone(), search_terms: character.search_terms.clone() })
            .collect();
        let fixed = self.target.character.clone();
        let suggested =
            self.target.suggested.clone().filter(|name| characters.iter().any(|character| character.name == **name));
        let section = self.target.section.clone().map(|id| Section { name: id.clone(), id: id.to_string() });
        self.rows = items
            .iter()
            .zip(preparation.finish())
            .map(|(item, prepared)| {
                let item = ReviewItem::new(item, prepared, |name| match fixed.as_ref().or(suggested.as_ref()) {
                    Some(character) => character.to_string(),
                    None => imports::match_character(name, &characters),
                });
                let mut row = Row { item, section: section.clone(), free_name: None, group: 1 };
                if !row.is_ready() {
                    row.group = 2;
                } else if row.is_unmatched() {
                    row.group = 0;
                }
                row
            })
            .collect();
        // Those without a character come first and failures last. The order stays while the user
        // makes choices, so no row moves away from the pointer.
        self.rows.sort_by_key(|row| row.group);
        self.enter(Phase::Confirm, cx);
        self.load_sections(cx);
        self.check_names(cx);
    }

    /// Reads the outfits of characters that are new in the rows.
    fn load_sections(&mut self, cx: &mut Context<Self>) {
        let mut missing: Vec<String> = self.rows.iter().filter(|row| row.has_character()).map(|row| row.item.character_name.clone()).collect();
        missing.sort_unstable();
        missing.dedup();
        missing.retain(|name| !self.sections.contains_key(name));
        if missing.is_empty() {
            return;
        }
        let game = self.game_id.clone();
        cx.spawn(async move |flow, cx| {
            let found = task::attempt(move || {
                let sections = |name: String| {
                    let outfits = section_definitions(&name, &game);
                    (name, outfits)
                };
                Ok(missing.into_iter().map(sections).collect::<Vec<_>>())
            })
            .await;
            let Ok(found) = found else { return };
            let _ = flow.update(cx, |flow, cx| {
                for (name, outfits) in found {
                    let outfits: Vec<_> = if outfits.len() > 1 { outfits.iter().map(Section::of).collect() } else { Vec::new() };
                    for row in flow.rows.iter_mut().filter(|row| row.item.character_name == name) {
                        // An outfit given from outside was known by its id only.
                        if let Some(section) = &mut row.section {
                            match outfits.iter().find(|outfit| outfit.id == section.id) {
                                Some(outfit) if outfit.id != BASE_APPEARANCE_SECTION_ID => section.clone_from(outfit),
                                _ => row.section = None,
                            }
                        }
                    }
                    flow.sections.insert(name, Rc::new(outfits));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Finds out which Mods have a name their character has already. Called after every change of
    /// a name, a character or the selection.
    fn check_names(&mut self, cx: &mut Context<Self>) {
        let asked: Vec<usize> = (0..self.rows.len())
            .filter(|index| {
                let row = &self.rows[*index];
                row.is_ready() && row.item.selected && !row.is_managed()
            })
            .collect();
        let requests: Vec<_> = asked.iter().map(|index| self.rows[*index].request()).collect();
        self.checking = Some(cx.spawn(async move |flow, cx| {
            let Ok(found) = task::attempt(move || Ok(imports::batch_taken_names(&requests))).await else { return };
            let _ = flow.update(cx, |flow, cx| {
                for row in &mut flow.rows {
                    row.free_name = None;
                }
                for (index, name) in asked.into_iter().zip(found) {
                    if let Some(row) = flow.rows.get_mut(index) {
                        row.free_name = name.map(Into::into);
                    }
                }
                cx.notify();
            });
        }));
    }

    pub fn change_row(&mut self, index: usize, change: impl FnOnce(&mut Row), cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get_mut(index) {
            change(row);
            self.check_names(cx);
            cx.notify();
        }
    }

    /// Files one row, or all selected ones, under a character.
    pub fn assign(&mut self, row: Option<usize>, character: &str, cx: &mut Context<Self>) {
        for (index, entry) in self.rows.iter_mut().enumerate() {
            let meant = row.map_or(entry.item.selected, |row| row == index);
            if meant && entry.has_character() && entry.item.character_name != character {
                entry.item.character_name = character.into();
                entry.section = None;
            }
        }
        self.load_sections(cx);
        self.check_names(cx);
        cx.notify();
    }

    pub fn assign_section(&mut self, row: Option<usize>, section: Option<Section>, cx: &mut Context<Self>) {
        for (index, entry) in self.rows.iter_mut().enumerate() {
            if row.map_or(entry.item.selected, |row| row == index) {
                entry.section.clone_from(&section);
            }
        }
        cx.notify();
    }

    pub fn select_all_rows(&mut self, selected: bool, cx: &mut Context<Self>) {
        for row in self.rows.iter_mut().filter(|row| row.is_ready()) {
            row.item.selected = selected;
        }
        self.check_names(cx);
        cx.notify();
    }

    pub(super) fn chosen_rows(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|row| row.is_ready() && row.item.selected)
    }

    // Installing.

    pub fn install(&mut self, cx: &mut Context<Self>) {
        let chosen: Vec<Row> = self.chosen_rows().cloned().collect();
        if chosen.is_empty() {
            return;
        }
        if cx.library().read(cx).game_id() != self.game_id {
            self.error = Some(t!("characters.import.gameChanged").into());
            cx.notify();
            return;
        }
        self.error = None;
        self.progress =
            Progress { done: 0, total: chosen.iter().map(|row| row.item.steps()).sum(), current: SharedString::default() };
        let (managed, mods): (Vec<_>, Vec<_>) = chosen.into_iter().partition(Row::is_managed);
        let before = managed.len();
        self.listen(
            INSTALL_PROGRESS.stream(),
            move |flow, progress, cx| {
                flow.progress = Progress {
                    done: before + progress.current,
                    total: before + progress.total,
                    current: progress.mod_name.into(),
                };
                cx.notify();
            },
            cx,
        );
        self.enter(Phase::Installing, cx);
        let game_id = self.game_id.clone();
        let requests = mods.iter().map(|row| {
            let mut request = row.request();
            if let Some(name) = &row.free_name {
                request.mod_name = name.to_string();
            }
            request
        });
        let installation = Installation::new(requests.collect());
        self.stop = Some(installation.cancel_token());
        self.work(
            move || {
                let mut outcomes: Vec<Finished> = managed.iter().map(|row| install_managed(row, &game_id)).collect();
                outcomes.extend(installation.run().into_iter().map(Finished::Mod));
                for finished in &outcomes {
                    if let Finished::Mod(result) = finished
                        && result.success
                        && !result.integrated_package
                    {
                        CharacterPreferences::record_usage(&game_id, &result.character_name, result.mod_count.max(1));
                    }
                }
                Ok(outcomes)
            },
            |flow, result, cx| {
                flow.listening = None;
                match result {
                    Err(error) => flow.fail(Phase::Confirm, &error, cx),
                    Ok(outcomes) => flow.finished(outcomes, cx),
                }
            },
            cx,
        );
    }

    fn finished(&mut self, outcomes: Vec<Finished>, cx: &mut Context<Self>) {
        self.outcomes = outcomes.into_iter().map(Outcome::from).collect();
        // Failures come first, they are the only ones that need attention.
        self.outcomes.sort_by_key(|outcome| outcome.error.is_none());
        cx.library().update(cx, |library, cx| library.reload(cx));
        self.enter(Phase::Done, cx);
    }

    /// Asks the work that is going on to stop. Unpacking goes back to the choice; an install keeps
    /// what is finished and shows it.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if let Some(stop) = &self.stop {
            stop.cancel();
            cx.notify();
        }
    }

    pub(super) fn is_stopping(&self) -> bool {
        self.phase.is_busy() && self.stop.as_ref().is_some_and(CancelToken::is_canceled)
    }

    /// Removes what was unpacked and is not needed any more.
    pub(super) fn discard(&mut self) {
        let unpacked: Vec<PathBuf> = self.rows.iter().filter_map(|row| row.item.prepared.prepared.clone()).collect();
        let preparation = self.preparation.take();
        if preparation.is_some() || !unpacked.is_empty() {
            task::detach("import-discard", move || {
                // It deletes its folders when it is dropped.
                drop(preparation);
                imports::batch_discard(&unpacked);
            });
        }
    }
}

enum Finished {
    Mod(ImportResult),
    Managed { name: String, text: Result<String, String> },
}

fn install_managed(row: &Row, game_id: &str) -> Finished {
    let managed = row.item.prepared.managed.clone().unwrap_or_default();
    let name = row.item.mod_name.clone();
    let request = ManagedInstallRequest {
        source: row.item.prepared.source.clone(),
        content_type: managed.content_type,
        game_id: if managed.game_id.is_empty() { game_id.into() } else { managed.game_id },
        importer: managed.importer,
    };
    let text = imports::managed_package_install(&request).map(|result| result.message()).map_err(|error| format!("{error:#}"));
    Finished::Managed { name, text }
}

impl From<Finished> for Outcome {
    fn from(finished: Finished) -> Self {
        match finished {
            Finished::Managed { name, text: Ok(text) } => {
                Self { name: name.into(), character: text.into(), ..Default::default() }
            }
            Finished::Managed { name, text: Err(error) } => {
                Self { name: name.into(), error: Some(error.into()), ..Default::default() }
            }
            Finished::Mod(result) => {
                let character = if result.integrated_package {
                    t!(
                        "characters.import.overwriteSummary",
                        characterCount = result.character_count,
                        modCount = result.mod_count
                    )
                } else if result.character_name == ALL_CHARACTERS {
                    // A pack that failed has nobody to show.
                    String::new()
                } else {
                    result.character_name.clone()
                };
                let failed = || result.error.clone().unwrap_or_else(|| t!("common.errors.unknown"));
                Self {
                    name: result.mod_name.clone().into(),
                    character: character.into(),
                    error: (!result.success).then(|| failed().into()),
                    result: Some(Rc::new(result)),
                }
            }
        }
    }
}
