//! The remembered values of one Mod, for its details.

use super::PersistTarget;
use qaqr_ui::prelude::*;

/// A section of a Mod's details. It draws nothing when there is nothing to say. Leave it out for
/// Mods of companion loaders and for Unreal packages, which have no variables.
pub struct PersistSummary {
    target: PersistTarget,
}

impl PersistSummary {
    pub fn new(target: PersistTarget, _: &mut Context<Self>) -> Self {
        Self { target }
    }

    pub fn set_target(&mut self, target: PersistTarget, cx: &mut Context<Self>) {
        if self.target != target {
            self.target = target;
            cx.notify();
        }
    }
}

impl Render for PersistSummary {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
