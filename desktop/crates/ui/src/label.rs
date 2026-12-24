//! Small pieces of text: badges, keys, tooltips.

use gpui_kit::{
    InteractiveElement, StatefulInteractiveElement,
    AnyView, App, AppContext, Context, Hsla, IntoElement, ParentElement, Render, RenderOnce, SharedString,
    Styled, Window, black, div, prelude::FluentBuilder, px,
};

use crate::{
    icon::{Lucide, icon},
    overlay::Overlay,
    surface::Surface,
    theme::{FONT_MONO, ThemeExt, Tokens, mix, radius, text},
};

/// What a colour says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
    Info,
}

impl Tone {
    pub fn color(self, tokens: &Tokens) -> Hsla {
        match self {
            Tone::Neutral => tokens.fg2,
            Tone::Accent => tokens.accent_text,
            Tone::Success => tokens.success,
            Tone::Warning => tokens.warning,
            Tone::Danger => tokens.danger,
            Tone::Info => tokens.info,
        }
    }
    pub fn fill(self, tokens: &Tokens) -> Hsla {
        match self {
            Tone::Neutral => tokens.control,
            Tone::Accent => tokens.accent_soft,
            Tone::Success => tokens.success_soft,
            Tone::Warning => tokens.warning_soft,
            Tone::Danger => tokens.danger_soft,
            Tone::Info => tokens.info_soft,
        }
    }
}

/// A short word about a thing: its loader, a state, a count.
#[derive(IntoElement)]
pub struct Badge {
    label: SharedString,
    /// Said by a tooltip when the badge is only an icon.
    hint: Option<SharedString>,
    tone: Tone,
    icon: Option<Lucide>,
    on_image: bool,
}

impl Badge {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self { label: label.into(), hint: None, tone: Tone::Neutral, icon: None, on_image: false }
    }
    /// Only an icon. What it says is told by a tooltip.
    pub fn mark(icon: Lucide, hint: impl Into<SharedString>) -> Self {
        Self { hint: Some(hint.into()), icon: Some(icon), ..Self::new("") }
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    pub fn icon(mut self, icon: Lucide) -> Self {
        self.icon = Some(icon);
        self
    }
    /// For a badge that lies on a picture.
    pub fn on_image(mut self) -> Self {
        self.on_image = true;
        self
    }
}

impl RenderOnce for Badge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let color = match (self.on_image, self.tone) {
            (true, Tone::Neutral) => gpui_kit::white(),
            // The plate is dark in both themes, the colours of the light one are not made for it.
            (true, tone) if !tokens.dark => mix(tone.color(&tokens), gpui_kit::white(), 0.55),
            (_, tone) => tone.color(&tokens),
        };
        div()
            .h(px(20.))
            .px(px(7.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .rounded(radius::CHIP)
            .text_size(text::TINY)
            .whitespace_nowrap()
            .map(|badge| match self.on_image {
                // Small text needs a darker ground than an icon, even over a white picture.
                true => badge.plate(&tokens).bg(black().opacity(0.62)),
                false => badge.bg(self.tone.fill(&tokens)),
            })
            .text_color(color)
            .when_some(self.icon, |badge, name| badge.child(icon(name, px(12.), color)))
            .map(|badge| match self.hint {
                Some(hint) => badge.id(hint.clone()).tooltip(tooltip(hint)).into_any_element(),
                None => badge.child(self.label).into_any_element(),
            })
    }
}

/// A key as it is printed on a keyboard.
#[derive(IntoElement)]
pub struct Key(SharedString);

impl Key {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self(name.into())
    }
}

impl RenderOnce for Key {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens();
        div()
            .h(px(24.))
            .min_w(px(24.))
            .px(px(7.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(radius::CHIP)
            .bg(tokens.surface3)
            .border_b_2()
            .border_color(tokens.line_strong)
            .font_family(FONT_MONO)
            .text_size(text::SMALL)
            .text_color(tokens.fg)
            .child(self.0)
    }
}

struct TooltipView(SharedString);

impl Render for TooltipView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A menu that was opened from the hinted element says more than the hint and lies in the same place.
        if Overlay::is_menu_open(window, cx) {
            return div();
        }
        let tokens = cx.tokens().clone();
        // The outer element keeps the plate clear of the pointer.
        div().pt(px(6.)).pl(px(4.)).child(
            div()
                .glass(&tokens, px(9.))
                .max_w(px(320.))
                .px(px(10.))
                .py(px(6.))
                .text_size(text::SMALL)
                .text_color(tokens.fg)
                .child(self.0.clone()),
        )
    }
}

/// The hint shown while the pointer rests on an element: `.tooltip(tooltip(text))`.
pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| TooltipView(text.clone())).into()
}
