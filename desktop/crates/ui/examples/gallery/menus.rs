use qaqr_ui::prelude::*;

use crate::{line, shelf};

struct Menus {
    sort: usize,
    loaders: [bool; 3],
    backend: Option<usize>,
    character: Option<usize>,
    last: SharedString,
}

const SORTS: [&str; 4] = ["名称", "最近使用", "导入时间", "大小"];
const LOADERS: [&str; 3] = ["EFMR", "EFMI", "EFF"];
const NAMES: [&str; 15] = [
    "佩丽卡", "别礼", "洁尔佩塔", "庄方宜", "艾尔黛拉", "莱万汀", "陈千语", "伊冯", "赛希", "秋栗", "余烬", "汤汤", "萤石",
    "弧光", "昼雪",
];

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Menus { sort: 1, loaders: [true, false, false], backend: Some(0), character: Some(2), last: "".into() })
        .into()
}

impl Menus {
    fn note(&mut self, text: &'static str, cx: &mut Context<Self>) {
        self.last = text.into();
        cx.notify();
    }

    fn actions(&mut self, cx: &mut Context<Self>) -> Menu {
        Menu::new()
            .title("围巾与长外套 · 完整版本")
            .item(
                MenuItem::new("打开文件夹")
                    .icon(Lucide::FolderOpen)
                    .shortcut("Ctrl+O")
                    .on_click(cx.listener(|this, _, _, cx| this.note("打开文件夹", cx))),
            )
            .item(
                MenuItem::new("重命名")
                    .icon(Lucide::Pencil)
                    .shortcut("F2")
                    .on_click(cx.listener(|this, _, _, cx| this.note("重命名", cx))),
            )
            .item(MenuItem::new("移动到角色").icon(Lucide::UserRound).submenu(view_menu(cx, |_, _, cx| {
                Menu::new().items(NAMES.iter().take(6).map(|name| {
                    MenuItem::new(*name).on_click(cx.listener(move |this, _, _, cx| this.note(name, cx)))
                }))
            })))
            .separator()
            .item(
                MenuItem::new("修复 Mod")
                    .icon(Lucide::Wrench)
                    .description("游戏更新后贴图不对时使用")
                    .on_click(cx.listener(|this, _, _, cx| this.note("修复", cx))),
            )
            .item(MenuItem::new("导出").icon(Lucide::Share).disabled(true))
            .separator()
            .item(
                MenuItem::new("移入回收站")
                    .icon(Lucide::Trash)
                    .shortcut("Del")
                    .danger()
                    .on_click(cx.listener(|this, _, _, cx| this.note("删除", cx))),
            )
    }

    fn sorting(&mut self, cx: &mut Context<Self>) -> Menu {
        Menu::new().heading("排序方式").items(SORTS.iter().enumerate().map(|(index, name)| {
            MenuItem::choice(*name, index == self.sort).on_click(cx.listener(move |this, _, _, cx| {
                this.sort = index;
                cx.notify();
            }))
        }))
    }

    fn filters(&mut self, cx: &mut Context<Self>) -> Menu {
        Menu::new().heading("加载器").items(LOADERS.iter().enumerate().map(|(index, name)| {
            MenuItem::check(*name, self.loaders[index]).trailing(format!("{}", 40 - index * 13)).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.loaders[index] = !this.loaders[index];
                    cx.notify();
                },
            ))
        }))
    }
}

impl Render for Menus {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let active = self.loaders.iter().filter(|on| **on).count();
        let buttons = line()
            .child(Button::new("sort", SORTS[self.sort]).icon(Lucide::ArrowUpDown).menu(view_menu(cx, |this, _, cx| this.sorting(cx))))
            .child(FilterMenu::new("filters", view_menu(cx, |this, _, cx| this.filters(cx))).active(active).on_clear(
                cx.listener(|this, _, _, cx| {
                    this.loaders = [false; 3];
                    cx.notify();
                }),
            ))
            .child(IconButton::new("more", Lucide::Ellipsis, "更多").menu(view_menu(cx, |this, _, cx| this.actions(cx))))
            .child(Button::new("panel", "任意内容").popover(|_, _| {
                div().p(px(14.)).w(px(260.)).flex().flex_col().gap(px(10.)).child("面板里可以放任何东西。").child(
                    Button::new("done", "知道了").small().on_click(|_, window, cx| close_popup(window, cx)),
                )
            }))
            .child(format!("上次选择：{}", self.last));
        let area = div()
            .id("area")
            .h(px(90.))
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::CARD)
            .bg(tokens.control)
            .text_color(tokens.fg3)
            .child("在这里点右键")
            .context_menu(view_menu(cx, |this, _, cx| this.actions(cx)));
        let select = |id: &'static str| {
            Select::new(id, self.backend)
                .group("推荐")
                .option(0, "EFMR")
                .icon(Lucide::Zap)
                .description("原生 Vulkan")
                .group("经过 XXMI")
                .option(1, "Vulkan over DX12")
                .icon(Lucide::Layers)
                .option(2, "DX11")
                .icon(Lucide::Box)
                .disabled(true)
                .on_change(cx.listener(|this, value, _, cx| {
                    this.backend = Some(*value);
                    cx.notify();
                }))
        };
        div()
            .child(shelf("按钮菜单", cx).child(buttons))
            .child(shelf("右键菜单", cx).child(area))
            .child(
                shelf("下拉", cx).child(
                    line()
                        .child(select("backend"))
                        .child(select("backend-small").small().width(px(150.)))
                        .child(Select::<usize>::new("empty", None).placeholder("选择显示器").option(0, "主显示器"))
                        .child(Select::new("busy", 0).option(0, "正在应用").busy(true))
                        .child(Select::new("locked", 0).option(0, "不可用").locked(true)),
                ),
            )
            .child(
                shelf("可搜索的下拉", cx).child(
                    line().child(
                        Combobox::new("character", self.character)
                            .options(NAMES.iter().copied().enumerate())
                            .placeholder("选择角色")
                            .on_change(cx.listener(|this, value, _, cx| {
                                this.character = Some(*value);
                                cx.notify();
                            })),
                    ),
                ),
            )
    }
}
