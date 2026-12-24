use std::time::Duration;

use qaqr_core::support::{
    dialogs::{self, MessageKind},
    task,
};
use qaqr_ui::prelude::*;

use crate::{line, shelf};

struct Dialogs {
    name: Entity<InputState>,
    last: SharedString,
}

pub fn view(window: &mut Window, cx: &mut App) -> AnyView {
    let name = cx.new(|cx| InputState::new(window, cx).default_value("日常"));
    cx.new(|_| Dialogs { name, last: "".into() }).into()
}

/// Covers the window, also a sheet it was opened from.
struct Cover;

impl Render for Cover {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().items_center().justify_center().child(
            Button::new("above", "在上面提问")
                .on_click(|_, window, cx| Question::new("在大图上面").then(window, cx, |_, _| {})),
        )
    }
}

impl Dialogs {
    fn ask(&mut self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        let answer = question.ask(window, cx);
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                this.last = format!("{answer:?}").into();
                cx.notify();
            });
        })
        .detach();
    }

    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (field, state) = (self.name.clone(), self.name.clone());
        let focus = self.name.focus_handle(cx);
        Dialog::new("重命名")
            .small()
            .focus(&focus)
            .body_with(move |_, _| Labeled::new("名称", TextField::of(&field)))
            .buttons(move |_, cx| {
                let empty = state.read(cx).value().trim().is_empty();
                vec![
                    DialogButton::cancel(),
                    DialogButton::new("保存")
                        .primary()
                        .disabled(empty)
                        .on_click(|_, cx| Toast::new("已改名").success().show(cx)),
                ]
            })
            .open(window, cx);
    }

    fn progress(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let progress = ProgressDialog::new("正在导入").on_cancel(|_, _| {}).open(window, cx);
        cx.spawn_in(window, async move |_, cx| {
            for step in 0..=20 {
                let _ = progress.update(cx, |progress, cx| {
                    progress.set("解压 Endfield_Yvonne.7z", Some(step as f32 / 20.), cx);
                    progress.detail(format!("textures/{step:03}.dds"), cx);
                });
                cx.background_executor().timer(Duration::from_millis(120)).await;
            }
            let _ = cx.update(|window, cx| finish(&progress, window, cx));
        })
        .detach();
    }

    fn sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Sheet::new("围巾与长外套")
            .subtitle("佩丽卡 · EFMR")
            .tools(|_, _| {
                IconButton::new("cover", Lucide::Maximize2, "铺满窗口").on_click(|_, window, cx| {
                    let cover = cx.new(|_| Cover);
                    FullWindow::open(cover, None, |_, _| {}, window, cx);
                })
            })
            .body_with(|_, _| {
                div().flex().flex_col().children((0..18usize).map(|index| {
                    SettingRow::new(("row", index), format!("第 {} 个选项", index + 1))
                        .description("内容在标题栏下面滚动。")
                        .control(Switch::new(("switch", index), index % 3 == 0))
                }))
            })
            .buttons(|_, _| {
                vec![DialogButton::new("恢复默认").leading(), DialogButton::cancel(), DialogButton::new("应用").primary()]
            })
            .open(window, cx);
    }
}

impl Render for Dialogs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let questions = line()
            .child(Button::new("confirm", "确认").on_click(cx.listener(|this, _, window, cx| {
                let question = Question::new("关闭游戏并应用？").detail("游戏需要重新启动才能换加载器。").action("关闭并应用");
                this.ask(question, window, cx);
            })))
            .child(Button::new("delete", "删除").danger().on_click(cx.listener(|this, _, window, cx| {
                let question = Question::new("删除 8 个 Mod？")
                    .detail("文件会移到回收站，可以从那里找回。")
                    .lines(["日常", "泳装", "礼服", "围巾与长外套 · 完整版本", "夜航", "雪原行动", "旧学院制服", "海滨假日"])
                    .check("同时删除下载的压缩包")
                    .action("删除")
                    .danger();
                this.ask(question, window, cx);
            })))
            .child(Button::new("three", "三个答案").on_click(cx.listener(|this, _, window, cx| {
                let question = Question::new("已经有同名的 Mod").warning().button("保留两个").action("替换");
                this.ask(question, window, cx);
            })))
            .child(Button::new("two", "连着两个").on_click(cx.listener(|this, _, window, cx| {
                this.ask(Question::new("第一个问题").action("好"), window, cx);
                this.ask(Question::new("第二个问题").action("好"), window, cx);
            })))
            .child(Button::new("work", "边做边等").on_click(cx.listener(|this, _, window, cx| {
                let question = Question::new("清除缓存？").action("清除").run(|_, _, cx| {
                    let timer = cx.background_executor().timer(Duration::from_millis(1200));
                    Some(cx.spawn(async move |_| {
                        timer.await;
                        Err(anyhow::anyhow!("有文件正在使用"))
                    }))
                });
                this.ask(question, window, cx);
            })))
            .child(Button::new("worker", "来自后台").on_click(cx.listener(|_, _, _, cx| {
                let answer = task::run(|| dialogs::confirm(MessageKind::Warning, "游戏正在运行", "关闭后再更新加载器？", "关闭游戏"));
                cx.spawn(async move |this, cx| {
                    let answer = answer.await;
                    let _ = this.update(cx, |this, cx| {
                        this.last = format!("后台得到 {answer}").into();
                        cx.notify();
                    });
                })
                .detach();
            })))
            .child(self.last.clone());
        let layers = line()
            .child(Button::new("rename", "表单").on_click(cx.listener(|this, _, window, cx| this.rename(window, cx))))
            .child(Button::new("progress", "进度").on_click(cx.listener(|this, _, window, cx| this.progress(window, cx))))
            .child(Button::new("sheet", "侧面板").on_click(cx.listener(|this, _, window, cx| this.sheet(window, cx))));
        let toasts = line()
            .child(Button::new("toast", "完成").on_click(|_, _, cx| {
                Toast::new("已删除「日常」").success().action("撤销", |_, _| {}).show(cx);
            }))
            .child(Button::new("toast-error", "失败").on_click(|_, _, cx| {
                Toast::new("没有导入成功").danger().detail("压缩包需要密码。").show(cx);
            }))
            .child(Button::new("toast-progress", "进行中").on_click(|_, _, cx| {
                Toast::new("正在下载 3 个文件").key("download").progress(Some(0.4)).show(cx);
            }))
            .child(Button::new("toast-plain", "普通").on_click(|_, _, cx| Toast::new("已复制").show(cx)));
        div()
            .child(shelf("问题", cx).child(questions))
            .child(shelf("对话框与侧面板", cx).child(layers))
            .child(shelf("消息", cx).child(toasts))
    }
}
