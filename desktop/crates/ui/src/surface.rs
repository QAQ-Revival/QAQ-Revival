//! The surfaces everything sits on.

use gpui_kit::{Div, InteractiveElement, ParentElement, Pixels, Stateful, Styled, div, px};

use crate::theme::{Tokens, radius};

/// Fills, edges and blur of a layer. The layers, from the back: the ambient background, islands,
/// bars over scrolling content, glass.
pub trait Surface: Styled + ParentElement + Sized {
    /// A panel of a page.
    fn island(self, tokens: &Tokens) -> Self {
        self.bg(tokens.island).rounded(radius::ISLAND).border_1().border_color(tokens.line)
    }

    /// A menu, dialog or message floating over the page.
    fn glass(self, tokens: &Tokens, corner: Pixels) -> Self {
        let mut element = self
            .bg(tokens.glass)
            .rounded(corner)
            .border_1()
            .border_color(tokens.line_strong)
            .shadow(tokens.shadow_popover());
        if tokens.effects {
            element = element.backdrop_blur(tokens.glass_blur()).backdrop_saturate(1.5);
        }
        element
    }

    /// A bar that content scrolls beneath.
    fn bar(self, tokens: &Tokens) -> Self {
        let element = self.bg(tokens.bar);
        if tokens.effects { element.backdrop_blur(tokens.bar_blur()).backdrop_saturate(1.3) } else { element }
    }

    /// A small plate on top of a picture.
    fn plate(self, tokens: &Tokens) -> Self {
        let element = self.bg(gpui_kit::black().opacity(if tokens.effects { 0.34 } else { 0.66 })).text_color(gpui_kit::white());
        if tokens.effects { element.backdrop_blur(px(12.)).backdrop_saturate(1.4) } else { element }
    }
}

impl Surface for Div {}
impl<E: InteractiveElement + Styled + ParentElement> Surface for Stateful<E> {}

/// A hairline between rows.
pub fn hairline(tokens: &Tokens) -> Div {
    div().h(px(1.)).w_full().flex_none().bg(tokens.line)
}
