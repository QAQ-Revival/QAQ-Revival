//! One pool, or all of them: the numbers, the charts and the list of entries.

use qaqr_core::{
    api::wuwa::PoolSummary,
    view::{
        dates,
        gacha::{Pull, average, months, spread, thousands},
    },
};
use qaqr_ui::prelude::*;

use super::{GachaPage, Rarity, pools::pity};

const BAR: Pixels = px(60.);
const ROW: Pixels = px(40.);

/// A large number above what it counts.
fn figure(value: String, label: String, strong: bool, tokens: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .font_family(theme::FONT_DISPLAY)
                .text_size(text::DISPLAY)
                .line_height(px(34.))
                .text_color(if strong { tokens.accent_text } else { tokens.fg })
                .child(value),
        )
        .child(div().text_size(text::SMALL).text_color(tokens.fg3).child(label))
}

fn percent(rate: f64) -> String {
    format!("{rate:.2} %")
}

fn heading(text: String) -> Div {
    div().text_size(text::LARGE).font_weight(FontWeight::SEMIBOLD).child(text)
}

impl GachaPage {
    fn figures(&self, tokens: &Tokens) -> impl IntoElement + use<> {
        let summary = self.state.as_ref().and_then(|state| state.summary.clone()).unwrap_or_default();
        let figures: Vec<_> = match self.shown_pool() {
            Some(pool) => {
                let average = average(pool).map(|average| format!("{average:.1}"));
                let mut figures = vec![
                    figure(pity(pool.pity, pool.pity_lower_bound), t!("gacha.pity"), true, tokens),
                    figure(thousands(pool.total), t!("gacha.total"), false, tokens),
                    figure(pool.five.len().to_string(), t!("gacha.five"), false, tokens),
                    figure(thousands(pool.four), t!("gacha.four"), false, tokens),
                    figure(percent(pool.rate), t!("gacha.rate"), false, tokens),
                ];
                figures.extend(average.map(|average| figure(average, t!("desktop.gacha.average"), false, tokens)));
                figures
            }
            None => vec![
                figure(thousands(summary.total), t!("gacha.total"), false, tokens),
                figure(thousands(summary.five), t!("gacha.five"), true, tokens),
                figure(thousands(summary.four), t!("gacha.four"), false, tokens),
                figure(percent(summary.rate), t!("gacha.rate"), false, tokens),
            ],
        };
        div().flex().flex_wrap().gap_x(px(44.)).gap_y(px(16.)).children(figures)
    }

    fn charts(&self, pool: &PoolSummary) -> impl IntoElement + use<> {
        let snapshot = self.state.as_ref().and_then(|state| state.snapshot.as_ref());
        let months = snapshot.and_then(|snapshot| snapshot.pools.get(&pool.id)).map(|records| months(records));
        let months = months.unwrap_or_default();
        let spread = spread(pool);
        let chart = |title: String, chart: BarChart| {
            let chart = div().h(px(150.)).child(chart);
            div().flex_1().min_w(px(260.)).flex().flex_col().gap(px(12.)).child(heading(title)).child(chart)
        };
        div()
            .flex()
            .flex_wrap()
            .gap(px(32.))
            .when(!spread.is_empty(), |row| {
                let mut bars = BarChart::new("spread");
                for (from, to, count) in spread {
                    bars = bars.bar(format!("{from}–{to}"), count as f64);
                }
                row.child(chart(t!("desktop.gacha.spread"), bars))
            })
            .when(months.len() > 1, |row| {
                let mut bars = BarChart::new("months");
                for month in months {
                    bars = bars.bar(month.name, month.total as f64);
                }
                row.child(chart(t!("desktop.gacha.months"), bars))
            })
    }

    /// All pools below each other, with their numbers in columns.
    fn table(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let cell = || div().w(px(96.)).flex_none().text_right();
        let line = || div().h(ROW).px(px(10.)).mx(px(-10.)).flex().items_center().gap(px(8.));
        let columns = ["total", "five", "four", "rate", "pity"];
        let head = line()
            .text_size(text::SMALL)
            .text_color(tokens.fg3)
            .child(div().flex_1().min_w_0().child(t!("gacha.pool")))
            .children(columns.map(|name| cell().child(t!(format!("gacha.{name}")))));
        let rows: Vec<_> = self
            .pools()
            .iter()
            .map(|pool| {
                let id = pool.id;
                line()
                    .id(("row", id as usize))
                    .rounded(radius::CONTROL)
                    .cursor_pointer()
                    .hover(|style| style.bg(tokens.hover))
                    .child(div().flex_1().min_w_0().truncate().child(pool.name.clone()))
                    .child(cell().child(thousands(pool.total)))
                    .child(cell().text_color(tokens.accent_text).child(pool.five.len().to_string()))
                    .child(cell().child(thousands(pool.four)))
                    .child(cell().child(percent(pool.rate)))
                    .child(cell().child(pity(pool.pity, pool.pity_lower_bound)))
                    .on_click(cx.listener(move |this, _, _, cx| this.show(Some(id), cx)))
            })
            .collect();
        div().flex().flex_col().child(head).child(qaqr_ui::surface::hairline(&tokens)).children(rows)
    }

