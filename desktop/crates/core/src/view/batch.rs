//! The batch panels of developer mode: how a run is going and what it found.

use std::collections::BTreeSet;

use super::publish::LogLine;
use crate::{
    api::characters::LocalMod,
    developer::{
        LogLevel,
        cloud::{BatchFailure, BatchUpdate, CloudItem},
    },
    prelude::*,
};

/// The state the script reports for a Mod that is in the cloud and not on the market.
const PENDING: &str = "待发布";

impl CloudItem {
    /// In the cloud, but not published yet.
    pub fn is_pending(&self) -> bool {
        self.status == PENDING
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatchResult {
    pub success: u32,
    pub errors: u32,
    pub failures: Vec<BatchFailure>,
}

/// One run of `batch_cloud_ops.py`, built up from what it reports.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatchState {
    pub running: bool,
    pub current: u32,
    pub total: u32,
    pub message: String,
    pub logs: Vec<LogLine>,
    pub result: Option<BatchResult>,
    /// The Mods a comparison or a check of links found.
    pub items: Option<Vec<CloudItem>>,
    /// Published Mods whose folder is gone.
    pub ghosts: Option<Vec<CloudItem>>,
}

impl BatchState {
    /// Begins a run. What an earlier one found stays, its result does not.
    pub fn start(&mut self, message: impl Into<String>, keep_logs: bool) {
        (self.running, self.current, self.total, self.message) = (true, 0, 0, message.into());
        self.result = None;
        if !keep_logs {
            self.logs.clear();
        }
    }

    pub fn log(&mut self, message: impl Into<String>, level: LogLevel) {
        self.logs.push(LogLine { message: message.into(), level });
    }

    /// The run did not start or was given up.
    pub fn stop(&mut self, error: Option<String>) {
        self.running = false;
        if let Some(error) = error {
            self.log(error, LogLevel::Error);
        }
    }

    pub fn progress(&mut self, current: u32, total: u32, message: impl Into<String>) {
        (self.current, self.total, self.message) = (current, total, message.into());
    }

    /// From 0 to 1, nothing before the length of the run is known.
    pub fn fraction(&self) -> Option<f32> {
        (self.total > 0).then(|| (self.current as f32 / self.total as f32).min(1.))
    }

    pub fn apply(&mut self, update: BatchUpdate) {
        match update {
            BatchUpdate::Progress { current, total, message } => self.progress(current, total, message),
            BatchUpdate::Log { message, level } => self.log(message, level),
            BatchUpdate::Items { ghosts: true, items } => self.ghosts = Some(items),
            BatchUpdate::Items { ghosts: false, items } => self.items = Some(items),
            BatchUpdate::Result { success, errors, failures } => self.result = Some(BatchResult { success, errors, failures }),
            BatchUpdate::Finished { exit_code } => {
                self.running = false;
                if exit_code != 0 && self.result.is_none() {
                    let error = t!("market.cloud.processExited", exitCode = exit_code);
                    let failures = vec![BatchFailure { error, ..Default::default() }];
                    self.result = Some(BatchResult { success: 0, errors: 1, failures });
                }
            }
        }
    }

    pub fn log_text(&self) -> String {
        self.logs.iter().map(|line| line.message.as_str()).collect::<Vec<_>>().join("\n")
    }
}

/// Which of the Mods to repair again: those the result names, or all when it names none of them.
pub fn failed_items(repaired: &[CloudItem], result: &BatchResult) -> Vec<CloudItem> {
    let failed: BTreeSet<(&str, &str)> =
        result.failures.iter().map(|failure| (failure.char.as_str(), failure.name.as_str())).collect();
    let matched: Vec<_> =
        repaired.iter().filter(|item| failed.contains(&(item.char.as_str(), item.name.as_str()))).cloned().collect();
    if matched.is_empty() { repaired.to_vec() } else { matched }
}

/// Everything the link check shows, as text for a message to somebody.
pub fn link_report(game_id: &str, state: &BatchState, repaired: &[CloudItem]) -> String {
    let item = |item: &CloudItem| format!("[{}] {} ID:{} {}", item.char, item.name, item.id, item.reason).trim_end().to_owned();
    let game_id = if game_id.is_empty() { "endfield" } else { game_id };
    let mut lines = vec![t!("market.links.title"), t!("market.cloud.gameLabel", gameId = game_id)];
    if !state.message.is_empty() {
        let status = if state.total > 0 { format!("{}/{}", state.current, state.total) } else { String::new() };
        lines.push(t!("market.links.copyProgress", message = state.message, status = status));
    }
    if let Some(items) = &state.items {
        lines.push(t!("market.links.copyBrokenCount", brokenItemsCount = items.len()));
        lines.extend(items.iter().map(item));
    }
    if !repaired.is_empty() {
        lines.push(t!("market.links.copyPendingCount", lastFixItemsCount = repaired.len()));
        lines.extend(repaired.iter().map(|repaired| item(&CloudItem { reason: String::new(), ..repaired.clone() })));
    }
    if let Some(items) = &state.ghosts {
        lines.push(t!("market.links.copyOrphanCount", ghostItemsCount = items.len()));
        lines.extend(items.iter().map(item));
    }
    if let Some(result) = &state.result {
        lines.push(t!("market.links.copyFixResult", success = result.success, errors = result.errors));
        lines.extend(result.failures.iter().map(|failure| {
            let character = if failure.char.is_empty() { String::new() } else { format!("[{}] ", failure.char) };
            t!("market.links.copyFailure", status = character, mod = failure.name, error = failure.error)
        }));
    }
    if !state.logs.is_empty() {
        lines.push(t!("market.links.copyLogsHeading"));
        lines.push(state.log_text());
    }
    lines.join("\n")
}

/// The Mods to upload. Everything is chosen until the user leaves something out, also what
/// appears later.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModChoice {
    /// The scripts know a Mod by its folder's name only, so Mods of one name go together.
    left_out: BTreeSet<String>,
}

