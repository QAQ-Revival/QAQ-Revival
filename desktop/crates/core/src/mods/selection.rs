//! Switching Mods on and off, one batch at a time.
//!
//! A Mod that overlaps an enabled one waits as a *pending choice* until the user confirms it.
//! Pending choices are shared by every window; they never rename a folder or reload the game.
//!
//! Requests queue: a Mod takes one at a time, and those that arrive while a batch runs are applied
//! together afterwards. Renames stay in order, while refreshes, game reloads and Arknights
//! rebuilds run once per batch.

use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, MutexGuard, PoisonError, mpsc},
};

use super::{
    conflicts::{self, Conflict},
    library::{self, Mod, ModToggle},
    turns::Turns,
};
use crate::{
    characters::{directories, inventory::ModFolder},
    desktop::notifications::{ChangeReason, ModsChanged, notify_mods_changed},
    games::{arknights::service as arknights, definitions::ARKNIGHTS},
    overlay::helper::ReloadReport,
    prelude::*,
};

/// A character's Mods, and how to switch them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToggleContext {
    pub game_id: String,
    pub character_name: String,
    /// Reload the running game once the Mods are switched.
    pub auto_reload: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToggleRequest {
    pub context: ToggleContext,
    pub mod_name: String,
    pub enable: bool,
    /// Enabled Mods it overlaps are switched off and pending ones dropped.
    pub displace: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToggleState {
    #[default]
    Applied,
    /// Nothing to do: the folder already has that name.
    AlreadyInState,
    /// It overlaps an enabled Mod and waits for [`confirm`].
    Pending,
    /// A pending choice was dropped.
    PendingCanceled,
}

/// How a switch went. Failures are errors; a Mod that already has a request waiting is the error
/// with the code [`BUSY`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Toggled {
    pub state: ToggleState,
    /// What a pending Mod overlaps.
    pub conflicts: Vec<Conflict>,
    /// Mods that were switched off to make room.
    pub displaced: Vec<String>,
    pub reload: ReloadState,
    /// The Mod belongs to this loader, which reads it when the game starts.
    pub loader: Option<String>,
    /// Set while the batch still has to settle this result.
    pub(crate) ticket: Option<Ticket>,
}

/// What became of the reload of the running game.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReloadState {
    pub reloaded: bool,
    /// The Mods are switched but the game was not reloaded.
    pub error: Option<String>,
    pub report: Option<ReloadReport>,
}

pub const BUSY: &str = "busy";

/// A result that depends on what the whole batch does at its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ticket(usize);

/// A Mod whose folder was renamed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SwitchedMod {
    pub game_id: String,
    pub character_name: String,
    pub mod_name: String,
}

/// Work the switches of one batch leave for its end.
#[derive(Default)]
pub struct ToggleBatch {
    /// Windows refresh for these once the batch is done.
    pub changed: Vec<SwitchedMod>,
    /// Folders the Arknights service renamed, with the places of their results.
    arknights: Option<(arknights::ToggleBatch, Vec<Ticket>)>,
    /// Results that get the outcome of the one reload.
    reloads: Vec<Ticket>,
    settled: Vec<Option<Result<Toggled>>>,
}

impl ToggleBatch {
    /// A place for a result that is known only at the end of the batch.
    fn defer(&mut self) -> Ticket {
        self.settled.push(None);
        Ticket(self.settled.len() - 1)
    }

    fn settle(&mut self, ticket: Ticket, result: Result<Toggled>) {
        self.settled[ticket.0] = Some(result);
    }

    /// A result in its final form, once the batch was committed.
    pub fn finish(&mut self, mut toggled: Toggled) -> Result<Toggled> {
        let ticket = toggled.ticket.take();
        match ticket.and_then(|ticket| self.settled.get_mut(ticket.0)).and_then(Option::take) {
            Some(result) => {
                let mut settled = result?;
                settled.displaced.extend(toggled.displaced);
                Ok(settled)
            }
            None => Ok(toggled),
        }
    }

    pub(super) fn stage_arknights(&mut self, request: arknights::ToggleRequest) -> Ticket {
        let ticket = self.defer();
        let (batch, tickets) = self.arknights.get_or_insert_default();
        batch.stage(request);
        tickets.push(ticket);
        ticket
    }

    pub(super) fn commit_arknights(&mut self) {
        let Some((batch, tickets)) = self.arknights.take() else { return };
        let outcome = batch.commit();
        for (ticket, result) in tickets.into_iter().zip(outcome.results) {
            self.settle(ticket, result.map(Toggled::from));
        }
        self.changed.extend(outcome.changed.into_iter().map(|name| SwitchedMod {
            game_id: ARKNIGHTS.to_owned(),
            character_name: name.character_name,
            mod_name: name.mod_name,
        }));
    }

