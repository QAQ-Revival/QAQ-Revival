//! Settings of the program and of each game.

use qaqr_ui::prelude::*;

/// The page. The window keeps it alive while another page is shown.
pub struct SettingsPage;

impl SettingsPage {
    pub fn new(_: &mut Window, _: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
