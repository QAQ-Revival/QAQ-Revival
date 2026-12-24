//! The variables Mods remember: the browser of `qaqr-ui-extras` as a page.

use qaqr_ui::prelude::*;
use qaqr_ui_extras::persist::PersistBrowser;

use crate::registry::SettingsPart;

pub struct PersistPage(Entity<PersistBrowser>);

impl PersistPage {
    pub const FINDS: &[&str] =
        &["settings.persist.toggle", "settings.persist.storagePath", "settings.persist.exportLegacy"];

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self(cx.new(|cx| PersistBrowser::new(window, cx)))
    }
}

impl SettingsPart for PersistPage {}

impl Render for PersistPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w_full().child(self.0.clone())
    }
}
