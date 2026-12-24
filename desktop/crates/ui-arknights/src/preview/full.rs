//! A preview over the whole window, with every choice the small one has. The controls fade when
//! the pointer rests.

use std::time::{Duration, Instant};

use qaqr_core::{
    api::arknights_preview::{PreviewSource, arknights_preview_pick_file},
    task,
};
use qaqr_ui::{prelude::*, viewer::FullWindow};

use super::{Below, Place, PreviewOptions, Previewer};

const REST: Duration = Duration::from_millis(2600);

struct FullPreview {
    previewer: Entity<Previewer>,
    moved: Instant,
    pointer: Point<Pixels>,
    waking: Option<Task<()>>,
}

/// Fills the screen, not only the window. A window that is driven by a test stays as it is.
fn set_full_screen(full: bool, window: &mut Window) {
    if std::env::var_os("GPUI_KIT_DRIVER").is_none() && window.is_fullscreen() != full {
        window.toggle_fullscreen();
    }
}

impl Previewer {
    /// Shows this preview over the whole window. It goes on from where it is, and comes back the
    /// same way.
    pub fn open_full(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_full {
            return;
        }
        self.is_full = true;
        cx.notify();
        let this = cx.entity();
        // The view is drawn by the window's layer, which must not be changed while this is.
        window.defer(cx, move |window, cx| {
            let was_full_screen = window.is_fullscreen();
            let previewer = this.clone();
            let view = cx.new(|cx| {
                cx.observe(&previewer, |_, _, cx| cx.notify()).detach();
                FullPreview { previewer, moved: Instant::now(), pointer: Point::default(), waking: None }
            });
            set_full_screen(true, window);
            let close = move |window: &mut Window, cx: &mut App| {
                if !was_full_screen {
                    set_full_screen(false, window);
                }
                this.update(cx, |this, cx| {
                    this.is_full = false;
                    this.sounds.stop();
                    cx.notify();
                });
            };
            FullWindow::open(view, None, close, window, cx);
        });
    }
}

/// Lets the user pick a bundle file and shows what is in it.
pub fn open_file(window: &mut Window, cx: &mut App) {
    window
        .spawn(cx, async move |cx| {
            let Some(path) = task::run(arknights_preview_pick_file).await else { return };
            let _ = cx.update(|window, cx| {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let options = PreviewOptions {
                    raw: true,
                    place: Place::Page,
                    title: t!("arknights.preview.fileTitle", name = name).into(),
                    ..Default::default()
                };
                let previewer = cx.new(|cx| Previewer::new(PreviewSource::File { path }, options, cx));
                previewer.update(cx, |previewer, cx| previewer.open_full(window, cx));
            });
        })
        .detach();
}

impl FullPreview {
    fn wake(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        // Windows reports the pointer again when something beneath it changes.
        if event.position == self.pointer {
            return;
        }
        self.pointer = event.position;
        if self.moved.elapsed() > REST {
            cx.notify();
        }
        self.moved = Instant::now();
        self.waking = Some(cx.spawn(async |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        }));
    }
}

impl Render for FullPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let resting = self.moved.elapsed() > REST;
        let shown = animate("controls", if resting { 0. } else { 1. }, qaqr_ui::motion::SLOW, window, cx);
        let (title, rows, below, stage, controls, replacements) = self.previewer.update(cx, |previewer, cx| {
            let below = previewer.below();
            (
                previewer.options.title.clone(),
                previewer.rows(true, cx),
                below,
                previewer.stage(true, window, cx),
                (below != Below::Nothing).then(|| previewer.controls(cx)),
                previewer.replacements(cx),
            )
        });
        div()
            .id("full preview")
            .size_full()
            .relative()
            .bg(tokens.bg)
            .text_color(tokens.fg)
            .on_mouse_move(cx.listener(Self::wake))
            .child(div().absolute().inset_0().child(stage))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .p(px(14.))
                    .opacity(shown)
                    .flex()
                    .items_start()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(320.))
                            .h(px(34.))
                            .px(px(14.))
                            .flex()
                            .items_center()
                            .glass(&tokens, radius::CONTROL)
                            .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(title)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(6.))
                            .children(rows)
                            .children(replacements),
                    )
                    .child(
                        div().flex_none().rounded_full().glass(&tokens, px(99.)).child(
                            IconButton::new("close", Lucide::X, t!("arknights.preview.exitFullscreen"))
                                .on_click(|_, window, cx| FullWindow::close(window, cx)),
                        ),
                    ),
            )
            .children(controls.map(|controls| {
                div().absolute().left_0().right_0().bottom(px(18.)).flex().justify_center().opacity(shown).child(
                    div()
                        .w(relative(0.62))
                        .min_w(px(360.))
                        .max_w_full()
                        .h(below.height() + px(14.))
                        .px(px(12.))
                        .pb(px(8.))
                        .occlude()
                        .glass(&tokens, radius::CARD)
                        .child(controls),
                )
            }))
    }
}
