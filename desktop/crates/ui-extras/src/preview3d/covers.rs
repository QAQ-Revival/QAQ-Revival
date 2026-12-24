//! Covers for the Mods of a character that have none, drawn from their models.

use std::sync::Arc;

use anyhow::{Error, Result};
use qaqr_core::{
    api::graphics::{self, CoverResult, View},
    error::is_canceled,
    task::{self, CancelToken},
};
use qaqr_ui::{
    gpu::mesh::{Camera, MeshOptions, MeshPictures},
    prelude::*,
};

const SIZE: (u32, u32) = (960, 720);

#[derive(Clone, Debug, Default)]
struct Progress {
    done: usize,
    total: usize,
    saved: usize,
    /// The Mod being worked on.
    name: String,
    /// Names and reasons.
    skipped: Vec<(String, String)>,
}

/// Draws the covers one after the other. A Mod that cannot be drawn is skipped with its reason.
fn make(character: &str, cancel: &CancelToken, report: &dyn Fn(Progress)) -> Result<()> {
    let mods = graphics::cover_candidates(character)?;
    let pictures = MeshPictures::new(SIZE.0, SIZE.1)?;
    let mut progress = Progress { total: mods.len(), ..Default::default() };
    for item in mods {
        cancel.check()?;
        progress.name = item.display_name.clone();
        report(progress.clone());
        match cover(character, &item.name, &pictures, cancel) {
            Ok(CoverResult::Saved) => progress.saved += 1,
            Ok(CoverResult::Protected) => progress.skipped.push((item.display_name, t!("mods.efmr3d.protected"))),
            Ok(CoverResult::Empty) => progress.skipped.push((item.display_name, t!("mods.efmr3d.noMesh"))),
            Err(error) if is_canceled(&error) => return Err(error),
            Err(error) => progress.skipped.push((item.display_name, format!("{error:#}"))),
        }
        progress.done += 1;
        report(progress.clone());
    }
    progress.name.clear();
    report(progress);
    Ok(())
}

/// The first model of a Mod that shows something becomes its cover.
fn cover(character: &str, name: &str, pictures: &MeshPictures, cancel: &CancelToken) -> Result<CoverResult> {
    let preview = graphics::open_preview_3d(character, name, cancel)?;
    let mut problem: Option<Error> = None;
    for model in 0..preview.models().len() {
        let scene = match preview.load_for_cover(model, cancel) {
            Ok(scene) => scene,
            Err(error) if is_canceled(&error) => return Err(error),
            Err(error) => {
                problem = Some(error);
                continue;
            }
        };
        let defaults = scene.controls().defaults;
        let mut hidden = std::collections::HashSet::new();
        let mut shown = Vec::new();
        for (mesh, item) in scene.meshes.iter().enumerate() {
            for (number, part) in item.parts.iter().enumerate() {
                if part.enabled(&defaults) == Some(true) {
                    shown.push(part);
                } else {
                    hidden.insert((mesh, number));
                }
            }
        }
        let Some(view) = View::of(shown) else { continue };
        let options = MeshOptions { hidden: Arc::new(hidden), ..Default::default() };
        let image = pictures.draw(&scene, &Camera::new(view), &options)?;
        cancel.check()?;
        match graphics::save_cover(character, name, image.as_raw())? {
            CoverResult::Empty => {}
            result => return Ok(result),
        }
    }
    problem.map_or(Ok(CoverResult::Empty), Err)
}

/// The content of the dialog.
struct Covers {
    character: SharedString,
    progress: Option<Progress>,
    running: Option<CancelToken>,
    message: Option<(Tone, SharedString)>,
}

impl Drop for Covers {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Covers {
    fn stop(&self) {
        if let Some(cancel) = &self.running {
            cancel.cancel();
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let cancel = CancelToken::new();
        self.running = Some(cancel.clone());
        self.progress = None;
        self.message = None;
        cx.notify();
        let (sender, receiver) = async_channel::unbounded();
        let character = self.character.to_string();
        cx.spawn(async move |this, cx| {
            while let Ok(progress) = receiver.recv().await {
                let shown = this.update(cx, |this, cx| {
                    this.progress = Some(progress);
                    cx.notify();
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let report = move |progress| {
                let _ = sender.try_send(progress);
            };
            let result = task::attempt(move || make(&character, &cancel, &report)).await;
            let _ = this.update(cx, |this, cx| {
                this.running = None;
                this.message = match result {
                    Ok(()) => None,
                    Err(error) if is_canceled(&error) => Some((Tone::Neutral, t!("mods.efmr3d.cancelled").into())),
                    Err(error) => Some((Tone::Danger, format!("{error:#}").into())),
                };
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Covers {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let body = div().flex().flex_col().gap(px(12.));
        let Some(progress) = &self.progress else {
            let running = self.running.is_some();
            let text = if running { t!("mods.efmr3d.checking") } else { t!("mods.efmr3d.scope", name = self.character) };
            return body
                .child(div().text_color(tokens.fg2).child(text))
                .when(running, |body| body.child(ProgressBar::new(None)))
                .children(self.message.clone().map(|(tone, text)| Notice::new(tone, text)));
        };
        let line = t!(
            "mods.efmr3d.progress",
            done = progress.done,
            total = progress.total,
            saved = progress.saved,
            skipped = progress.skipped.len()
        );
        let fraction = if progress.total == 0 { 1. } else { progress.done as f32 / progress.total as f32 };
        body.child(ProgressBar::new(fraction))
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .when(!progress.name.is_empty(), |row| {
                        row.child(div().flex_1().min_w_0().truncate().child(progress.name.clone()))
                    })
                    .child(div().flex_none().text_color(tokens.fg3).child(line)),
            )
            .children(self.message.clone().map(|(tone, text)| Notice::new(tone, text)))
            .when(!progress.skipped.is_empty(), |body| {
                let lines = progress.skipped.iter().enumerate().map(|(index, (name, reason))| {
                    div()
                        .id(index)
                        .py(px(5.))
                        .flex()
                        .gap(px(12.))
                        .text_size(text::SMALL)
                        .child(div().w(px(150.)).flex_none().truncate().child(name.clone()))
                        .child(div().flex_1().min_w_0().text_color(tokens.fg3).child(reason.clone()))
                });
                body.child(
                    Disclosure::new("skipped", t!("mods.efmr3d.skipped"))
                        .detail(progress.skipped.len().to_string())
                        .child(div().h(px(180.)).child(ScrollArea::new("skipped-list").children(lines))),
                )
            })
    }
}

/// Offers to make covers for the EFMR Mods of a character that have none.
pub fn open_covers(character: SharedString, window: &mut Window, cx: &mut App) {
    let covers = cx.new(|_| Covers { character, progress: None, running: None, message: None });
    let (buttons, closed) = (covers.clone(), covers.clone());
    Dialog::new(t!("mods.efmr3d.covers"))
        .body(covers)
        .buttons(move |_, cx| {
            let covers = buttons.read(cx);
            let act = buttons.clone();
            match &covers.running {
                Some(_) => {
                    let stop = DialogButton::new(t!("common.actions.cancel")).keep_open();
                    vec![stop.on_click(move |_, cx| act.read(cx).stop())]
                }
                None if covers.progress.is_some() => vec![DialogButton::close()],
                None => vec![
                    DialogButton::cancel(),
                    DialogButton::new(t!("mods.efmr3d.generate"))
                        .primary()
                        .keep_open()
                        .on_click(move |_, cx| act.update(cx, |covers, cx| covers.start(cx))),
                ],
            }
        })
        .on_closed(move |_, cx| closed.read(cx).stop())
        .open(window, cx);
}
