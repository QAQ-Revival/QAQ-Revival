//! The window over the game.

use qaqr_ui::prelude::*;

/// The page. The window keeps it alive while another page is shown.
pub struct OverlayView;

impl OverlayView {
    pub fn new(_: &mut Window, _: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for OverlayView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
