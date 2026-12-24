use qaqr_ui::prelude::*;

use crate::{line, shelf};

struct Choices {
    on: bool,
    checked: bool,
    mode: usize,
    quality: u32,
    tags: [bool; 5],
}

const TAGS: [&str; 5] = ["发型", "服装", "高清贴图", "需要 RabbitFX", "一个很长很长的标签名称用来看省略"];

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Choices { on: true, checked: true, mode: 0, quality: 100, tags: [true, false, true, false, false] }).into()
}

impl Render for Choices {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let segments = |id: &'static str| {
            Segmented::new(id, self.mode)
                .option(0, "全部")
                .count("128")
                .option(1, "已启用")
                .count("12")
                .option(2, "有冲突")
                .option(3, "不可用")
                .disabled(true)
                .on_change(cx.listener(|this, mode, _, cx| {
                    this.mode = *mode;
                    cx.notify();
                }))
        };
        let radio = RadioList::new("radio", self.mode)
            .option(0, "EFMR")
            .description("原生 Vulkan，只支持 NVIDIA 显卡")
            .option(1, "EFMI")
            .description("经过 XXMI 启动器，兼容旧 Mod")
            .option(2, "EFF")
            .option(3, "不可用")
            .disabled(true)
            .on_change(cx.listener(|this, mode, _, cx| {
                this.mode = *mode;
                cx.notify();
            }));
        let stepper = [50, 75, 100, 125, 150].into_iter().fold(
            Stepper::new("stepper", self.quality).on_change(cx.listener(|this, value, _, cx| {
                this.quality = *value;
                cx.notify();
            })),
            |stepper, value| stepper.option(value, format!("{value} %")),
        );
        let switches = line()
            .gap(px(20.))
            .child(Switch::new("switch", self.on).on_change(cx.listener(|this, on, _, cx| {
                this.on = *on;
                cx.notify();
            })))
            .child(Switch::new("switch-small", !self.on).small())
            .child(Switch::new("switch-off", true).disabled(true))
            .child(Checkbox::new("check", self.checked).label("同时删除下载的压缩包").on_change(cx.listener(
                |this, checked, _, cx| {
                    this.checked = *checked;
                    cx.notify();
                },
            )))
            .child(Checkbox::new("mixed", false).mixed(true).label("部分选中"))
            .child(Checkbox::new("check-off", true).label("不可用").disabled(true));
        let tags = chips().children(TAGS.iter().enumerate().map(|(index, tag)| {
            Chip::new(("tag", index), *tag).selected(self.tags[index]).count(format!("{}", index * 3 + 1)).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.tags[index] = !this.tags[index];
                    cx.notify();
                }),
            )
        }));
        let removable = chips()
            .child(Chip::new("removable", "已启用").selected(true).on_remove(|_, _, _| {}))
            .child(Chip::new("removable-2", "作者：caver").icon(Lucide::User).on_remove(|_, _, _| {}))
            .child(Chip::new("chip-off", "不可用").disabled(true).on_click(|_, _, _| {}));
        let checks = CheckList::new()
            .item(true, "显卡驱动 616.56 或更新")
            .item(false, "没有 nvngx_dlssnr.dll")
            .action(Button::new("get", "下载").small());
        div()
            .child(shelf("分段", cx).child(line().child(segments("segments")).child(segments("segments-small").small())))
            .child(shelf("开关与勾选", cx).child(switches))
            .child(shelf("单选", cx).child(div().max_w(px(520.)).child(radio)))
            .child(
                shelf("步进", cx)
                    .child(line().child(stepper).child(Stepper::new("off", 1).option(1, "自动").disabled(true))),
            )
            .child(shelf("标签", cx).child(tags).child(removable))
            .child(shelf("核对清单", cx).child(div().max_w(px(520.)).child(checks)))
    }
}
