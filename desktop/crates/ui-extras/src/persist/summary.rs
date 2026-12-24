//! The remembered values of one Mod, for its details.

use qaqr_core::{
    api::presets::{ModStates, persist_bridge_mod},
    task,
};
use qaqr_ui::prelude::*;

use super::{PersistTarget, open_manager, variables};

/// A section of a Mod's details. It draws nothing when there is nothing to say. Leave it out for
/// Mods of companion loaders and for Unreal packages, which have no variables.
pub struct PersistSummary {
    target: PersistTarget,
    found: Option<Result<ModStates, SharedString>>,
    reading: Option<Task<()>>,
}

impl PersistSummary {
    pub fn new(target: PersistTarget, cx: &mut Context<Self>) -> Self {
        let mut this = Self { target, found: None, reading: None };
        this.read(cx);
        this
    }

    pub fn set_target(&mut self, target: PersistTarget, cx: &mut Context<Self>) {
        if self.target != target {
            self.target = target;
            self.found = None;
            self.read(cx);
            cx.notify();
        }
    }

    /// True while there is nothing to draw. Leave it out of a column with gaps then, and observe it.
    pub fn is_empty(&self) -> bool {
        match &self.found {
            None => true,
            Some(Ok(states)) => !states.list.game.enabled && states.list.entries.is_empty(),
            Some(Err(_)) => false,
        }
    }

    /// Reads the values again, for a page that knows the game was running meanwhile.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.read(cx);
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let PersistTarget { game_id, character, name } = self.target.clone();
        self.reading = Some(cx.spawn(async move |this, cx| {
            let found = task::attempt(move || persist_bridge_mod(&game_id, &character, &name, false)).await;
            let _ = this.update(cx, |this, cx| {
                this.found = Some(found.map_err(|error| format!("{error:#}").into()));
                cx.notify();
            });
        }));
    }
}

impl Render for PersistSummary {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let Some(found) = self.found.as_ref().filter(|_| !self.is_empty()) else { return div() };
        let target = self.target.clone();
        let section = div().flex().flex_col().gap(px(8.)).child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1().text_size(text::SMALL).text_color(tokens.fg2).child(t!("mods.persist.title")))
                .child(
                    Button::new("manage", t!("mods.persist.openManager"))
                        .ghost()
                        .small()
                        .on_click(move |_, _, cx| open_manager(target.clone(), cx)),
                ),
        );
        match found {
            Err(error) => section.child(
                InlineError::new(error.clone()).on_retry({
                    let this = cx.entity().downgrade();
                    move |_, cx| {
                        let _ = this.update(cx, |this, cx| this.read(cx));
                    }
                }),
            ),
            Ok(states) => {
                let state = if states.list.game.enabled { "enabledForGame" } else { "disabledForGame" };
                let status = t!(format!("mods.persist.{state}"));
                let count = states.list.entries.len();
                let text = t!("mods.persist.configurationCount", status = status, entriesCount = count);
                let scripts: Vec<_> = states
                    .list
                    .entries
                    .iter()
                    .map(|entry| variables::script(entry, count == 1, None, &tokens).into_any_element())
                    .collect();
                section.child(div().text_size(text::SMALL).text_color(tokens.fg3).child(text)).when(count > 0, |section| {
                    section.child(Disclosure::new("variables", t!("mods.persist.viewVariables")).children(scripts))
                })
            }
        }
    }
}
