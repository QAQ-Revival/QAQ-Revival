//! The model in the place of a picture.

use super::PreviewTarget;
use qaqr_ui::prelude::*;

/// A model that fills its parent. It turns by dragging and takes the wheel only after a click.
/// Drop it to close the preview.
pub struct ModelPreview {
    target: PreviewTarget,
}

impl ModelPreview {
    pub fn new(target: PreviewTarget, _: &mut Window, _: &mut Context<Self>) -> Self {
        Self { target }
    }

    pub fn set_target(&mut self, target: PreviewTarget, cx: &mut Context<Self>) {
        if self.target != target {
            self.target = target;
            cx.notify();
        }
    }
}

impl Render for ModelPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
