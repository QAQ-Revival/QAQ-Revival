//! Outline icons. Colour tells a state, the shape never changes to a filled one.

pub use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{Hsla, IntoElement, Pixels, Styled, Svg, svg};

/// An icon in the colour of the text around it, unless one is set.
pub fn icon(name: Lucide, size: Pixels, color: impl Into<Hsla>) -> impl IntoElement + Styled {
    element(name).size(size).text_color(color.into())
}

fn element(name: Lucide) -> Svg {
    svg().path(name.path()).flex_none()
}
