//! What the character on screen wears.

use qaqr_core::overlay::window::Panel;
use qaqr_ui::prelude::*;

use crate::{
    characters::{self, Characters},
    chrome::{self, BUTTON},
    state::OverlayState,
    window::show_side,
};

pub struct ModsPage {
    state: Entity<OverlayState>,
    characters: Entity<Characters>,
    faces: ScrollHandle,
}

impl ModsPage {
    pub fn new(state: Entity<OverlayState>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let characters = cx.new(|cx| Characters::new(state.clone(), cx));
        cx.observe(&characters, |_, _, cx| cx.notify()).detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self { state, characters, faces: ScrollHandle::new() }
    }

    fn toggle_characters(&mut self, cx: &mut Context<Self>) {
        if self.state.read(cx).side() == Some(Panel::Characters) {
            qaqr_core::overlay::window::close_side();
            return;
        }
        let characters = self.characters.clone();
        show_side(Panel::Characters, move |side, window, cx| side.show_characters(characters, window, cx), cx);
    }
}

impl Render for ModsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = cx.session().read(cx).game().map(|game| game.name.clone()).unwrap_or_default();
        let note = self.state.read(cx).activity_text();
        let all = IconButton::new("characters", Lucide::LayoutGrid, t!("overlay.characters.menu"))
            .size(BUTTON)
            .active(self.state.read(cx).side() == Some(Panel::Characters))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_characters(cx)));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(chrome::header(div(), name.into(), note.into(), &self.state, cx))
            .child(characters::strip(&self.characters, &self.faces, all, cx))
    }
}
