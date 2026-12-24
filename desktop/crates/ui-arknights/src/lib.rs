//! The Arknights library: operators by part, stories, name cards, previews.

use qaqr_ui::prelude::*;

/// The page. The window keeps it alive while another page is shown.
pub struct ArknightsPage;

impl ArknightsPage {
    pub fn new(_: &mut Window, _: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for ArknightsPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
