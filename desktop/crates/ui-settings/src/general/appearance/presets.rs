//! The colour presets as small windows drawn in their own colours, and the accent.

use qaqr_ui::{
    prelude::*,
    theme::{Appearance, PRESETS, Palette, Preset, contrast, from_hex},
};

use super::AppearancePage;

/// A window of this preset, small: the rail, an island with a line of text, the main action.
fn sample(palette: &Palette) -> impl IntoElement + use<> {
    let hex = from_hex;
    let accent = hex(palette.accent);
    let bar = |width: f32, color: Hsla| div().w(relative(width)).h(px(4.)).rounded_full().bg(color);
    div()
        .size_full()
        .rounded(radius::CARD)
        .bg(linear_gradient(
            140.,
            linear_color_stop(theme::mix(hex(palette.bg), accent, 0.24), 0.),
            linear_color_stop(hex(palette.bg), 0.75),
        ))
        .p(px(7.))
        .flex()
        .gap(px(6.))
        .child(div().w(px(12.)).flex_none().pt(px(4.)).flex().flex_col().items_center().gap(px(6.)).children(
            [accent, hex(palette.fg3), hex(palette.fg3)].map(|color| div().size(px(6.)).rounded(px(2.)).bg(color)),
        ))
        .child(
            div()
                .flex_1()
                .rounded(px(7.))
                .bg(hex(palette.raised))
                .p(px(9.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(bar(0.62, hex(palette.fg)))
                .child(bar(0.86, hex(palette.fg3)))
                .child(bar(0.46, hex(palette.fg3)))
                .child(div().flex_1())
                .child(div().flex().justify_end().child(div().w(px(30.)).h(px(12.)).rounded(px(4.)).bg(accent))),
        )
}

impl AppearancePage {
    pub(super) fn presets(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let chosen = cx.appearance().preset;
        div().py(px(14.)).grid().grid_cols(4).gap(px(14.)).children(PRESETS.iter().map(|preset: &'static Preset| {
            let active = preset.id == chosen;
            let palette = if tokens.dark { &preset.dark } else { &preset.light };
            div()
                .id(preset.id)
                .flex()
                .flex_col()
                .gap(px(7.))
                .cursor_pointer()
                .group(preset.id)
                .tooltip(qaqr_ui::label::tooltip(t!(format!("settings.palette.hints.{}", preset.id))))
                .child(
                    div().h(px(96.)).relative().child(sample(palette)).child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(radius::CARD)
                            .border_2()
                            .border_color(if active { tokens.accent } else { tokens.line })
                            .when(!active, |edge| {
                                edge.group_hover(preset.id, |style| style.border_color(tokens.line_strong))
                            }),
                    ),
                )
                .child(
                    div()
                        .text_center()
                        .text_size(text::SMALL)
                        .text_color(if active { tokens.accent_text } else { tokens.fg2 })
                        .when(active, |name| name.font_weight(FontWeight::SEMIBOLD))
                        .child(t!(format!("settings.palette.names.{}", preset.id))),
                )
                .on_click(cx.listener(move |page, _, _, cx| {
                    let appearance = Appearance { preset: preset.id, ..cx.appearance().clone() };
                    page.choose(appearance, cx);
                }))
        }))
    }

    pub(super) fn accent(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let own = cx.appearance().accent.is_some();
        let ratio = format!("{:.1}", contrast(tokens.accent_fg, tokens.accent));
        SettingRow::new("accent", t!("settings.palette.accent"))
            .description(t!("settings.palette.accentHint"))
            .note(Tone::Neutral, t!("settings.palette.accentContrast", ratio = ratio))
            .when(own, |row| {
                row.control(Button::new("accent-follow", t!("settings.palette.accentFollow")).ghost().on_click(
                    cx.listener(|page, _, _, cx| {
                        let appearance = Appearance { accent: None, ..cx.appearance().clone() };
                        page.choose(appearance, cx);
                    }),
                ))
            })
            .control(
                ColorField::new("accent-color", tokens.accent)
                    .on_change(cx.listener(|_, color: &Hsla, _, cx| {
                        // Shown while the user is still choosing, kept once that is done.
                        let appearance = Appearance { accent: Some(*color), ..cx.appearance().clone() };
                        theme::apply(appearance, cx);
                    }))
                    .on_commit(cx.listener(|page, color: &Hsla, _, cx| {
                        let appearance = Appearance { accent: Some(*color), ..cx.appearance().clone() };
                        page.choose(appearance, cx);
                    })),
            )
    }
}