    pub(super) fn defer_reload(&mut self) -> Ticket {
        let ticket = self.defer();
        self.reloads.push(ticket);
        ticket
    }

    pub(super) fn wants_reload(&self) -> bool {
        !self.reloads.is_empty()
    }

    pub(super) fn settle_reloads(&mut self, reload: &ReloadState) {
        for ticket in std::mem::take(&mut self.reloads) {
            self.settle(ticket, Ok(Toggled { reload: reload.clone(), ..Default::default() }));
        }
    }
}

impl From<arknights::ToggleOutcome> for Toggled {
    fn from(outcome: arknights::ToggleOutcome) -> Self {
        Self {
            state: if outcome.already_in_state { ToggleState::AlreadyInState } else { ToggleState::Applied },
            displaced: outcome.displaced,
            reload: ReloadState { reloaded: outcome.auto_reloaded, error: outcome.reload_error, report: None },
            ..Default::default()
        }
    }
}

/// A switch that waits or runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedToggle {
    pub mod_name: String,
    pub enable: bool,
}

/// The switches of a character that are not done. A higher version is newer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QueueState {
    pub version: u64,
    pub items: Vec<QueuedToggle>,
}

/// Sent when a request was queued or a batch is done. `applied` are the finished states, so
/// that windows can show them before their next full refresh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToggleQueueChanged {
    pub game_id: String,
    pub character_name: String,
    pub queue: QueueState,
    pub applied: Vec<QueuedToggle>,
}

pub static TOGGLE_QUEUE_CHANGED: Topic<ToggleQueueChanged> = Topic::new();

/// Queues a switch and waits for its batch.
pub fn request(request: ToggleRequest) -> Result<Toggled> {
    request_all(vec![request]).pop().unwrap_or_else(|| Err(not_applied()))
}

/// Queues switches at once, in this order, and waits for them. One result per switch.
pub fn request_all(requests: Vec<ToggleRequest>) -> Vec<Result<Toggled>> {
    CONTROLLER.request_all(requests)
}

/// Pending Mods that were enabled together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Confirmed {
    pub count: usize,
    pub reload: ReloadState,
}

/// Enables every pending Mod of a character in spite of its conflicts, all or none.
pub fn confirm(context: &ToggleContext) -> Result<Confirmed> {
    CONTROLLER.confirm(context)
}

/// Marks conflicts and pending choices in a character's list.
pub fn snapshot(context: &ToggleContext, mods: Vec<Mod>) -> Vec<Mod> {
    CONTROLLER.snapshot(context, mods)
}

pub fn queue_state(context: &ToggleContext) -> QueueState {
    CONTROLLER.queue_state(context)
}

/// Keep a whole outfit together with respect to switches from other windows.
/// A pending choice must be resolved by the user before replacing its Mod set.
pub(crate) fn reserve_outfit(game_id: &str, folder: &Path) -> Result<super::turns::Place<'static>> {
    let turn = CONTROLLER.turns.enter();
    let count = CONTROLLER.pending(&folder_scope(game_id, folder)).len();
    ensure!(count == 0, t!("desktop.overlay.outfit.pending", count = count));
    Ok(turn)
}

/// Use the same directory and folder listing for the page, its conflicts and its toggle queue.
/// A new resolution for each would walk the entire tree of tabs and kinds again.
pub(super) fn for_listing(game_id: &str, dir: &Path, folders: &[ModFolder], mods: Vec<Mod>) -> (Vec<Mod>, QueueState) {
    let scope = folder_scope(game_id, dir);
    let mods = CONTROLLER.snapshot_with(&scope, mods, |selected| {
        if game_id == ARKNIGHTS {
            return Ok(Vec::new());
        }
        conflicts::from_listing(dir, folders, selected)
    });
    (mods, CONTROLLER.state_of(&scope))
}

fn folder_scope(game_id: &str, folder: &Path) -> String {
    format!("{game_id}|{}", paths::comparable(folder))
}

static CONTROLLER: Controller<Library> = Controller::new(Library);

/// What the queue does to the Mods.
trait Host: Sync {
    /// Identifies the character's folder, whatever name it is addressed by.
    fn scope(&self, context: &ToggleContext) -> Result<String>;
    /// The conflicts of the enabled Mods and `selected`.
    fn conflicts(&self, context: &ToggleContext, selected: &[String]) -> Result<Vec<Conflict>>;
    fn apply(&self, toggle: &ModToggle, batch: &mut ToggleBatch) -> Result<Toggled>;
    /// Ends a batch. It always runs, because it also releases what the batch holds.
    fn commit(&self, batch: &mut ToggleBatch) -> Result<()>;
    /// Pending choices changed but no folder did.
    fn notify(&self, context: &ToggleContext);
    fn publish(&self, change: ToggleQueueChanged);
}

/// The installed Mods.
struct Library;