impl ModChoice {
    pub fn contains(&self, local: &LocalMod) -> bool {
        !self.left_out.contains(&local.folder_name)
    }
    pub fn is_all(&self) -> bool {
        self.left_out.is_empty()
    }
    pub fn toggle(&mut self, local: &LocalMod) {
        if !self.left_out.remove(&local.folder_name) {
            self.left_out.insert(local.folder_name.clone());
        }
    }
    pub fn choose_all(&mut self) {
        self.left_out.clear();
    }
    /// Leaves out all of these, or none of them when none is chosen.
    pub fn toggle_group<'a>(&mut self, group: impl Iterator<Item = &'a LocalMod> + Clone) {
        let any = group.clone().any(|local| self.contains(local));
        for local in group {
            if any {
                self.left_out.insert(local.folder_name.clone());
            } else {
                self.left_out.remove(&local.folder_name);
            }
        }
    }
    pub fn chosen<'a>(&'a self, mods: &'a [LocalMod]) -> impl Iterator<Item = &'a LocalMod> {
        mods.iter().filter(|local| self.contains(local))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u64, char: &str, name: &str) -> CloudItem {
        CloudItem { id, char: char.into(), name: name.into(), ..Default::default() }
    }

    #[test]
    fn a_run_without_a_result_fails_with_its_exit_code() {
        let mut state = BatchState::default();
        state.start("starting", false);
        state.apply(BatchUpdate::Progress { current: 3, total: 4, message: "c".into() });
        state.apply(BatchUpdate::Items { ghosts: true, items: vec![item(1, "a", "b")] });
        assert_eq!(state.fraction(), Some(0.75));
        state.apply(BatchUpdate::Finished { exit_code: 2 });
        assert_eq!((state.running, state.result.as_ref().map(|result| result.errors)), (false, Some(1)));
        assert_eq!(state.ghosts.as_ref().map(Vec::len), Some(1));

        state.start("again", true);
        assert_eq!((state.result.as_ref(), state.fraction()), (None, None));
        state.apply(BatchUpdate::Result { success: 5, errors: 0, failures: Vec::new() });
        state.apply(BatchUpdate::Finished { exit_code: 1 });
        assert_eq!(state.result.map(|result| result.success), Some(5));
    }

    #[test]
    fn only_what_failed_is_repaired_again() {
        let repaired = [item(1, "A", "x"), item(2, "B", "x")];
        let failure = |char: &str| BatchFailure { char: char.into(), name: "x".into(), error: "e".into() };
        let mut result = BatchResult { errors: 1, failures: vec![failure("B")], ..Default::default() };
        assert_eq!(failed_items(&repaired, &result), [item(2, "B", "x")]);
        result.failures = vec![failure("C")];
        assert_eq!(failed_items(&repaired, &result).len(), 2);
    }

    #[test]
    fn a_choice_starts_with_everything() {
        let local = |character: &str, folder: &str| LocalMod {
            character_name: character.into(),
            mod_name: folder.trim_start_matches("DISABLED_").into(),
            folder_name: folder.into(),
            mod_id: None,
        };
        let mods = [local("A", "x"), local("A", "DISABLED_y"), local("B", "x")];
        let mut choice = ModChoice::default();
        choice.toggle(&mods[1]);
        assert_eq!(choice.chosen(&mods).count(), 2);
        choice.toggle(&mods[0]);
        assert_eq!(choice.chosen(&mods).count(), 0);
        choice.toggle_group(mods[..2].iter());
        assert!(choice.is_all());
        choice.toggle_group(mods[..2].iter());
        assert!(!choice.contains(&mods[2]));
    }
}
