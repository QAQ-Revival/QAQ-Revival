use qaqr_ui::prelude::*;
use qaqr_ui_extras::efmr_diagnostics::DiagnosticsPanel;

use super::state::{Efmr, unavailable};
use crate::registry::{Head, SettingsPart, groups};

pub struct DiagnosticsPage {
    efmr: Entity<Efmr>,
    panel: Entity<DiagnosticsPanel>,
}

impl DiagnosticsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { efmr: Efmr::of(window, cx), panel: DiagnosticsPanel::shared(cx) }
    }
}

impl SettingsPart for DiagnosticsPage {
    fn head(&mut self, head: Head, _: &mut Window, _: &mut Context<Self>) -> Head {
        head.description(t!("desktop.efmr.diagnostics.summary"))
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.efmr.update(cx, |efmr, cx| efmr.show(shown, cx));
        if shown {
            self.panel.update(cx, |panel, cx| panel.refresh(cx));
        }
    }
}

impl Render for DiagnosticsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(instead) = unavailable(&self.efmr, |_| true, cx) {
            return groups().child(instead);
        }
        groups().child(self.panel.clone())
    }
}