impl Host for Library {
    fn scope(&self, context: &ToggleContext) -> Result<String> {
        let folder = directories::resolve_character_path(&context.character_name, &context.game_id)
            .ok_or_else(|| Error::msg(t!("backend.imports.local.characterFolderNotFound")))?;
        Ok(folder_scope(&context.game_id, &folder))
    }

    fn conflicts(&self, context: &ToggleContext, selected: &[String]) -> Result<Vec<Conflict>> {
        // An Arknights version takes its part from the one that had it; nothing is left to ask.
        if context.game_id == ARKNIGHTS {
            return Ok(Vec::new());
        }
        let folder = directories::resolve_character_path(&context.character_name, &context.game_id);
        let Some(folder) = folder.filter(|folder| folder.exists()) else { return Ok(Vec::new()) };
        if selected.is_empty() {
            conflicts::detect_conflicts(&folder)
        } else {
            conflicts::detect_conflicts_with(&folder, selected)
        }
    }

    fn apply(&self, toggle: &ModToggle, batch: &mut ToggleBatch) -> Result<Toggled> {
        library::apply_mod_toggle(toggle, Some(batch))
    }

    fn commit(&self, batch: &mut ToggleBatch) -> Result<()> {
        library::commit_toggle_batch(batch)
    }

    fn notify(&self, context: &ToggleContext) {
        notify_mods_changed(ModsChanged {
            reason: ChangeReason::Selection,
            resources_unchanged: true,
            ..ModsChanged::of(&context.game_id, &context.character_name)
        });
    }

    fn publish(&self, change: ToggleQueueChanged) {
        TOGGLE_QUEUE_CHANGED.emit(change);
    }
}

fn not_applied() -> Error {
    Error::msg("Mod toggle was not applied")
}

/// A request in the queue, with where its result goes.
struct Waiting {
    request: ToggleRequest,
    scope: String,
    answer: mpsc::Sender<Result<Toggled>>,
}

/// Mod names by the character's scope.
type Choices = HashMap<String, Vec<String>>;

struct Queue {
    pending: Option<Choices>,
    /// Requests that wait or run, by scope.
    queued: Option<HashMap<String, Vec<QueuedToggle>>>,
    waiting: Vec<Waiting>,
    /// Someone took a turn to run what is waiting.
    scheduled: bool,
    version: u64,
}

impl Queue {
    /// Lets the Mod take its next request.
    fn release(&mut self, scope: &str, mod_name: &str) {
        let Some(queued) = self.queued.as_mut() else { return };
        let Some(items) = queued.get_mut(scope) else { return };
        items.retain(|item| item.mod_name != mod_name);
        if items.is_empty() {
            queued.remove(scope);
        }
    }
}

/// Releases the Mods of a batch that ended in a panic, which pages survive.
struct Held<'a> {
    queue: &'a Mutex<Queue>,
    items: Vec<(String, String)>,
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let mut queue = self.queue.lock().unwrap_or_else(PoisonError::into_inner);
            for (scope, mod_name) in &self.items {
                queue.release(scope, mod_name);
            }
        }
    }
}

struct Controller<H> {
    host: H,
    queue: Mutex<Queue>,
    /// Batches and confirmations, one after another.
    turns: Turns,
}

/// What one batch or confirmation did, by scope.
#[derive(Default)]
struct Session {
    batch: ToggleBatch,
    renamed: HashSet<String>,
    selection_changed: HashSet<String>,
}

fn toggle(context: &ToggleContext, mod_name: &str, enable: bool) -> ModToggle {
    ModToggle {
        game_id: context.game_id.clone(),
        character_name: context.character_name.clone(),
        mod_name: mod_name.to_owned(),
        enable,
        auto_reload: context.auto_reload,
    }
}

