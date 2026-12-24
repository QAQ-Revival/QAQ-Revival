//! Voices, music and sounds as one list: each line plays where it is, one at a time in the whole
//! program. Game music plays its intro and then its loop for as long as it is left playing.

use std::rc::Rc;

use qaqr_core::{api::arknights_preview::Priority, error::Error, games::arknights::view::tree::SoundLine, task};
use qaqr_ui::prelude::*;

use super::{Previewer, load::extract};
use crate::sound::{Player, Sound};

const LINE: Pixels = px(48.);
/// The line that plays has a bar for the time below it.
const PLAYING: Pixels = px(74.);
/// Lines a card shows before they scroll.
const SHOWN: usize = 6;

#[derive(Default)]
pub(super) struct Sounds {
    lines: Rc<Vec<SoundLine>>,
    /// The line that is played or about to be.
    chosen: Option<usize>,
    loading: Option<Task<()>>,
    player: Option<Player>,
    /// Lines that cannot be played, and why.
    refused: Vec<(usize, SharedString)>,
    list: ScrollHandle,
}

struct Playing(WeakEntity<Previewer>);

impl Global for Playing {}

fn playing(cx: &App) -> Option<Entity<Previewer>> {
    cx.try_global::<Playing>()?.0.upgrade()
}

/// Ends the sound that plays, whichever page it is on.
pub fn stop_sounds(cx: &mut App) {
    if let Some(previewer) = playing(cx) {
        previewer.update(cx, |previewer, cx| previewer.suspend(cx));
    }
}

fn clock(seconds: f64) -> String {
    let seconds = if seconds.is_finite() { seconds.max(0.) as u64 } else { 0 };
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

impl Sounds {
    pub fn set_lines(&mut self, lines: Vec<SoundLine>) {
        if *self.lines != lines {
            self.stop();
            self.refused.clear();
            self.lines = Rc::new(lines);
        }
    }

    pub fn stop(&mut self) {
        self.chosen = None;
        self.loading = None;
        self.player = None;
    }

    /// The room a card gives the list.
    pub fn height(&self) -> Pixels {
        LINE * self.lines.len().clamp(1, SHOWN) as f32 + (PLAYING - LINE)
    }
}

impl Previewer {
    fn toggle_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.sounds.chosen == Some(line) {
            if let Some(player) = &self.sounds.player {
                player.set_paused(!player.is_paused());
            } else {
                self.sounds.stop();
            }
            return cx.notify();
        }
        if let Some(other) = playing(cx).filter(|other| other.entity_id() != cx.entity_id()) {
            other.update(cx, |other, cx| other.suspend(cx));
        }
        self.sounds.stop();
        let (Some(listing), Some(chosen)) = (self.listing.clone(), self.sounds.lines.get(line)) else { return };
        let ids: Vec<_> = chosen.parts.iter().map(|at| listing.items[*at].id.clone()).collect();
        let source = self.source.clone();
        cx.set_global(Playing(cx.weak_entity()));
        self.sounds.chosen = Some(line);
        self.sounds.loading = Some(cx.spawn_in(window, async move |this, cx| {
            let sound = task::attempt(move || {
                let files = extract(&source, &listing.key, ids, Priority::User)?;
                let refused = files.iter().find(|files| files.audio.is_none());
                if let Some(files) = refused {
                    let codec = files.unsupported.as_deref() == Some("fsb5");
                    let text = if codec { "arknights.preview.audioCodec" } else { "arknights.preview.audioUnknown" };
                    return Err(Error::msg(files.error.clone().unwrap_or_else(|| t!(text))));
                }
                let paths: Vec<_> = files.iter().filter_map(|files| Some(files.path(files.audio.as_ref()?))).collect();
                Sound::load(&paths)
            })
            .await;
            // A device can take a moment to open, and belongs to this thread.
            let _ = this.update(cx, |this, cx| {
                this.sounds.loading = None;
                match sound.and_then(Player::start) {
                    Ok(player) => this.sounds.player = Some(player),
                    Err(error) => {
                        this.sounds.chosen = None;
                        this.sounds.refused.push((line, error.to_string().into()));
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn sound_list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.sounds.player.as_ref().is_some_and(Player::has_ended) {
            self.sounds.stop();
        }
        let is_playing = self.sounds.player.as_ref().is_some_and(|player| !player.is_paused());
        if is_playing {
            window.request_animation_frame();
        }
        let lines = self.sounds.lines.clone();
        let rows: Vec<_> = lines.iter().enumerate().map(|(index, line)| self.sound_line(index, line, cx)).collect();
        ScrollArea::new("sounds")
            .track(&self.sounds.list)
            .child(div().flex().flex_col().gap(px(2.)).p(px(6.)).children(rows))
            .into_any_element()
    }

    fn sound_line(&self, index: usize, line: &SoundLine, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let chosen = self.sounds.chosen == Some(index);
        let player = self.sounds.player.as_ref().filter(|_| chosen);
        let is_playing = player.is_some_and(|player| !player.is_paused());
        let refused = self.sounds.refused.iter().find(|(other, _)| *other == index).map(|(_, reason)| reason.clone());
        let detail = refused.clone().unwrap_or_else(|| line.detail.clone().into());
        let length = player.map_or(line.length, |player| player.sound().length());
        let time = match player {
            Some(player) => format!("{} / {}", clock(player.position()), clock(length)),
            None => clock(length),
        };
        div()
            .id(("sound", index))
            .w_full()
            .px(px(8.))
            .flex()
            .flex_col()
            .rounded(radius::CONTROL)
            .map(|row| if chosen { row.bg(tokens.accent_soft) } else { row.hover(|style| style.bg(tokens.hover)) })
            .child(
                div()
                    .h(LINE - px(2.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        IconButton::new(
                            "play",
                            if is_playing { Lucide::Pause } else { Lucide::Play },
                            if is_playing { t!("arknights.preview.pause") } else { t!("arknights.preview.play") },
                        )
                        .size(px(32.))
                        .filled()
                        .active(chosen)
                        .loading(chosen && self.sounds.loading.is_some())
                        .disabled(refused.is_some())
                        .on_click(cx.listener(move |this, _, window, cx| this.toggle_line(index, window, cx))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().text_color(tokens.fg).child(SharedString::from(line.title.clone())))
                            .when(!detail.is_empty(), |text| {
                                text.child(
                                    div()
                                        .truncate()
                                        .text_size(text::SMALL)
                                        .text_color(if refused.is_some() { tokens.warning } else { tokens.fg3 })
                                        .child(detail),
                                )
                            }),
                    )
                    .child(div().flex_none().text_size(text::SMALL).text_color(tokens.fg3).child(time)),
            )
            // The only sound keeps its bar, so that its card has no hole where the bar comes.
            .when(player.is_some() || self.sounds.lines.len() == 1, |row| {
                row.child(
                    div().h(PLAYING - LINE).pl(px(42.)).pr(px(4.)).child(
                        Slider::new("time", player.map_or(0., Player::position))
                            .range(0., length.max(0.01))
                            .step(0.01)
                            .plain()
                            .disabled(player.is_none())
                            .marks(player.and_then(|player| player.sound().marker()))
                            .on_change(cx.listener(|this, seconds: &f64, _, cx| {
                                if let Some(player) = &this.sounds.player {
                                    player.seek(*seconds);
                                    cx.notify();
                                }
                            })),
                    ),
                )
            })
            .into_any_element()
    }
}
