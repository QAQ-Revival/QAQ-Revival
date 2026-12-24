use qaqr_ui::prelude::*;

use crate::{samples::icon, shelf};

struct Charts;

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Charts).into()
}

impl Render for Charts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let days: Vec<SharedString> = (1..=30).map(|day| format!("12-{day:02}").into()).collect();
        let wave = |phase: f64| (0..30).map(|day| ((day as f64 * 0.4 + phase).sin() * 30. + 45.).round()).collect();
        let row = || div().flex().gap(px(30.));
        let cell = || div().flex_1().min_w_0().h(px(230.));
        let three = LineChart::new("three", days.clone())
            .series("角色", wave(1.))
            .series("武器", wave(2.4))
            .series("常驻", wave(4.));
        let months = (1..=12).fold(BarChart::new("months"), |chart, month| {
            chart.bar(format!("{month} 月"), (month * 37 % 90) as f64)
        });
        let ranks = [("莱万汀", 78.), ("洁尔佩塔", 64.), ("庄方宜", 41.), ("陈千语", 12.), ("赛希", 3.)];
        let ranks = ranks.into_iter().enumerate().fold(RankBars::new("ranks"), |bars, (index, (name, value))| {
            bars.row(name, value).picture(icon(index)).details("第 214 抽 · 2026-12-03")
        });
        let shares = ShareBar::new("shares").share("五星", 14.).hue(3).share("四星", 118.).hue(4).share("三星", 812.).hue(0);
        div()
            .child(
                shelf("折线", cx).child(
                    row()
                        .child(cell().child(LineChart::new("one", days).series("下载", wave(0.))))
                        .child(cell().child(three)),
                ),
            )
            .child(shelf("柱与排名", cx).child(row().child(cell().child(months)).child(cell().child(ranks))))
            .child(shelf("占比", cx).child(shares))
    }
}
