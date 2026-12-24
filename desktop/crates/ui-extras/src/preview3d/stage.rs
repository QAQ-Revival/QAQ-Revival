//! The model itself, with the pointer turning, moving and enlarging it.

use qaqr_ui::{
    gpu::mesh::{mesh_view, place},
    prelude::*,
};

use super::model::{Gesture, Model, Status};

/// How much one step of the wheel enlarges.
const STEP: f32 = 1.16;

/// How a stage behaves where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Stage {
    pub corner: Pixels,
    /// The wheel belongs to the stage without a click, for one that has the window to itself.
    pub takes_wheel: bool,
    /// The part of the stage a framed model takes, less than 1 where something lies over its edges.
    pub fill: f32,
}

impl Stage {
    /// The model and what stands in its place while it is loading or cannot be shown.
    pub fn render(self, model: &Entity<Model>, gesture: &Gesture, window: &mut Window, cx: &mut App) -> AnyElement {
        let tokens = cx.tokens().clone();
        let this = model.read(cx);
        let error = match (&this.status, &this.shown) {
            (Status::Failed(text), _) => Some(text.clone()),
            (_, Some(shown)) => shown.mesh.error().map(SharedString::from),
            _ => None,
        };
        if let Some(error) = error {
            let model = model.clone();
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p(px(20.))
                .child(InlineError::new(error).on_retry(move |_, cx| model.update(cx, |model, cx| model.retry(cx))))
                .into_any_element();
        }
        let loading = this.status == Status::Loading || this.shown.as_ref().is_none_or(|shown| !shown.mesh.is_ready());
        let empty = !loading && this.parts.visible == 0;
        let view = this.shown.as_ref().map(|shown| {
            let mut camera = this.camera();
            camera.zoom *= self.fill;
            mesh_view(("model", model.entity_id()), &shown.mesh, camera, this.options(&tokens)).rounded(self.corner)
        });
        if this.is_flying() {
            window.request_animation_frame();
        }
        let (dragging, active) = (gesture.is_dragging(), gesture.is_active() && !self.takes_wheel);
        let double = model.clone();
        div()
            .id("stage")
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(self.corner)
            .cursor(if dragging { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
            .on_click(move |event, _, cx| {
                if event.click_count() == 2 {
                    double.update(cx, |model, cx| model.reset_camera(cx));
                }
            })
            .children(view)
            .child(watch(model, gesture, self.takes_wheel).absolute().inset_0())
            .when(active, |stage| {
                let ring = tokens.accent.opacity(0.8);
                stage.child(div().absolute().inset_0().rounded(self.corner).border_2().border_color(ring))
            })
            .when(loading, |stage| {
                stage.child(
                    middle()
                        .gap(px(10.))
                        .text_color(tokens.fg3)
                        .child(Spinner::new().color(tokens.fg3))
                        .child(t!("mods.efmr3d.loading")),
                )
            })
            .when(empty, |stage| stage.child(middle().text_color(tokens.fg3).child(t!("mods.efmr3d.allHidden"))))
            .into_any_element()
    }
}

fn middle() -> Div {
    div().absolute().inset_0().flex().flex_col().items_center().justify_center().text_size(text::SMALL)
}

/// Listens to the pointer. A drag goes on outside the stage.
fn watch(model: &Entity<Model>, gesture: &Gesture, takes_wheel: bool) -> Canvas<Hitbox> {
    let (model, gesture) = (model.clone(), gesture.clone());
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            window.on_mouse_event({
                let (model, gesture, hitbox) = (model.clone(), gesture.clone(), hitbox.clone());
                move |event: &ScrollEvent, phase, window, cx| {
                    let zooms = takes_wheel || gesture.is_active() || event.modifiers.control;
                    if phase != DispatchPhase::Bubble || !zooms || !hitbox.should_handle_scroll(window) {
                        return;
                    }
                    let steps = match event.delta {
                        ScrollDelta::Lines(lines) => lines.y / 3.,
                        ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / 100.,
                    };
                    let at = place(event.position, bounds);
                    model.update(cx, |model, cx| model.move_camera(|camera| camera.zoom_at(STEP.powf(steps), at), cx));
                    cx.stop_propagation();
                }
            });
            window.on_mouse_event({
                let (model, gesture, hitbox) = (model.clone(), gesture.clone(), hitbox.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) && !cx.has_active_drag() {
                        let pan = event.button != MouseButton::Left || event.modifiers.shift;
                        gesture.begin(event.position, pan);
                        model.update(cx, |_, cx| cx.notify());
                    }
                }
            });
            window.on_mouse_event({
                let (model, gesture) = (model.clone(), gesture.clone());
                move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    if let Some((delta, pan)) = gesture.step(event.position) {
                        model.update(cx, |model, cx| {
                            model.move_camera(
                                |camera| if pan { camera.drag(delta, bounds.size) } else { camera.orbit(delta) },
                                cx,
                            )
                        });
                    } else if gesture.is_active() && !bounds.contains(&event.position) {
                        gesture.release();
                        model.update(cx, |_, cx| cx.notify());
                    }
                }
            });
            let (model, gesture) = (model.clone(), gesture.clone());
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && gesture.end() {
                    model.update(cx, |_, cx| cx.notify());
                }
            });
        },
    )
}

/// The keys of a stage that has the keyboard.
pub(super) fn handle_key(event: &KeyDownEvent, model: &Entity<Model>, cx: &mut App) -> bool {
    let keys = &event.keystroke;
    if keys.modifiers.control || keys.modifiers.alt {
        return false;
    }
    let turn = |x: f32, y: f32, cx: &mut App| {
        model.update(cx, |model, cx| model.move_camera(|camera| camera.orbit(point(px(x), px(y))), cx))
    };
    match keys.key.as_str() {
        "left" => turn(-12., 0., cx),
        "right" => turn(12., 0., cx),
        "up" => turn(0., -12., cx),
        "down" => turn(0., 12., cx),
        "+" | "=" => model.update(cx, |model, cx| model.zoom(1.25, cx)),
        "-" => model.update(cx, |model, cx| model.zoom(0.8, cx)),
        "0" => model.update(cx, |model, cx| model.reset_camera(cx)),
        _ => return false,
    }
    true
}
