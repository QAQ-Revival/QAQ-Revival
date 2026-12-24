//! The downloads page: posts of the archives and of GameBanana.

use qaqr_ui::prelude::*;

/// The page. The window keeps it alive while another page is shown.
pub struct DownloadsPage;

impl DownloadsPage {
    pub fn new(_: &mut Window, _: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for DownloadsPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