    /// What stands above the entries and scrolls along with them.
    fn header(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let notices = self.notices(cx);
        let mut header = div()
            .w_full()
            .px(px(8.))
            .pt(px(12.))
            .pb(px(8.))
            .flex()
            .flex_col()
            .gap(px(28.))
            .when(!notices.is_empty(), |header| {
                header.child(div().flex().flex_col().gap(px(8.)).children(notices))
            })
            .children(self.progress_line(cx))
            .child(self.figures(&tokens));
        let pool = self.shown_pool().cloned();
        header = match &pool {
            Some(pool) => header.child(self.charts(pool)),
            None => {
                let note = div().text_size(text::SMALL).text_color(tokens.fg3).line_height(relative(1.5));
                header.child(self.table(cx)).child(note.child(t!("gacha.retention")))
            }
        };
        let count = |quality: u64| self.pulls.iter().filter(|pull| pull.quality == quality).count().to_string();
        let choice = Segmented::new("rarity", self.rarity)
            .small()
            .option(Rarity::Five, t!("gacha.five"))
            .count(count(5))
            .option(Rarity::Four, t!("gacha.four"))
            .count(count(4))
            .option(Rarity::All, t!("desktop.gacha.all"))
            .count(self.pulls.len().to_string())
            .on_change(cx.listener(|this, rarity: &Rarity, _, cx| this.set_rarity(*rarity, cx)));
        header.child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(heading(t!("desktop.gacha.entries")))
                .child(choice)
                .child(div().flex_1())
                .children(pool.map(|pool| {
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(text::SMALL)
                        .text_color(tokens.fg3)
                        .child(t!("gacha.range", first = pool.first, last = pool.last))
                })),
        )
    }

    fn entry(&self, pull: &Pull, longest: u64, tokens: &Tokens) -> AnyElement {
        let color = match pull.quality {
            5 => tokens.accent_text,
            4 => tokens.fg,
            _ => tokens.fg3,
        };
        let name = if pull.count > 1 { format!("{} × {}", pull.name, pull.count) } else { pull.name.clone() };
        let quiet = || div().text_size(text::SMALL).text_color(tokens.fg3);
        // The pools have no announced limit in the records, so the longest wait is the measure.
        let share = pull.pity.map(|pity| pity as f32 / longest.max(1) as f32);
        div()
            .size_full()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(tokens.line)
            .child(
                div()
                    .w(px(176.))
                    .flex_none()
                    .truncate()
                    .font_weight(if pull.quality == 5 { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                    .text_color(color)
                    .child(name),
            )
            .when(self.rarity == Rarity::All, |row| {
                row.child(quiet().w(px(24.)).flex_none().child(format!("{}★", pull.quality)))
            })
            .child(match self.pool {
                Some(_) => quiet().w(px(40.)).flex_none().child(pull.kind.clone()),
                None => quiet().w(px(150.)).flex_none().truncate().child(pull.banner.clone()),
            })
            .child(div().flex_1().min_w(px(40.)).children(share.map(|share| {
                div().h(px(6.)).w_full().rounded_full().bg(tokens.control).child(
                    div().h_full().w(relative(share.clamp(0.02, 1.))).rounded_full().bg(if pull.quality == 5 {
                        tokens.accent
                    } else {
                        tokens.control_press
                    }),
                )
            })))
            .child(
                div()
                    .w(px(64.))
                    .flex_none()
                    .text_right()
                    .children(pull.pity.map(|count| pity(count, pull.lower_bound))),
            )
            .child(quiet().w(px(130.)).flex_none().text_right().child(pull.time.clone()))
            .into_any_element()
    }

    pub(super) fn render_detail(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let title = self.shown_pool().map_or_else(|| t!("gacha.overview"), |pool| pool.name.clone());
        let updated = self.state.as_ref().and_then(|state| state.snapshot.as_ref()).map(|snapshot| {
            t!("gacha.updated", time = dates::written(&snapshot.fetched_at))
        });
        let actions = self.actions(cx).into_any_element();
        let header = self.header(cx).into_any_element();
        let (pulls, listed) = (self.pulls.clone(), self.listed.clone());
        let count = listed.len();
        let longest = listed.iter().filter_map(|index| pulls[*index].pity).max().unwrap_or(1);
        let nothing = (count == 0).then(|| {
            let text = if self.rarity == Rarity::Five { t!("gacha.noFive") } else { t!("common.status.noResults") };
            div().py(px(32.)).flex().justify_center().text_color(tokens.fg3).child(text)
        });
        let mut list = VirtualList::new(
            "entries",
            &self.list,
            count,
            cx.processor(move |this, item: usize, _, cx| {
                let tokens = cx.tokens().clone();
                this.entry(&pulls[listed[item]], longest, &tokens)
            }),
        )
        .item_height(ROW)
        .gap(px(0.))
        .padding(px(12.))
        .top(BAR)
        .header(header);
        if let Some(nothing) = nothing {
            list = list.footer(nothing);
        }
        div().relative().size_full().overflow_hidden().child(list).child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(BAR)
                .rounded_t(radius::ISLAND - px(1.))
                .bar(&tokens)
                .border_b_1()
                .border_color(tokens.line)
                .px(px(20.))
                .flex()
                .items_center()
                .gap(px(12.))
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
                                .line_height(px(24.))
                                .font_family(theme::FONT_DISPLAY)
                                .text_size(text::TITLE)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .children(updated.map(|text| {
                            let line = div().truncate().line_height(px(18.)).text_size(text::SMALL);
                            line.text_color(tokens.fg3).child(text)
                        })),
                )
                .child(actions),
        )
    }
}
