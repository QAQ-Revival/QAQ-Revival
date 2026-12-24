//! The panel left of the window: the details of a Mod, or all characters.

use std::time::Duration;

use qaqr_core::{
    overlay::window::{self as rules, Pane, Panel},
    task,
};
use qaqr_ui::prelude::*;
use qaqr_ui_library::mods::{CharacterMods, ModDetails};

use crate::{
    characters::{CharacterPicker, Characters},
    state::OverlayState,
    view::{edge, glass},
    window::watch_activation,
};

/// Time between two sizes while the edge is dragged.
const RESIZE_PAUSE: Duration = Duration::from_millis(30);

#[derive(Default)]
enum Content {
    #[default]
    Empty,
    Details {
        of: EntityId,
        panel: Entity<ModDetails>,
    },
    Characters(Entity<CharacterPicker>),
}

pub struct SideView {
    state: Entity<OverlayState>,
    content: Content,
    focus: FocusHandle,
    dragging: bool,
    /// The width the pointer asks for, until it was carried out.
    wanted: Option<f64>,
    resizing: Option<Task<()>>,
}

impl SideView {
    pub fn new(state: Entity<OverlayState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        watch_activation(Pane::Side, window, cx);
        Self {
            state,
            content: Content::default(),
            focus: cx.focus_handle(),
            dragging: false,
            wanted: None,
            resizing: None,
        }
    }

    /// What the panel shows. Each has its own width.
    pub fn panel(&self) -> Panel {
        match self.content {
            Content::Characters(_) => Panel::Characters,
            _ => Panel::Detail,
        }
    }

    pub fn show_details(&mut self, mods: &Entity<CharacterMods>, window: &mut Window, cx: &mut Context<Self>) {
        let is_shown = matches!(&self.content, Content::Details { of, .. } if *of == mods.entity_id());
        if !is_shown {
            let panel = cx.new(|cx| ModDetails::new(mods, window, cx));
            self.content = Content::Details { of: mods.entity_id(), panel };
        }
        self.shown(cx);
    }

    pub fn show_characters(&mut self, characters: Entity<Characters>, window: &mut Window, cx: &mut Context<Self>) {
        self.content = Content::Characters(cx.new(|cx| CharacterPicker::new(characters, cx)));
        window.on_next_frame(qaqr_ui::field::focus_search);
        self.shown(cx);
    }

    fn shown(&mut self, cx: &mut Context<Self>) {
        let panel = self.panel();
        self.state.update(cx, |state, cx| state.set_side(Some(panel), cx));
        cx.notify();
    }

    /// The panel was hidden. What it showed is let go, so that nothing in it works on unseen.
    pub fn hidden(&mut self, cx: &mut Context<Self>) {
        self.content = Content::Empty;
        self.dragging = false;
        self.state.update(cx, |state, cx| state.set_side(None, cx));
        cx.notify();
    }

    fn resize(&mut self, width: f64, cx: &mut Context<Self>) {
        self.wanted = Some(width);
        if self.resizing.is_some() {
            return;
        }
        self.resizing = Some(cx.spawn(async move |this, cx| {
            while let Ok(Some(width)) = this.update(cx, |this, _| this.wanted.take()) {
                if let Err(error) = task::attempt(move || rules::resize_side(width)).await {
                    log::error!("side panel: {error:#}");
                    break;
                }
                cx.background_executor().timer(RESIZE_PAUSE).await;
            }
            let _ = this.update(cx, |this, _| this.resizing = None);
        }));
    }

    /// The edge that is dragged to make the panel wider.
    fn handle(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let dragging = self.dragging;
        div()
            .id("edge")
            .group("edge")
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(px(8.))
            .flex()
            .items_center()
            .cursor(CursorStyle::ResizeLeftRight)
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.dragging = true;
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                div()
                    .ml(px(2.))
                    .w(px(3.))
                    .h(px(36.))
                    .rounded_full()
                    .bg(if dragging { tokens.accent } else { transparent_black() })
                    .group_hover("edge", |style| style.bg(tokens.accent)),
            )
    }

    /// Follows the pointer while the edge is dragged, also outside of the panel.
    fn follow_pointer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        canvas(
            |_, _, _| (),
            move |panel, (), window, _| {
                let moved = view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        // The right edge stays, and the content is drawn at the window's own scale.
                        let width = f64::from(f32::from(panel.right() - event.position.x));
                        moved.update(cx, |view, cx| view.resize(width * rules::scale(), cx));
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        view.update(cx, |view, cx| {
                            view.dragging = false;
                            cx.notify();
                        });
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

impl Render for SideView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.content {
            Content::Empty => div().into_any_element(),
            Content::Details { panel, .. } => panel.clone().into_any_element(),
            Content::Characters(picker) => picker.clone().into_any_element(),
        };
        let is_over_picture = matches!(self.content, Content::Details { .. });
        let handle = self.handle(cx);
        let follow = self.dragging.then(|| self.follow_pointer(cx));
        glass(&self.state, cx)
            .track_focus(&self.focus)
            .on_key_down(|event, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    rules::close_side();
                }
            })
            .child(content)
            .child(
                div().absolute().top(px(8.)).right(px(8.)).child(
                    IconButton::new("close-side", Lucide::X, t!("overlay.actions.close"))
                        .size(px(32.))
                        .map(|button| if is_over_picture { button.on_image() } else { button.filled() })
                        .on_click(|_, _, _| rules::close_side()),
                ),
            )
            .child(handle)
            .children(follow)
            .child(edge(cx))
    }
}
