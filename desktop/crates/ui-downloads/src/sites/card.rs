//! The wall of posts.

use qaqr_ui::{
    card::CoverCard,
    collection::{VirtualGrid, VirtualState},
    prelude::*,
};

use super::{art::Look, bar::BAR};

/// The heart of an author: he is one of the favourites.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heart {
    pub on: bool,
    pub busy: bool,
}

/// An even wall of cards in the size the user chose, below the bar.
pub fn wall(
    id: &'static str,
    scroll: &VirtualState,
    count: usize,
    look: Look,
    draw: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
) -> VirtualGrid {
    VirtualGrid::new(id, scroll, count, draw)
        .min_width(look.min_width)
        .aspect(look.ratio)
        .gap(px(10.))
        .padding(px(12.))
        .top(BAR)
}

/// Authors beside each other, below the bar.
pub fn directory(
    scroll: &VirtualState,
    count: usize,
    draw: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
) -> VirtualGrid {
    VirtualGrid::new("directory", scroll, count, draw)
        .min_width(px(272.))
        .item_height(px(68.))
        .gap(px(8.))
        .padding(px(12.))
        .top(BAR)
}

/// The card of a post. Characters stand upright, so the upper part of the picture is kept.
pub fn cover(title: &str, picture: Option<Picture>) -> CoverCard {
    let card = CoverCard::new("post", title.to_owned());
    match picture {
        Some(picture) => card.picture(picture.focus(0.5, 0.12)),
        None => card,
    }
}

/// Takes the place of a card while the first page is read.
pub fn placeholder(cx: &App) -> AnyElement {
    div().size_full().rounded(radius::CARD).bg(cx.tokens().placeholder()).into_any_element()
}

/// Says over a hidden picture that a click shows it.
pub fn veiled(card: impl IntoElement, text: impl Into<SharedString>) -> impl IntoElement {
    div().relative().size_full().child(card).child(
        div()
            .absolute()
            .inset_0()
            .pb(px(38.))
            .flex()
            .items_center()
            .justify_center()
            .child(Badge::new(text).icon(Lucide::Eye).on_image()),
    )
}
