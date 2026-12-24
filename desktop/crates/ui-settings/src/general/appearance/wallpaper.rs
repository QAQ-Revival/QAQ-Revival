//! The picture behind the window: which one, how much it is covered, and what stays in view when
//! the window crops it.

use std::{cell::Cell, path::PathBuf, rc::Rc};

use qaqr_core::{
    dialogs::{self, FileFilter, PickOptions},
    error::Context as _,
};
use qaqr_ui::{prelude::*, wallpaper::Wallpaper};

use super::AppearancePage;
use crate::{
    status::handler,
    work::{act, reveal},
};

const EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "webp", "bmp", "gif", "avif"];
/// The window shapes a wallpaper is shown in.
const SHAPES: [(&str, f32); 3] = [("21:9", 21. / 9.), ("16:9", 16. / 9.), ("4:3", 4. / 3.)];
const STAGE: Pixels = px(300.);

#[derive(Default)]
pub(super) struct Editor {
    /// Width divided by height of the picture.
    shape: Option<(PathBuf, f32)>,
    choosing: bool,
    dragging: bool,
    stage: Rc<Cell<Bounds<Pixels>>>,
    focus: Option<FocusHandle>,
}

/// Reads the size of a picture, which also tells whether it can be shown.
fn shape(path: &std::path::Path) -> qaqr_core::error::Result<f32> {
    let size = image::ImageReader::open(path)?.with_guessed_format()?.into_dimensions();
    let (width, height) = size.ok().context(t!("settings.wallpaper.loadFailed"))?;
    Ok(width as f32 / height.max(1) as f32)
}

fn ask() -> qaqr_core::error::Result<Option<(PathBuf, f32)>> {
    let picked = dialogs::pick_file(&PickOptions {
        title: t!("settings.wallpaper.pickTitle"),
        filters: vec![FileFilter {
            name: t!("settings.wallpaper.imageFilter"),
            extensions: EXTENSIONS.map(str::to_owned).to_vec(),
        }],
        ..Default::default()
    });
    picked.map(|path| Ok((path.clone(), shape(&path)?))).transpose()
}

impl AppearancePage {
    /// Learns the shape of the stored wallpaper for the editor.
    pub(super) fn measure(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.wallpaper.path.clone() else { return };
        if self.editor.shape.as_ref().is_some_and(|(known, _)| *known == path) {
            return;
        }
        act(
            cx,
            move || Ok(shape(&path).ok().map(|shape| (path, shape))),
            |page, found, _| {
                page.editor.shape = found.flatten();
            },
        );
    }

