use std::path::Path;

use qaqr_ui::prelude::*;

struct Settings {
    on: bool,
}

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Settings { on: true }).into()
}

impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let switch = |id: &'static str| {
            Switch::new(id, self.on).on_change(cx.listener(|this, on, _, cx| {
                this.on = *on;
                cx.notify();
            }))
        };
        let folder = Path::new("D:\\SteamLibrary\\steamapps\\common\\一个很长的文件夹名称\\Endfield Game\\Endfield.exe");
        div()
            .flex()
            .flex_col()
            .gap(px(26.))
            .child(
                SettingGroup::new("启动")
                    .description("这些设置只影响从管理器启动的游戏。")
                    .action(Button::new("reset", "恢复默认").small().ghost())
                    .child(SettingRow::new("random", "随机进程名").control(switch("random-switch")))
                    .child(
                        SettingRow::new("hdr", "原生 HDR")
                            .badge(Badge::new("EFMR").tone(Tone::Accent))
                            .description("画面以 HDR 输出，需要显示器支持并在系统里打开。")
                            .note(Tone::Warning, "系统里没有打开 HDR，启动后不会生效")
                            .control(switch("hdr-switch")),
                    )
                    .child(
                        SettingRow::new("backend", "渲染方式")
                            .description("游戏运行时不能更改。")
                            .control(Select::new("backend-select", 0).option(0, "Vulkan").option(1, "DX11")),
                    )
                    .child(
                        SettingRow::new("scale", "界面大小").stacked().control(
                            Slider::new("scale-slider", 100.).range(80., 160.).step(5.).marks([100.]).unit("%").field(),
                        ),
                    ),
            )
            .child(
                SettingGroup::new("位置")
                    .child(
                        PathRow::new("game", "游戏程序", Some(folder))
                            .note(Tone::Success, "已找到，版本 1.4.2")
                            .on_open(|_, _| {})
                            .on_choose(|_, _| {})
                            .on_clear(|_, _| {}),
                    )
                    .child(
                        PathRow::new("downloads", "下载文件夹", None)
                            .description("没有设置时放在安装目录里。")
                            .on_choose(|_, _| {}),
                    ),
            )
            .child(
                SettingGroup::new("关于")
                    .child(InfoRow::new("版本", "2.0.0"))
                    .child(InfoRow::new("源提交", "a59e4f3b81c2").mono().copyable())
                    .child(InfoRow::new("显卡驱动", "过旧").tone(Tone::Warning))
                    .child(
                        div().py(px(4.)).child(
                            Disclosure::new("advanced", "高级").detail("3 项").child(
                                SettingRow::new("log", "详细日志").description("出问题时打开。").control(switch("log-switch")),
                            ),
                        ),
                    ),
            )
    }
}
