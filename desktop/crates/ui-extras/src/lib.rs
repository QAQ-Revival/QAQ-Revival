//! The wish history and the 3D Mod preview.

use qaqr_ui::prelude::*;

/// The page. The window keeps it alive while another page is shown.
pub struct GachaPage;

impl GachaPage {
    pub fn new(_: &mut Window, _: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for GachaPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
