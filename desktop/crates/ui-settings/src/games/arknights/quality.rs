//! How sharp the pictures of Arknights and of its Mods are drawn.

use qaqr_core::{
    api::arknights::{LaunchOption, QualityChange, QualityRequest, QualityState, arknights_quality},
    task,
};
use qaqr_ui::prelude::*;

use super::{OptionRow, StartOption};
use crate::{
    registry::{Head, SettingsPart, groups},
    status::{Acting, Acts, Status, act},
};

pub struct QualityPage {
    status: Entity<Status<QualityState>>,
    original: Entity<OptionRow>,
    acting: Acting,
}

impl Acts for QualityPage {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

impl QualityPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let original = StartOption::Option(LaunchOption::OriginalHd);
        Self {
            status: Status::new(&[], || arknights_quality(&QualityRequest::default()), window, cx),
            original: cx.new(|cx| OptionRow::new(original, window, cx)),
            acting: Acting::default(),
        }
    }

    fn switch(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let request = QualityRequest { change: Some(QualityChange::Global { enabled }), ..Default::default() };
        let done = |page: &mut Self, state, cx: &mut Context<Self>| {
            page.status.update(cx, |status, cx| status.publish(state, cx));
        };
        act(self, "switch", task::attempt(move || arknights_quality(&request)), done, cx);
    }
}

impl SettingsPart for QualityPage {
    fn head(&mut self, head: Head, _: &mut Window, _: &mut Context<Self>) -> Head {
        head.description(t!("arknights.settings.readOnly"))
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.acting.clear();
        self.status.update(cx, |status, cx| status.show(shown, cx));
        self.original.update(cx, |row, cx| row.show(shown, cx));
    }
}

impl Render for QualityPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.status.read(cx);
        let (known, failure) = (status.value().is_some(), status.failure());
        let enabled = status.value().is_some_and(|state| state.quality.enabled);
        // The game's own art is enhanced only while anything is.
        self.original.update(cx, |row, cx| row.lock(!enabled, cx));
        groups().children(self.acting.notice()).children(failure).child(
            SettingGroup::new("")
                .child(
                    SettingRow::new("global", t!("arknights.quality.global"))
                        .description(t!("arknights.quality.description"))
                        .control(
                            Switch::new("global", enabled)
                                .disabled(!known || self.acting.is_busy())
                                .on_change(cx.listener(|page, on: &bool, _, cx| page.switch(*on, cx))),
                        ),
                )
                .child(self.original.clone()),
        )
    }
}
