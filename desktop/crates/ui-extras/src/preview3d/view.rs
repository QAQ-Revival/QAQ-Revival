//! The model in the place of a picture.

use qaqr_ui::prelude::*;

use super::{
    PreviewTarget, full,
    model::{Gesture, Model},
    stage::{Stage, handle_key},
    tools,
};

/// A model that fills its parent. It turns by dragging and takes the wheel only after a click.
/// Drop it to close the preview.
pub struct ModelPreview {
    model: Entity<Model>,
    gesture: Gesture,
    focus: FocusHandle,
    corner: Pixels,
    _changes: Subscription,
}

impl ModelPreview {
    pub fn new(target: PreviewTarget, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = cx.new(|cx| Model::new(target, cx));
        Self {
            _changes: cx.observe(&model, |_, _, cx| cx.notify()),
            model,
            gesture: Gesture::default(),
            focus: cx.focus_handle(),
            corner: radius::CARD,
        }
    }

    /// The radius of the place it fills, that of a card unless set.
    pub fn corner(mut self, corner: Pixels) -> Self {
        self.corner = corner;
        self
    }

    pub fn set_target(&mut self, target: PreviewTarget, cx: &mut Context<Self>) {
        self.model.update(cx, |model, cx| model.set_target(target, cx));
    }

    /// Goes on in the whole window, with the same model and choices.
    pub fn open_full(&self, window: &mut Window, cx: &mut App) {
        full::open(self.model.clone(), window, cx);
    }
}

impl Focusable for ModelPreview {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ModelPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let stage = Stage { corner: self.corner, takes_wheel: false, fill: 1. }.render(&self.model, &self.gesture, window, cx);
        let (menu, model) = (self.model.clone(), self.model.clone());
        div()
            .id("model-preview")
            .relative()
            .size_full()
            .rounded(self.corner)
            .bg(tokens.placeholder())
            .track_focus(&self.focus)
            .on_key_down(move |event, _, cx| {
                if handle_key(event, &model, cx) {
                    cx.stop_propagation();
                }
            })
            .child(stage)
            .child(
                div()
                    .absolute()
                    .right(px(10.))
                    .bottom(px(10.))
                    .flex()
                    .gap(px(2.))
                    .p(px(3.))
                    .rounded_full()
                    .occlude()
                    .plate(&tokens)
                    .child(
                        IconButton::new("choices", Lucide::SlidersHorizontal, t!("desktop.preview3d.options"))
                            .small()
                            .on_image()
                            .menu(move |_, cx| tools::menu(&menu, cx)),
                    )
                    .child(
                        IconButton::new("full", Lucide::Maximize2, t!("arknights.preview.fullscreen"))
                            .small()
                            .on_image()
                            .on_click(cx.listener(|this, _, window, cx| this.open_full(window, cx))),
                    ),
            )
    }
}
