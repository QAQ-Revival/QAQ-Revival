//! Both windows inside an ordinary one with a picture behind them, to look at them without a game.
//! A blur drawn here stands in for the one Windows draws.

use std::path::PathBuf;

use qaqr_core::overlay::window::{self as rules, Mode, Panel, Request};
use qaqr_ui::prelude::*;

use crate::{side::SideView, state::OverlayState, view::OverlayView};

pub struct Stage {
    picture: PathBuf,
    state: Entity<OverlayState>,
    main: Entity<OverlayView>,
    side: Entity<SideView>,
    _requests: Task<()>,
}

pub(crate) struct Current {
    pub window: AnyWindowHandle,
    pub side: Entity<SideView>,
}

impl Global for Current {}

impl Stage {
    pub fn new(picture: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.new(OverlayState::new);
        let main = cx.new(|cx| OverlayView::new(state.clone(), window, cx));
        let side = cx.new(|cx| SideView::new(state.clone(), window, cx));
        cx.set_global(Current { window: window.window_handle(), side: side.clone() });
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let mut requests = rules::REQUESTS.stream();
        let requests = cx.spawn_in(window, async move |this, cx| {
            while let Some(request) = requests.next().await {
                let _ = this.update_in(cx, |this: &mut Self, window, cx| match request {
                    Request::HideSide => this.side.update(cx, |side, cx| side.hidden(cx)),
                    Request::Hide { .. } => {
                        this.side.update(cx, |side, cx| side.hidden(cx));
                        this.main.update(cx, |main, cx| main.hidden(window, cx));
                    }
                    Request::Show(_) => this.main.update(cx, |main, cx| main.shown(window, cx)),
                    _ => cx.notify(),
                });
            }
        });
        // The games are read first, or the wrong library would be made.
        let session = cx.session();
        let shown = std::cell::Cell::new(false);
        cx.observe_in(&session, window, move |this: &mut Self, session, window, cx| {
            if session.read(cx).is_loaded() && !shown.replace(true) {
                this.main.update(cx, |main, cx| main.shown(window, cx));
            }
        })
        .detach();
        Self { picture, state, main, side, _requests: requests }
    }
}

fn pane(content: impl IntoElement, width: f64, height: Pixels, cx: &App) -> Div {
    let tokens = cx.tokens();
    div()
        .w(px(width as f32))
        .h(height)
        .flex_none()
        .rounded(px(8.))
        .overflow_hidden()
        .shadow(tokens.shadow_popover())
        .when(tokens.effects, |pane| pane.backdrop_blur(px(30.)))
        .child(content)
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wanted = match rules::wanted_mode() {
            Mode::Classic => px(720.),
            Mode::Library => px(910.),
        };
        let height = wanted.min(window.viewport_size().height - px(40.));
        let side = self.state.read(cx).side().map(|panel: Panel| {
            pane(self.side.clone(), rules::side_width(panel), height, cx)
        });
        div()
            .size_full()
            .relative()
            .child(div().absolute().inset_0().child(Picture::file(self.picture.clone()).focus(0.5, 0.2)))
            .child(
                div()
                    .absolute()
                    .top(px(20.))
                    .right(px(10.))
                    .flex()
                    .gap(px(8.))
                    .children(side)
                    .child(pane(self.main.clone(), 420., height, cx)),
            )
    }
}
