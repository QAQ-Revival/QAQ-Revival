//! The presets page.

use qaqr_ui::prelude::*;

/// The page. The window keeps it alive while another page is shown.
pub struct PresetsPage;

impl PresetsPage {
    pub fn new(_: &mut Window, _: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for PresetsPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
