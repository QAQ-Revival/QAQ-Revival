//! Who works on the library or the loader, and what the last deployment came to.

use std::{
    collections::HashSet,
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
    thread::{self, ThreadId},
    time::Instant,
};

use super::{SyncState, deploying::LastReports};
use crate::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Holder {
    #[default]
    Nobody,
    /// Something the user asked for. Another request is refused meanwhile.
    Operation,
    /// The manager following changes to files. It is short: requests wait for it.
    Upkeep,
}

#[derive(Default)]
pub(super) struct State {
    holder: Holder,
    /// The thread that follows changes, which must not wait for itself.
    follower: Option<ThreadId>,
    /// Files changed during an operation. They are deployed when it ends.
    pub pending: bool,
    pub sync: Option<SyncState>,
    /// What the last deployment was made of.
    pub signature: String,
    pub reports: Option<LastReports>,
    /// Libraries that have a folder for every operator.
    pub initialized: HashSet<PathBuf>,
    /// An older library is being brought over. Everything else is refused.
    pub bringing: bool,
    pub bring_error: String,
    pub bring_failed: Option<Instant>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static CHANGED: Condvar = Condvar::new();

pub(super) fn with<R>(action: impl FnOnce(&mut State) -> R) -> R {
    action(lock().get_or_insert_default())
}

fn lock() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Waits until `ready` says so, and runs `action` before anyone else gets to the state.
fn when<R>(ready: impl Fn(&State) -> bool, action: impl FnOnce(&mut State) -> R) -> R {
    let mut state = CHANGED
        .wait_while(lock(), |state| !ready(state.get_or_insert_default()))
        .unwrap_or_else(PoisonError::into_inner);
    action(state.get_or_insert_default())
}

pub(super) fn is_busy() -> bool {
    with(|state| state.bringing || state.holder == Holder::Operation)
}

/// Permission to work on the library, until it is dropped.
pub(super) struct Busy(());

impl Busy {
    fn take(holder: Holder) -> Option<Self> {
        let own = thread::current().id();
        when(
            |state| state.holder != Holder::Upkeep || state.follower == Some(own),
            |state| {
                let free = state.holder == Holder::Nobody && !state.bringing;
                if free {
                    state.holder = holder;
                    state.follower = (holder == Holder::Upkeep).then_some(own);
                }
                // Not `then_some`: one that is made is also dropped, which takes the lock again.
                free.then(|| Self(()))
            },
        )
    }

    /// Fails at once while another operation is going on.
    pub fn operation() -> Result<Self> {
        Self::take(Holder::Operation).with_context(|| t!("arknights.errors.busy"))
    }

    /// Nothing while an operation is going on.
    pub fn upkeep() -> Option<Self> {
        Self::take(Holder::Upkeep)
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        let pending = with(|state| {
            state.holder = Holder::Nobody;
            std::mem::take(&mut state.pending)
        });
        CHANGED.notify_all();
        if pending && !thread::panicking() {
            super::on_mods_changed(super::GAME);
        }
    }
}

/// Marks that an older library is being brought over. False when that is going on already.
pub(super) fn start_bringing() -> bool {
    with(|state| {
        let first = !state.bringing;
        if first {
            state.bringing = true;
            state.bring_error.clear();
        }
        first
    })
}

pub(super) fn wait_for_operations() {
    when(|state| state.holder == Holder::Nobody, |_| ());
}

pub(super) fn stop_bringing(error: Option<&Error>) {
    with(|state| {
        state.bringing = false;
        state.signature.clear();
        state.reports = None;
        if let Some(error) = error {
            state.bring_error = error.to_string();
            state.bring_failed = Some(Instant::now());
            let error = t!("arknights.errors.layout", error = error);
            state.sync = Some(SyncState { error: Some(error), ..SyncState::default() });
        }
    });
    CHANGED.notify_all();
}

pub(super) fn wait_for_library() {
    when(|state| !state.bringing, |_| ());
}
