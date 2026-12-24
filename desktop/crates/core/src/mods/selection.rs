//! Switching Mods on and off, one batch at a time.
//!
//! A Mod that overlaps an enabled one waits as a *pending choice* until the user confirms it.
//! Pending choices are shared by every window; they never rename a folder or reload the game.
//!
//! Requests queue: a Mod takes one at a time, and those that arrive while a batch runs are applied
//! together afterwards. Renames stay in order, while refreshes, game reloads and Arknights
//! rebuilds run once per batch.

use std::any::Any;

use super::{conflicts::Conflict, library::Mod};
use crate::{overlay::helper::ReloadReport, prelude::*};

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
    /// Set while the batch still has to settle this result, see [`ToggleBatch::defer`].
    pub ticket: Option<Ticket>,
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
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// The Arknights service's own state between staging renames and deploying them.
    pub arknights: Option<Box<dyn Any + Send>>,
    settled: Vec<Option<Result<ReloadState>>>,
}

impl ToggleBatch {
    /// A place for a result that is known only at the end of the batch. Put the ticket into the
    /// [`Toggled`] and call [`settle`](Self::settle) from the batch's commit.
    pub fn defer(&mut self) -> Ticket {
        self.settled.push(None);
        Ticket(self.settled.len() - 1)
    }

    /// The switch behind the ticket went through with this reload, or failed after all.
    pub fn settle(&mut self, ticket: Ticket, result: Result<ReloadState>) {
        if let Some(place) = self.settled.get_mut(ticket.0) {
            *place = Some(result);
        }
    }

    /// A result in its final form, once the batch was committed.
    pub fn finish(&mut self, mut result: Toggled) -> Result<Toggled> {
        let ticket = result.ticket.take();
        if let Some(settled) = ticket.and_then(|ticket| self.settled.get_mut(ticket.0)?.take()) {
            result.reload = settled?;
        }
        Ok(result)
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
pub fn request(_request: ToggleRequest) -> Result<Toggled> {
    todo!()
}

/// Enables every pending Mod of a character in spite of its conflicts, all or none.
pub fn confirm(_context: &ToggleContext) -> Result<Confirmed> {
    todo!()
}

/// Pending Mods that were enabled together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Confirmed {
    pub count: usize,
    pub reload: ReloadState,
}

/// Marks conflicts and pending choices in a character's list.
pub fn snapshot(_context: &ToggleContext, _mods: Vec<Mod>) -> Vec<Mod> {
    todo!()
}

pub fn queue_state(_context: &ToggleContext) -> QueueState {
    todo!()
}
