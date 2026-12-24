//! A game's icon.

use std::fs;

use gpui_kit::{
    App, FontWeight, IntoElement, ParentElement, Pixels, RenderOnce, SharedString, Styled, Window, div, hsla,
    prelude::FluentBuilder, px, white,
};
use qaqr_core::{
    api::games::GameInfo,
    games::{definitions, icons},
};

use crate::{icon, icon::Lucide, picture::Picture};

/// Fills its parent. Until the picture is there, and when there is none, a tile with the first letter stands in.
#[derive(IntoElement)]
pub struct GameIcon {
    letter: SharedString,
    hue: f32,
    urls: Vec<String>,
    corner: Pixels,
    size: Pixels,
}

fn hue(game_id: &str) -> f32 {
    let degrees = match game_id {
        "wuthering-waves" => 196.,
        definitions::ENDFIELD => 42.,
        "genshin-impact" => 158.,
        "zzz" => 24.,
        "honkai-star-rail" => 262.,
        "neverness-to-everness" => 300.,
        definitions::ARKNIGHTS => 216.,
        "silver-palace" => 4.,
        "azur-promilia" => 178.,
        _ => 340.,
    };
    degrees / 360.
}

impl GameIcon {
    pub fn new(game: &GameInfo) -> Self {
        let name = if game.short_name.is_empty() { &game.name } else { &game.short_name };
        Self {
            letter: name.chars().next().map(String::from).unwrap_or_default().into(),
            hue: hue(&game.id),
            urls: icons::addresses(game),
            corner: px(9.),
            size: px(16.),
        }
    }
    pub fn rounded(mut self, corner: Pixels) -> Self {
        self.corner = corner;
        self
    }
    /// The height of the letter that stands in.
    pub fn letter(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for GameIcon {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let picture = (!self.urls.is_empty()).then(|| {
            let urls = self.urls;
            Picture::loaded(("game-icon", urls.clone()), move || Ok(fs::read(icons::icon_file(&urls)?)?))
        });
        let ready = picture.as_ref().is_some_and(|picture| picture.is_ready(cx));
        let tile = (!ready).then(|| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(self.corner)
                .bg(hsla(self.hue, 0.42, 0.42, 1.))
                .text_color(white())
                .text_size(self.size)
                .font_weight(FontWeight::SEMIBOLD)
                .map(|tile| match self.letter.is_empty() {
                    true => tile.child(icon::icon(Lucide::Gamepad2, self.size, white())),
                    false => tile.child(self.letter),
                })
        });
        let picture = picture.map(|picture| div().absolute().inset_0().child(picture.bare().rounded(self.corner)));
        div().relative().size_full().children(tile).children(picture)
    }
}
