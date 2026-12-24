use qaqr_ui::prelude::*;

use crate::{line, shelf};

struct Feedback;

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Feedback).into()
}

impl Render for Feedback {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let column = || div().w_full().flex().flex_col().gap(px(10.));
        div()
            .child(
                shelf("页内提示", cx).child(
                    column()
                        .child(Notice::new(Tone::Info, "游戏运行时改动会在下次启动后生效。").on_dismiss(|_, _| {}))
                        .child(Notice::new(Tone::Success, "已修复 12 个 Mod。"))
                        .child(
                            Notice::new(Tone::Warning, "游戏更新后有 3 个 Mod 无法套用：于万千宇宙之中、漫步于黄金之梦、晓歌。")
                                .title("部分 Mod 需要更新")
                                .action(Button::new("show", "查看").small()),
                        )
                        .child(InlineError::new("没有连上服务器").on_retry(|_, _| {})),
                ),
            )
            .child(
                shelf("进度", cx).child(
                    column()
                        .max_w(px(420.))
                        .child(ProgressBar::new(0.42).id("known"))
                        .child(ProgressBar::new(None).id("unknown"))
                        .child(ProgressBar::new(1.).id("done").tone(Tone::Success).thin())
                        .child(
                            line()
                                .child(ProgressRing::new(0.65))
                                .child(ProgressRing::new(0.3).size(px(32.)))
                                .child(Spinner::new())
                                .child(StatusDot::new(Tone::Success).label("运行中"))
                                .child(StatusDot::new(Tone::Neutral).label("未运行"))
                                .child(StatusDot::new(Tone::Danger).label("启动失败"))
                                .child(Badge::new("有冲突").tone(Tone::Warning))
                                .child(Key::new("Ctrl"))
                                .child(Key::new("F6")),
                        ),
                ),
            )
            .child(
                shelf("占位", cx).child(
                    line()
                        .child(Skeleton::new().width(px(120.)).height(px(120.)).corner(radius::CARD))
                        .child(column().w(px(220.)).child(Skeleton::new()).child(Skeleton::new().width(px(140.)))),
                ),
            )
            .child(
                shelf("空位置", cx).child(
                    div()
                        .w_full()
                        .h(px(230.))
                        .flex()
                        .child(
                            EmptyState::new(Lucide::PackageOpen, "这个角色还没有 Mod")
                                .detail("把压缩包拖到这里，或者去下载。")
                                .action(Button::new("import", "导入").primary())
                                .action(Button::new("browse", "去下载")),
                        )
                        .child(
                            EmptyState::new(Lucide::CloudOff, "列表没有加载出来")
                                .tone(Tone::Danger)
                                .action(Button::new("again", "重试")),
                        ),
                ),
            )
    }
}