impl<H: Host> Controller<H> {
    const fn new(host: H) -> Self {
        let queue = Queue { pending: None, queued: None, waiting: Vec::new(), scheduled: false, version: 0 };
        Self { host, queue: Mutex::new(queue), turns: Turns::new() }
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn pending(&self, scope: &str) -> Vec<String> {
        self.queue().pending.as_ref().and_then(|pending| pending.get(scope)).cloned().unwrap_or_default()
    }

    /// Drops pending choices. True when `names` had one.
    fn drop_pending(&self, scope: &str, names: impl Fn(&str) -> bool) -> bool {
        let mut queue = self.queue();
        let Some(pending) = queue.pending.as_mut() else { return false };
        let Some(choices) = pending.get_mut(scope) else { return false };
        let before = choices.len();
        choices.retain(|name| !names(name));
        let dropped = choices.len() < before;
        if choices.is_empty() {
            pending.remove(scope);
        }
        dropped
    }

    fn set_pending(&self, scope: &str, names: Vec<String>) {
        let mut queue = self.queue();
        let pending = queue.pending.get_or_insert_default();
        if names.is_empty() {
            pending.remove(scope);
        } else {
            pending.insert(scope.to_owned(), names);
        }
    }

    fn state_of(&self, scope: &str) -> QueueState {
        let queue = self.queue();
        let items = queue.queued.as_ref().and_then(|queued| queued.get(scope)).cloned().unwrap_or_default();
        QueueState { version: queue.version, items }
    }

    fn queue_state(&self, context: &ToggleContext) -> QueueState {
        self.state_of(&self.host.scope(context).unwrap_or_default())
    }

    fn announce(&self, scope: &str, context: &ToggleContext, applied: Vec<QueuedToggle>) {
        self.host.publish(ToggleQueueChanged {
            game_id: context.game_id.clone(),
            character_name: context.character_name.clone(),
            queue: self.state_of(scope),
            applied,
        });
    }

    fn request_all(&self, requests: Vec<ToggleRequest>) -> Vec<Result<Toggled>> {
        let scoped: Vec<_> = requests.into_iter().map(|request| (self.host.scope(&request.context), request)).collect();
        let mut queued_scopes: Vec<(String, ToggleContext)> = Vec::new();
        let mut answers = Vec::new();
        let turn = {
            let mut queue = self.queue();
            for (scope, request) in scoped {
                answers.push(scope.and_then(|scope| {
                    let items = queue.queued.get_or_insert_default().entry(scope.clone()).or_default();
                    if let Some(item) = items.iter().find(|item| item.mod_name == request.mod_name) {
                        let text = if item.enable { "backend.ipc.mods.enableQueued" } else { "backend.ipc.mods.disableQueued" };
                        return Err(coded(BUSY, t!(text)));
                    }
                    items.push(QueuedToggle { mod_name: request.mod_name.clone(), enable: request.enable });
                    queue.version += 1;
                    if !queued_scopes.iter().any(|(known, _)| *known == scope) {
                        queued_scopes.push((scope.clone(), request.context.clone()));
                    }
                    let (answer, result) = mpsc::channel();
                    queue.waiting.push(Waiting { request, scope, answer });
                    Ok(result)
                }));
            }
            // Whoever finds nobody on the way runs the batch, with all that is waiting by then.
            let first = !queue.waiting.is_empty() && !queue.scheduled;
            queue.scheduled |= first;
            first.then(|| self.turns.queue())
        };
        for (scope, context) in &queued_scopes {
            self.announce(scope, context, Vec::new());
        }
        if let Some(turn) = turn {
            turn.wait();
            let batch = {
                let mut queue = self.queue();
                queue.scheduled = false;
                std::mem::take(&mut queue.waiting)
            };
            self.run(batch);
        }
        answers
            .into_iter()
            .map(|answer| answer.and_then(|result| result.recv().unwrap_or_else(|_| Err(not_applied()))))
            .collect()
    }

    /// Applies one batch and answers everyone who waits for it.
    fn run(&self, batch: Vec<Waiting>) {
        let items = batch.iter().map(|item| (item.scope.clone(), item.request.mod_name.clone())).collect();
        let _held = Held { queue: &self.queue, items };
        let mut session = Session::default();
        let mut touched: Vec<(String, ToggleContext)> = Vec::new();
        let mut results: Vec<Option<Result<Toggled>>> = batch.iter().map(|_| None).collect();
        // Disabling first keeps a swap inside one batch from counting as a conflict.
        let mut order: Vec<usize> = (0..batch.len()).collect();
        order.sort_by_key(|index| batch[*index].request.enable);
        for index in &order {
            let Waiting { request, scope, .. } = &batch[*index];
            touched.retain(|(known, _)| known != scope);
            touched.push((scope.clone(), request.context.clone()));
            results[*index] = Some(self.handle(scope, request, &mut session));
        }
        for (scope, context) in &touched {
            self.apply_resolved_choices(scope, context, &mut session);
        }
        let failed = self.host.commit(&mut session.batch).err().map(|error| error.to_string());
        let results: Vec<Result<Toggled>> = results
            .into_iter()
            .map(|result| {
                let toggled = session.batch.finish(result.unwrap_or_else(|| Err(not_applied()))?)?;
                match &failed {
                    // A choice that waits for the user has nothing to do with the deployment.
                    Some(message) if toggled.state != ToggleState::Pending => Err(Error::msg(message.clone())),
                    _ => Ok(toggled),
                }
            })
            .collect();

        let mut applied: HashMap<&str, Vec<QueuedToggle>> = HashMap::new();
        {
            let mut queue = self.queue();
            for (waiting, result) in batch.iter().zip(&results) {
                let mod_name = &waiting.request.mod_name;
                queue.release(&waiting.scope, mod_name);
                if let Ok(Toggled { state: ToggleState::Applied | ToggleState::AlreadyInState, .. }) = result {
                    let item = QueuedToggle { mod_name: mod_name.clone(), enable: waiting.request.enable };
                    applied.entry(&waiting.scope).or_default().push(item);
                }
            }
            queue.version += 1;
        }
        let mut announced = HashSet::new();
        for waiting in &batch {
            if announced.insert(&waiting.scope) {
                let applied = applied.remove(waiting.scope.as_str()).unwrap_or_default();
                self.announce(&waiting.scope, &waiting.request.context, applied);
            }
        }
        for (scope, context) in &touched {
            if session.selection_changed.contains(scope) && !session.renamed.contains(scope) {
                self.host.notify(context);
            }
        }
        for (waiting, result) in batch.into_iter().zip(results) {
            let _ = waiting.answer.send(result);
        }
    }

    /// The conflicts of a Mod with the enabled and the pending ones.
    fn conflicts_of(&self, scope: &str, context: &ToggleContext, mod_name: &str) -> Result<Vec<Conflict>> {
        let mut selected = self.pending(scope);
        if !selected.iter().any(|name| name == mod_name) {
            selected.push(mod_name.to_owned());
        }
        let mut found = self.host.conflicts(context, &selected)?;
        found.retain(|item| item.mods.iter().any(|name| name == mod_name));
        Ok(found)
    }

    fn handle(&self, scope: &str, request: &ToggleRequest, session: &mut Session) -> Result<Toggled> {
        let ToggleRequest { context, mod_name, enable, displace } = request;
        if !enable && self.drop_pending(scope, |name| name == mod_name) {
            session.selection_changed.insert(scope.to_owned());
            return Ok(Toggled { state: ToggleState::PendingCanceled, ..Default::default() });
        }
        let mut displaced = Vec::new();
        if *enable {
            let mut conflicts = self.conflicts_of(scope, context, mod_name)?;
            if !conflicts.is_empty() && *displace {
                displaced = self.displace(scope, request, &conflicts, session);
                // Whatever still overlaps, such as another character's Mod, waits as usual.
                conflicts = self.conflicts_of(scope, context, mod_name)?;
            }
            if !conflicts.is_empty() {
                let mut pending = self.pending(scope);
                if !pending.contains(mod_name) {
                    pending.push(mod_name.clone());
                }
                self.set_pending(scope, pending);
                session.selection_changed.insert(scope.to_owned());
                return Ok(Toggled { state: ToggleState::Pending, conflicts, displaced, ..Default::default() });
            }
        }
        let mut toggled = self.host.apply(&toggle(context, mod_name, *enable), &mut session.batch)?;
        self.drop_pending(scope, |name| name == mod_name);
        if toggled.state != ToggleState::AlreadyInState {
            session.renamed.insert(scope.to_owned());
        }
        if !displaced.is_empty() {
            toggled.displaced = displaced;
        }
        Ok(toggled)
    }

    /// Lets the Mods a new one overlaps give way: enabled ones are switched off, pending ones dropped.
    fn displace(
        &self,
        scope: &str,
        request: &ToggleRequest,
        conflicts: &[Conflict],
        session: &mut Session,
    ) -> Vec<String> {
        let mut others: Vec<&String> = Vec::new();
        for name in conflicts.iter().flat_map(|item| &item.mods) {
            if *name != request.mod_name && !name.contains('/') && !others.contains(&name) {
                others.push(name);
            }
        }
        let mut displaced = Vec::new();
        for name in others {
            if self.drop_pending(scope, |pending| pending == name) {
                session.selection_changed.insert(scope.to_owned());
                continue;
            }
            let result = self.host.apply(&toggle(&request.context, name, false), &mut session.batch);
            if result.is_ok_and(|toggled| toggled.state != ToggleState::AlreadyInState) {
                session.renamed.insert(scope.to_owned());
                displaced.push(name.clone());
            }
        }
        displaced
    }

    /// Enables pending Mods whose conflict went away.
    fn apply_resolved_choices(&self, scope: &str, context: &ToggleContext, session: &mut Session) {
        let selected = self.pending(scope);
        if selected.is_empty() {
            return;
        }
        let Ok(found) = self.host.conflicts(context, &selected) else { return };
        for name in selected.iter().filter(|name| !found.iter().any(|item| item.mods.contains(name))) {
            // One that cannot be applied stays pending.
            if self.host.apply(&toggle(context, name, true), &mut session.batch).is_ok() {
                self.drop_pending(scope, |pending| pending == name);
                session.renamed.insert(scope.to_owned());
            }
        }
    }

    fn confirm(&self, context: &ToggleContext) -> Result<Confirmed> {
        let scope = self.host.scope(context)?;
        let _turn = self.turns.enter();
        let requested = self.pending(&scope);
        if requested.is_empty() {
            return Ok(Confirmed::default());
        }
        let mut batch = ToggleBatch::default();
        let mut applied: Vec<(String, Toggled)> = Vec::new();
        let outcome = self.enable_all(context, &requested, &mut batch, &mut applied);
        let failure = match (outcome, self.host.commit(&mut batch)) {
            (Err(error), _) | (Ok(_), Err(error)) => Some(error),
            (Ok(_), Ok(())) => None,
        };
        // A deployment can still fail after every rename went through.
        let mut reload = ReloadState::default();
        let (mut late, mut errors) = (Vec::new(), Vec::new());
        let count = applied.len();
        for (name, toggled) in applied {
            match batch.finish(toggled) {
                Ok(toggled) => reload = toggled.reload,
                Err(error) => {
                    late.push(name);
                    errors.push(error.to_string());
                }
            }
        }
        let result = match failure {
            Some(error) => {
                self.set_pending(&scope, requested);
                Err(error)
            }
            None if !errors.is_empty() => {
                self.set_pending(&scope, late);
                Err(Error::msg(errors.join("; ")))
            }
            None => {
                self.set_pending(&scope, Vec::new());
                Ok(Confirmed { count, reload })
            }
        };
        self.host.notify(context);
        result
    }

    /// Enables the Mods in turn, and takes back those already enabled when one fails.
    fn enable_all(
        &self,
        context: &ToggleContext,
        names: &[String],
        batch: &mut ToggleBatch,
        applied: &mut Vec<(String, Toggled)>,
    ) -> Result<()> {
        let result: Result<()> = (|| {
            for name in names {
                let toggled = self.host.apply(&toggle(context, name, true), batch)?;
                if toggled.state != ToggleState::AlreadyInState {
                    applied.push((name.clone(), toggled));
                }
            }
            Ok(())
        })();
        let Err(error) = result else { return Ok(()) };
        let mut errors = vec![Error::to_string(&error)];
        for (name, _) in applied.drain(..).rev() {
            if let Err(error) = self.host.apply(&toggle(context, &name, false), batch) {
                errors.push(error.to_string());
            }
        }
        Err(if errors.len() > 1 { Error::msg(errors.join("; ")) } else { error })
    }

    fn snapshot(&self, context: &ToggleContext, mods: Vec<Mod>) -> Vec<Mod> {
        let scope = self.host.scope(context).unwrap_or_default();
        self.snapshot_with(&scope, mods, |selected| self.host.conflicts(context, selected))
    }

    fn snapshot_with(
        &self,
        scope: &str,
        mut mods: Vec<Mod>,
        conflicts: impl FnOnce(&[String]) -> Result<Vec<Conflict>>,
    ) -> Vec<Mod> {
        // Choices of Mods that are gone, or enabled some other way, are settled.
        self.drop_pending(scope, |name| !mods.iter().any(|item| item.name == name && !item.enabled));
        let selected = self.pending(scope);
        // Mods that are neither enabled nor chosen cannot conflict. Opening a character without
        // active Mods reads no scripts.
        let found = if selected.is_empty() && !mods.iter().any(|item| item.enabled) {
            Vec::new()
        } else {
            let unknown = |_| selected.iter().map(|name| Conflict { mods: vec![name.clone()], ..Default::default() }).collect();
            conflicts(&selected).unwrap_or_else(unknown)
        };
        for item in &mut mods {
            item.pending_enabled = selected.contains(&item.name);
            item.conflicts = found.iter().filter(|conflict| conflict.mods.contains(&item.name)).cloned().collect();
        }
        mods
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::Barrier, thread};

    type Overlaps = fn(&HashSet<String>, &[String]) -> Vec<Conflict>;

    /// A character whose Mods are names in memory.
    struct Fake {
        enabled: Mutex<HashSet<String>>,
        writes: Mutex<Vec<String>>,
        scans: Mutex<usize>,
        commits: Mutex<Vec<Vec<String>>>,
        events: Mutex<Vec<ToggleQueueChanged>>,
        overlaps: Overlaps,
        fails: &'static str,
        fail_commit: bool,
        /// Holds the Mod `first` until the test lets it go.
        gate: Option<(Barrier, Barrier)>,
    }

    fn fake(enabled: &[&str], overlaps: Overlaps) -> Fake {
        Fake {
            enabled: Mutex::new(enabled.iter().map(|name| (*name).to_owned()).collect()),
            writes: Default::default(),
            scans: Default::default(),
            commits: Default::default(),
            events: Default::default(),
            overlaps,
            fails: "",
            fail_commit: false,
            gate: None,
        }
    }

    impl Host for Fake {
        fn scope(&self, context: &ToggleContext) -> Result<String> {
            Ok(format!("{}/{}", context.game_id, context.character_name))
        }
        fn conflicts(&self, _: &ToggleContext, selected: &[String]) -> Result<Vec<Conflict>> {
            *self.scans.lock().unwrap() += 1;
            Ok((self.overlaps)(&self.enabled.lock().unwrap(), selected))
        }
        fn apply(&self, toggle: &ModToggle, batch: &mut ToggleBatch) -> Result<Toggled> {
            if toggle.mod_name == "first"
                && let Some((entered, leave)) = &self.gate
            {
                entered.wait();
                leave.wait();
            }
            assert_ne!(toggle.mod_name, "panics");
            ensure!(!toggle.enable || toggle.mod_name != self.fails, "disk full");
            self.writes.lock().unwrap().push(format!("{}{}", toggle.mod_name, if toggle.enable { '+' } else { '-' }));
            let mut enabled = self.enabled.lock().unwrap();
            if toggle.enable { enabled.insert(toggle.mod_name.clone()) } else { enabled.remove(&toggle.mod_name) };
            batch.changed.push(SwitchedMod { mod_name: toggle.mod_name.clone(), ..Default::default() });
            Ok(Toggled { ticket: Some(batch.defer()), ..Default::default() })
        }
        fn commit(&self, batch: &mut ToggleBatch) -> Result<()> {
            self.commits.lock().unwrap().push(batch.changed.iter().map(|item| item.mod_name.clone()).collect());
            ensure!(!self.fail_commit, "deploy failed");
            Ok(())
        }
        fn notify(&self, _: &ToggleContext) {}
        fn publish(&self, change: ToggleQueueChanged) {
            self.events.lock().unwrap().push(change);
        }
    }

    /// Every `skin…` overlaps `body`.
    fn skins(enabled: &HashSet<String>, selected: &[String]) -> Vec<Conflict> {
        let body = enabled.contains("body") || selected.iter().any(|name| name == "body");
        let conflict = |name: &String| Conflict { mods: vec!["body".into(), name.clone()], ..Default::default() };
        selected.iter().filter(|name| body && name.starts_with("skin")).map(conflict).collect()
    }

    fn context() -> ToggleContext {
        ToggleContext { game_id: "game".into(), character_name: "operator".into(), auto_reload: false }
    }

    fn ask(mod_name: &str, enable: bool) -> ToggleRequest {
        ToggleRequest { context: context(), mod_name: mod_name.into(), enable, displace: false }
    }

    fn rows(items: &[(&str, bool)]) -> Vec<Mod> {
        items.iter().map(|(name, enabled)| Mod { name: (*name).into(), enabled: *enabled, ..Default::default() }).collect()
    }

    impl Controller<Fake> {
        fn one(&self, mod_name: &str, enable: bool) -> Result<Toggled> {
            self.request_all(vec![ask(mod_name, enable)]).pop().unwrap()
        }
        fn enabled(&self) -> Vec<String> {
            let mut names: Vec<_> = self.host.enabled.lock().unwrap().iter().cloned().collect();
            names.sort();
            names
        }
        fn writes(&self) -> Vec<String> {
            self.host.writes.lock().unwrap().clone()
        }
    }

    #[test]
    fn independent_mods_apply_at_once_and_conflicts_wait_until_canceled_or_resolved() {
        let queue = Controller::new(fake(&["body"], skins));
        assert_eq!(queue.one("voice", true).unwrap().state, ToggleState::Applied);
        assert_eq!(queue.one("skinA", true).unwrap().state, ToggleState::Pending);
        assert_eq!(queue.enabled(), ["body", "voice"]);
        let list = rows(&[("body", true), ("skinA", false)]);
        let shown = queue.snapshot(&context(), list.clone());
        assert!(shown[1].pending_enabled && shown[1].has_conflict() && !shown[0].pending_enabled);
        assert_eq!(queue.one("skinA", false).unwrap().state, ToggleState::PendingCanceled);
        assert!(!queue.snapshot(&context(), list)[1].pending_enabled);
        assert_eq!(queue.writes().len(), 1);
        queue.one("skinA", true).unwrap();
        queue.one("body", false).unwrap();
        assert_eq!(queue.enabled(), ["skinA", "voice"], "the choice applies once nothing is in its way");
    }

    #[test]
    fn a_character_without_active_mods_is_not_scanned() {
        let queue = Controller::new(fake(&[], |_, _| vec![Conflict { mods: vec!["one".into(), "two".into()], ..Default::default() }]));
        let idle = queue.snapshot(&context(), rows(&[("one", false), ("two", false)]));
        assert!(idle.iter().all(|item| !item.has_conflict() && !item.pending_enabled));
        assert_eq!(*queue.host.scans.lock().unwrap(), 0);
        assert!(queue.snapshot(&context(), rows(&[("one", true), ("two", true)])).iter().all(Mod::has_conflict));
    }

    #[test]
    fn confirming_enables_all_pending_mods_or_none() {
        for fails in ["", "skinB"] {
            let queue = Controller::new(Fake { fails, ..fake(&["body"], skins) });
            queue.request_all(vec![ask("skinA", true), ask("skinB", true)]);
            assert_eq!(queue.writes(), [""; 0]);
            let other = ToggleContext { game_id: "other".into(), ..context() };
            assert_eq!(queue.confirm(&other).unwrap().count, 0);
            let result = queue.confirm(&context());
            assert_eq!(result.is_ok(), fails.is_empty());
            if fails.is_empty() {
                assert_eq!(queue.enabled(), ["body", "skinA", "skinB"]);
            } else {
                assert_eq!(result.unwrap_err().to_string(), "disk full");
                assert_eq!(queue.enabled(), ["body"]);
                assert_eq!(queue.pending("game/operator"), ["skinA", "skinB"]);
            }
        }
    }

    #[test]
    fn requests_made_while_a_batch_runs_are_applied_together() {
        let gate = Some((Barrier::new(2), Barrier::new(2)));
        let queue = Controller::new(Fake { gate, ..fake(&[], |_, _| Vec::new()) });
        let (entered, leave) = queue.host.gate.as_ref().unwrap();
        thread::scope(|scope| {
            let first = scope.spawn(|| queue.one("first", true));
            entered.wait();
            let later = scope.spawn(|| queue.request_all(vec![ask("weapon", true), ask("outfit", false), ask("hair", true)]));
            while queue.queue_state(&context()).items.len() < 4 {
                thread::yield_now();
            }
            let busy = queue.one("weapon", false).unwrap_err();
            assert_eq!(error_code(&busy), Some(BUSY));
            leave.wait();
            assert!(first.join().unwrap().is_ok());
            assert!(later.join().unwrap().iter().all(Result::is_ok));
        });
        assert_eq!(*queue.host.commits.lock().unwrap(), [vec!["first"], vec!["outfit", "weapon", "hair"]], "disables go first, one commit");
        assert_eq!(queue.writes(), ["first+", "outfit-", "weapon+", "hair+"]);
        assert_eq!(queue.queue_state(&context()).items, []);
        let events = queue.host.events.lock().unwrap();
        let last = events.last().unwrap();
        let applied: Vec<_> = last.applied.iter().map(|item| (item.mod_name.as_str(), item.enable)).collect();
        assert_eq!(applied, [("weapon", true), ("outfit", false), ("hair", true)]);
        assert!(events.windows(2).all(|pair| pair[0].queue.version <= pair[1].queue.version));
    }

    #[test]
    fn a_failed_commit_fails_every_mod_of_its_batch() {
        let queue = Controller::new(Fake { fail_commit: true, ..fake(&[], |_, _| Vec::new()) });
        for result in queue.request_all(vec![ask("a", true), ask("b", true)]) {
            assert_eq!(result.unwrap_err().to_string(), "deploy failed");
        }
        assert_eq!(queue.queue_state(&context()).items, []);
    }

    #[test]
    fn a_mod_that_displaces_switches_off_what_it_overlaps() {
        fn pairs(enabled: &HashSet<String>, selected: &[String]) -> Vec<Conflict> {
            let mut found = Vec::new();
            for name in selected {
                let others: &[&str] = match name.as_str() {
                    "skinA" => &["body", "skinB"],
                    "skinB" => &["body", "skinA"],
                    _ => &[],
                };
                for other in others.iter().map(|other| (*other).to_owned()) {
                    if enabled.contains(&other) || selected.contains(&other) {
                        found.push(Conflict { mods: vec![name.clone(), other], ..Default::default() });
                    }
                }
            }
            found
        }
        let queue = Controller::new(fake(&["body", "hair", "voice"], pairs));
        assert_eq!(queue.one("skinB", true).unwrap().state, ToggleState::Pending, "a conflict waits without displace");
        let request = ToggleRequest { displace: true, ..ask("skinA", true) };
        let toggled = queue.request_all(vec![request]).pop().unwrap().unwrap();
        assert_eq!((toggled.state, toggled.displaced), (ToggleState::Applied, vec!["body".to_owned()]));
        assert_eq!(queue.writes(), ["body-", "skinA+"]);
        assert_eq!(queue.enabled(), ["hair", "skinA", "voice"]);
        let shown = queue.snapshot(&context(), rows(&[("body", false), ("skinA", true), ("skinB", false)]));
        assert!(!shown[2].pending_enabled);
    }

    #[test]
    fn a_panic_in_a_batch_leaves_the_queue_usable() {
        let queue = Controller::new(fake(&[], |_, _| Vec::new()));
        let broken = thread::scope(|scope| {
            scope.spawn(|| queue.request_all(vec![ask("a", true), ask("panics", true)])).join()
        });
        assert!(broken.is_err());
        assert_eq!(queue.queue_state(&context()).items, []);
        assert!(queue.one("panics-not", true).is_ok());
    }
}