    fn choose_wallpaper(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.editor.choosing, true) {
            return;
        }
        cx.notify();
        act(cx, ask, |page, picked, cx| {
            page.editor.choosing = false;
            if let Some(Some((path, shape))) = picked {
                page.editor.shape = Some((path.clone(), shape));
                page.wallpaper.path = Some(path);
                page.wallpaper.focus = (0.5, 0.5);
                page.wallpaper.store(cx);
            }
        });
    }

    fn point_at(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let stage = self.editor.stage.get();
        let part = |place: Pixels, start: Pixels, length: Pixels| {
            (((place - start) / length.max(px(1.))) * 100.).round().clamp(0., 100.) / 100.
        };
        self.wallpaper.focus =
            (part(position.x, stage.origin.x, stage.size.width), part(position.y, stage.origin.y, stage.size.height));
        cx.notify();
    }

    fn nudge(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let step = if event.keystroke.modifiers.shift { 0.1 } else { 0.01 };
        let (x, y) = match event.keystroke.key.as_str() {
            "left" => (-step, 0.),
            "right" => (step, 0.),
            "up" => (0., -step),
            "down" => (0., step),
            _ => return,
        };
        cx.stop_propagation();
        let focus = &mut self.wallpaper.focus;
        *focus = ((focus.0 + x).clamp(0., 1.), (focus.1 + y).clamp(0., 1.));
        self.wallpaper.store(cx);
        cx.notify();
    }

    pub(super) fn wallpaper(
        &mut self,
        tokens: &Tokens,
        hidden: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let path = self.wallpaper.path.clone();
        let opened = path.clone();
        let row = PathRow::new("wallpaper", t!("settings.wallpaper.image"), path.as_deref())
            .description(t!("settings.wallpaper.imageHint"))
            .placeholder(t!("settings.wallpaper.none"))
            .busy(self.editor.choosing)
            .on_open(move |_, cx| {
                if let Some(path) = opened.clone() {
                    reveal(path, cx);
                }
            })
            .on_choose(handler(cx, |page, _, cx| page.choose_wallpaper(cx)))
            .on_clear(handler(cx, |page, _, cx| {
                page.wallpaper.path = None;
                page.wallpaper.store(cx);
                cx.notify();
            }));
        let group = SettingGroup::new(t!("settings.wallpaper.title"))
            .when(hidden, |group| {
                group.child(
                    div().py(px(10.)).child(Notice::new(Tone::Info, t!("settings.wallpaper.compatibilityHidden"))),
                )
            })
            .child(row);
        let Some(path) = path else { return group };
        let centered = self.wallpaper.focus == (0.5, 0.5);
        group
            .child(self.stage(path, tokens, cx))
            .when(!centered, |group| {
                group.child(
                    SettingRow::new("focus", t!("settings.wallpaper.focus"))
                        .description(t!(
                            "settings.wallpaper.focusValue",
                            x = (self.wallpaper.focus.0 * 100.).round(),
                            y = (self.wallpaper.focus.1 * 100.).round()
                        ))
                        .control(Button::new("center", t!("settings.wallpaper.center")).on_click(cx.listener(
                            |page, _, _, cx| {
                                page.wallpaper.focus = (0.5, 0.5);
                                page.wallpaper.store(cx);
                                cx.notify();
                            },
                        ))),
                )
            })
            .child(
                SettingRow::new("overlay", t!("settings.wallpaper.overlay"))
                    .description(t!("settings.wallpaper.overlayHint"))
                    .control(
                        div().w(px(300.)).child(
                            Slider::new("wallpaper-overlay", f64::from(self.wallpaper.overlay * 100.).round())
                                .range(0., 80.)
                                .step(5.)
                                .unit("%")
                                .field()
                                .on_commit(cx.listener(|page, value: &f64, _, cx| {
                                    page.wallpaper.overlay = *value as f32 / 100.;
                                    page.wallpaper.store(cx);
                                    cx.notify();
                                })),
                        ),
                    ),
            )
            .child(
                SettingRow::new("blur", t!("settings.wallpaper.blur")).control(
                    div().w(px(300.)).child(
                        Slider::new("wallpaper-blur", f64::from(self.wallpaper.blur).round().min(20.))
                            .range(0., 20.)
                            .unit("px")
                            .field()
                            .on_commit(cx.listener(|page, value: &f64, _, cx| {
                                page.wallpaper.blur = *value as f32;
                                page.wallpaper.store(cx);
                                cx.notify();
                            })),
                    ),
                ),
            )
    }

    /// The whole picture with the point that stays in view, beside what windows of common shapes
    /// show of it.
    fn stage(&mut self, path: PathBuf, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let shape =
            self.editor.shape.as_ref().filter(|(known, _)| *known == path).map_or(16. / 9., |(_, shape)| *shape);
        let focus = self.wallpaper.focus;
        let handle = self.editor.focus.get_or_insert_with(|| cx.focus_handle().tab_stop(true)).clone();
        let measured = self.editor.stage.clone();
        let picture = div()
            .id("focus-stage")
            .relative()
            .h(STAGE)
            .w(STAGE * shape)
            .max_w_full()
            .rounded(radius::CARD)
            .cursor(CursorStyle::Crosshair)
            .track_focus(&handle)
            .on_key_down(cx.listener(|page, event, _, cx| page.nudge(event, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|page, event: &MouseDownEvent, _, cx| {
                    page.editor.dragging = true;
                    page.point_at(event.position, cx);
                }),
            )
            .child(canvas(move |bounds, _, _| measured.set(bounds), |_, (), _, _| ()).absolute().inset_0())
            .child(Picture::file(&path).rounded(radius::CARD))
            .child(
                div()
                    .absolute()
                    .left(relative(focus.0))
                    .top(relative(focus.1))
                    .ml(px(-13.))
                    .mt(px(-13.))
                    .size(px(26.))
                    .rounded_full()
                    .border_2()
                    .border_color(white())
                    .bg(tokens.accent.opacity(0.55))
                    .shadow(tokens.shadow_card()),
            );
        div()
            .py(px(12.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().text_size(text::SMALL).text_color(tokens.fg3).child(t!("settings.wallpaper.focusHint")))
            .child(
                div()
                    .flex()
                    .gap(px(18.))
                    .when(self.editor.dragging, |stage| {
                        // The pointer may leave the picture while it drags.
                        stage.child(
                            canvas(|_, _, _| (), {
                                let page = cx.entity().downgrade();
                                move |_, (), window, _| {
                                    let moving = page.clone();
                                    window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                                        let _ = moving.update(cx, |page, cx| page.point_at(event.position, cx));
                                    });
                                    window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                                        let _ = page.update(cx, |page, cx| {
                                            if std::mem::take(&mut page.editor.dragging) {
                                                page.wallpaper.store(cx);
                                                cx.notify();
                                            }
                                        });
                                    });
                                }
                            })
                            .size_0(),
                        )
                    })
                    .child(div().flex_1().min_w_0().child(picture))
                    .child(div().w(px(150.)).flex_none().flex().flex_col().gap(px(8.)).children(SHAPES.map(
                        |(name, ratio)| {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .w(px(150.))
                                        .h(px(150.) / ratio)
                                        .child(Picture::file(&path).rounded(radius::CHIP).focus(focus.0, focus.1)),
                                )
                                .child(div().text_size(text::TINY).text_color(tokens.fg3).child(name))
                        },
                    ))),
            )
    }
}

impl AppearancePage {
    pub(super) fn load_wallpaper(&mut self, cx: &mut Context<Self>) {
        let session = cx.session();
        self.wallpaper = Wallpaper::load(session.read(cx).game_id());
        self.measure(cx);
    }
}
