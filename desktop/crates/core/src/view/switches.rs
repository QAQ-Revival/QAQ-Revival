//! The switches of a page that are still being carried out.
//!
//! A card shows what the user asked for at once and goes back when the service refuses. A Mod
//! takes one request at a time: another click meanwhile only changes what is wanted, and the
//! request for that follows when the first one is answered.

use std::collections::HashMap;

use super::loaders::LoaderFilter;
use crate::mods::{
    library::Mod,
    selection::{QueueState, QueuedToggle, ToggleState, Toggled},
};

#[derive(Clone, Copy, Debug)]
struct Running {
    sent: bool,
    wanted: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Switches {
    /// The version of `queued`, none before the first list.
    version: Option<u64>,
    /// Switches that wait in the service, also those of other windows.
    queued: HashMap<String, bool>,
    /// Requests of this page without an answer.
    running: HashMap<String, Running>,
}

/// How the switch of a Mod looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SwitchState {
    pub on: bool,
    /// Its folder is not renamed yet.
    pub running: bool,
    /// Waits for the user to confirm its conflicts.
    pub pending: bool,
    /// Its loader is off, so it is off among all Mods whatever its own switch says.
    pub dormant: bool,
}

impl Switches {
    /// What was asked for a Mod and is not done yet.
    pub fn wanted(&self, name: &str) -> Option<bool> {
        self.running.get(name).map(|running| running.wanted).or_else(|| self.queued.get(name).copied())
    }

    pub fn state(&self, item: &Mod, loaders: &LoaderFilter) -> SwitchState {
        if loaders.is_dormant(item.loader.as_deref().unwrap_or_default()) {
            return SwitchState { dormant: true, ..Default::default() };
        }
        let wanted = self.wanted(&item.name);
        SwitchState {
            on: wanted.unwrap_or(item.enabled || item.pending_enabled),
            running: wanted.is_some(),
            pending: item.pending_enabled && wanted.is_none(),
            dormant: false,
        }
    }

    /// Asks for a state. True when a request has to be sent now, false when one is on its way or
    /// waits in the service for another window.
    pub fn request(&mut self, name: &str, enable: bool) -> bool {
        if let Some(running) = self.running.get_mut(name) {
            running.wanted = enable;
            return false;
        }
        if self.queued.contains_key(name) {
            return false;
        }
        self.running.insert(name.into(), Running { sent: enable, wanted: enable });
        true
    }

    /// A request was answered. Returns the state to ask for next when the user wants another one
    /// by now; a refusal ends it.
    pub fn answered(&mut self, name: &str, accepted: bool) -> Option<bool> {
        let running = self.running.remove(name)?;
        self.queued.remove(name);
        (accepted && running.wanted != running.sent).then_some(running.wanted)
    }

    /// Takes the queue of the service unless a newer one is known.
    pub fn accept(&mut self, queue: QueueState) {
        if self.version.is_some_and(|version| queue.version < version) {
            return;
        }
        self.version = Some(queue.version);
        self.queued = queue.items.into_iter().map(|item| (item.mod_name, item.enable)).collect();
    }
}

fn set(mods: &mut [Mod], name: &str, enabled: Option<bool>, pending: bool) {
    if let Some(item) = mods.iter_mut().find(|item| item.name == name) {
        item.enabled = enabled.unwrap_or(item.enabled);
        item.pending_enabled = pending;
    }
}

/// Carries a finished switch over to a list before it is read again.
pub fn apply(mods: &mut [Mod], name: &str, enable: bool, toggled: &Toggled) {
    match toggled.state {
        ToggleState::Applied | ToggleState::AlreadyInState => set(mods, name, Some(enable), false),
        ToggleState::Pending => set(mods, name, None, true),
        ToggleState::PendingCanceled => set(mods, name, None, false),
    }
    for name in &toggled.displaced {
        set(mods, name, Some(false), false);
    }
}

/// The same for the switches a finished batch reports.
pub fn apply_batch(mods: &mut [Mod], applied: &[QueuedToggle]) {
    for item in applied {
        set(mods, &item.mod_name, Some(item.enable), false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(state: ToggleState) -> Toggled {
        let mut toggled = Toggled::default();
        toggled.state = state;
        toggled
    }
    use crate::view::{loaders::tests::loader, mod_list::tests::item};

    fn queue(version: u64, items: &[(&str, bool)]) -> QueueState {
        let items = items.iter().map(|(name, enable)| QueuedToggle { mod_name: (*name).into(), enable: *enable });
        QueueState { version, items: items.collect() }
    }

    #[test]
    fn a_second_click_is_sent_after_the_first_answer() {
        let mut switches = Switches::default();
        let (mods, loaders) = ([item("a", false)], LoaderFilter::default());
        assert!(switches.request("a", true));
        assert_eq!(switches.state(&mods[0], &loaders), SwitchState { on: true, running: true, ..Default::default() });
        assert!(!switches.request("a", false));
        assert!(!switches.state(&mods[0], &loaders).on);
        assert_eq!(switches.answered("a", true), Some(false));
        assert!(switches.request("a", false));
        assert_eq!(switches.answered("a", true), None);
        assert_eq!(switches.state(&mods[0], &loaders), SwitchState::default());
    }

    #[test]
    fn a_refusal_puts_the_card_back() {
        let mut switches = Switches::default();
        assert!(switches.request("a", true));
        assert!(!switches.request("a", false));
        assert_eq!(switches.answered("a", false), None);
        assert_eq!(switches.wanted("a"), None);
    }

    #[test]
    fn switches_of_other_windows_show_and_an_old_queue_does_not() {
        let mut switches = Switches::default();
        switches.accept(queue(4, &[("a", true)]));
        switches.accept(queue(3, &[]));
        assert_eq!(switches.wanted("a"), Some(true));
        assert!(!switches.request("a", false));
        switches.accept(queue(5, &[]));
        assert_eq!(switches.wanted("a"), None);
        // An own request stays until its answer although the queue already dropped it.
        assert!(switches.request("b", true));
        switches.accept(queue(6, &[]));
        assert_eq!(switches.wanted("b"), Some(true));
    }

    #[test]
    fn answers_change_the_list_before_it_is_read_again() {
        let mut mods = [item("a", false), item("b", true), item("c", false)];
        let mut toggled = Toggled::default();
        toggled.displaced = vec!["b".into()];
        apply(&mut mods, "a", true, &toggled);
        assert_eq!(mods.each_ref().map(|item| item.enabled), [true, false, false]);
        apply(&mut mods, "c", true, &answer(ToggleState::Pending));
        assert!(mods[2].pending_enabled && !mods[2].enabled);
        apply(&mut mods, "c", false, &answer(ToggleState::PendingCanceled));
        assert!(!mods[2].pending_enabled);
        mods[0].loader = Some("eff".into());
        let loaders = LoaderFilter { loaders: vec![loader("eff", false, false)], filter: String::new() };
        assert!(Switches::default().state(&mods[0], &loaders).dormant);
    }
}
