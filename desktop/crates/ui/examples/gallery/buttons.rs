use qaqr_ui::prelude::*;

use crate::{line, shelf};

struct Buttons {
    star: bool,
}

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Buttons { star: true }).into()
}

fn row(size: &'static str, change: fn(Button) -> Button) -> Div {
    let button = |index: usize, label: &'static str| Button::new((size, index), label);
    line().children(
        [
            button(0, "启用").primary().icon(Lucide::Check),
            button(1, "打开文件夹").icon(Lucide::FolderOpen),
            button(2, "取消").ghost(),
            button(3, "删除").danger().icon(Lucide::Trash),
            button(4, "导入中").loading(true),
            button(5, "不可用").disabled(true),
            button(6, "已筛选").selected(true).icon(Lucide::ListFilter),
        ]
        .map(change),
    )
}

impl Render for Buttons {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let star = self.star;
        div()
            .child(shelf("大", cx).child(row("large", Button::large)))
            .child(shelf("普通", cx).child(row("normal", |button| button)))
            .child(shelf("小", cx).child(row("small", Button::small)))
            .child(
                shelf("图标", cx).child(
                    line()
                        .child(IconButton::new("star", Lucide::Star, "收藏").active(star).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.star = !this.star;
                                cx.notify();
                            },
                        )))
                        .child(IconButton::new("refresh", Lucide::RefreshCw, "刷新"))
                        .child(IconButton::new("filled", Lucide::Pencil, "重命名").filled())
                        .child(IconButton::new("delete", Lucide::Trash, "删除").danger())
                        .child(IconButton::new("busy", Lucide::Download, "下载中").loading(true))
                        .child(IconButton::new("off", Lucide::Upload, "不可用").disabled(true))
                        .child(IconButton::new("small", Lucide::X, "关闭").small())
                        .child(IconButton::new("over", Lucide::Maximize2, "全屏").on_image())
                        .child(IconButton::new("over-on", Lucide::Star, "收藏").on_image().active(true)),
                ),
            )
    }
}
