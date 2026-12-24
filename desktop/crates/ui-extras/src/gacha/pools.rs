//! The pools with how many pulls each has had since its last five-star.

use qaqr_core::view::gacha::thousands;
use qaqr_ui::prelude::*;

use super::GachaPage;

/// A number that may only be a lower bound.
pub(super) fn pity(count: u64, lower_bound: bool) -> String {
    if lower_bound { t!("gacha.lowerBound", count = thousands(count)) } else { thousands(count) }
}

impl GachaPage {
    fn pool_row(
        &self,
        id: Option<u32>,
        title: String,
        note: String,
        pity: Option<(u64, bool)>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let selected = self.pool == id;
        let title_color = if selected { tokens.accent_text } else { tokens.fg };
        div()
            .id(("pool", id.unwrap_or_default() as usize))
            .min_h(px(52.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(11.))
            .cursor_pointer()
            .when(selected, |row| row.bg(tokens.accent_soft))
            .when(!selected, |row| row.hover(|style| style.bg(tokens.hover)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .truncate()
                            .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .text_color(title_color)
                            .child(title),
                    )
                    .child(div().truncate().text_size(text::SMALL).text_color(tokens.fg3).child(note)),
            )
            .children(pity.map(|(count, lower_bound)| {
                let hint = format!("{} {}", t!("gacha.pity"), self::pity(count, lower_bound));
                div()
                    .id("pity")
                    .flex_none()
                    .font_family(theme::FONT_DISPLAY)
                    .text_size(text::TITLE)
                    .text_color(title_color)
                    .child(count.to_string())
                    .tooltip(qaqr_ui::label::tooltip(hint))
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.show(id, cx)))
    }

    pub(super) fn render_pools(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let state = self.state.as_ref();
        let summary = state.and_then(|state| state.summary.clone()).unwrap_or_default();
        let account = state.and_then(|state| state.snapshot.as_ref()).map(|snapshot| {
            let region = t!(format!("gacha.{}", snapshot.region().id()));
            (format!("UID {}", snapshot.player_id()), format!("{region} · {}", snapshot.server_id()))
        });
        let note = |total: u64, five: u64| format!("{} {} · 5★ {five}", t!("gacha.total"), thousands(total));
        let mut rows = vec![
            self.pool_row(None, t!("gacha.overview"), note(summary.total, summary.five), None, cx).into_any_element(),
        ];
        for pool in &summary.pools {
            let text = note(pool.total, pool.five.len() as u64);
            let pity = Some((pool.pity, pool.pity_lower_bound));
            rows.push(self.pool_row(Some(pool.id), pool.name.clone(), text, pity, cx).into_any_element());
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(60.))
                    .px(px(18.))
                    .flex()
                    .flex_col()
                    .flex_none()
                    .justify_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .line_height(px(24.))
                            .font_family(theme::FONT_DISPLAY)
                            .text_size(text::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t!("gacha.title")),
                    )
                    .children(account.map(|(uid, server)| {
                        div()
                            .id("account")
                            .truncate()
                            .line_height(px(18.))
                            .text_size(text::SMALL)
                            .text_color(tokens.fg3)
                            .tooltip(qaqr_ui::label::tooltip(server.clone()))
                            .child(format!("{uid} · {server}"))
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(ScrollArea::new("pools").child(div().p(px(8.)).pt(px(2.)).flex().flex_col().gap(px(2.)).children(rows))),
            )
    }
}
