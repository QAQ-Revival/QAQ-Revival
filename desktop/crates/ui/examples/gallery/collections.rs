use qaqr_ui::prelude::*;

use crate::samples::{NAMES, icon};

#[derive(Clone)]
struct Item {
    id: usize,
    name: SharedString,
    on: bool,
}

struct Library {
    grid: VirtualState,
    list: VirtualState,
    items: Vec<Item>,
    rows: Vec<Item>,
    selection: Selection<usize>,
    row: usize,
    collapsed: bool,
    choosing: bool,
}

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    let make = |count: usize| {
        let item = |id| Item { id, name: format!("{} {}", NAMES[id % 8], id + 1).into(), on: id % 3 == 0 };
        (0..count).map(item).collect()
    };
    cx.new(|cx| Library {
        grid: VirtualState::new(cx),
        list: VirtualState::new(cx),
        items: make(4000),
        rows: make(600),
        selection: Selection::default(),
        row: 1,
        collapsed: false,
        choosing: false,
    })
    .into()
}

impl Library {
    fn bar(&self, tokens: &Tokens) -> Div {
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(58.))
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(10.))
            .bar(tokens)
            .border_b_1()
            .border_color(tokens.line)
            .rounded_t(px(15.))
            .block_mouse_except_scroll()
    }

    fn cards(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let current = self.selection.current().and_then(|id| self.items.iter().position(|item| item.id == *id));
        div()
            .size_full()
            .child(
                VirtualGrid::new("mods", &self.grid, self.items.len(), cx.processor(|this, index: usize, _, cx| {
                    let item = &this.items[index];
                    let id = item.id;
                    CoverCard::new(("mod", id), item.name.clone())
                        // Some have no picture.
                        .when(id % 5 != 4, |card| card.picture(icon(id)))
                        .lines(2)
                        .badge(Badge::new(["EFMR", "EFF"][id % 2]).on_image())
                        .selected(this.selection.contains(&id))
                        .disabled(id % 7 == 5)
                        .choosing(this.choosing.then(|| this.selection.contains(&id)))
                        .trailing(Switch::new(("on", id), item.on).on_change(cx.listener(move |this, on: &bool, _, cx| {
                            if let Some(item) = this.items.iter_mut().find(|item| item.id == id) {
                                item.on = *on;
                            }
                            cx.notify();
                        })))
                        .action(IconButton::new(("pin", id), Lucide::Pin, "置顶").small().on_image())
                        .action(IconButton::new(("more", id), Lucide::Ellipsis, "更多").small().on_image())
                        .on_click(cx.listener(move |this, _, window, cx| this.pick(index, window, cx)))
                }))
                .min_width(px(190.))
                .top(px(58.))
                .key(cx.processor(|this, index: usize, _, _| this.items[index].id))
                .current(current)
                .on_select(cx.listener(|this, index: &usize, window, cx| this.pick(*index, window, cx)))
                .on_move(cx.listener(|this, moved: &Moved, _, cx| {
                    moved.apply(&mut this.items);
                    cx.notify();
                }))
                .on_receive(|drag, _| !drag.items().is_empty(), cx.listener(|this, received: &Received, _, cx| {
                    let row = this.rows.remove(received.drag.items()[0]);
                    this.items.insert(received.before, Item { id: row.id + 10_000, ..row });
                    cx.notify();
                })),
            )
            .child(
                self.bar(&tokens)
                    .child(div().text_size(text::TITLE).font_weight(FontWeight::SEMIBOLD).child("洁尔佩塔"))
                    .child(div().flex_1())
                    .child(Button::new("choose", "选择").icon(Lucide::ListChecks).on_click(cx.listener(|this, _, _, cx| {
                        this.choosing = !this.choosing;
                        cx.notify();
                    })))
                    .child(Button::new("insert", "在开头插入").on_click(cx.listener(|this, _, _, cx| {
                        let id = this.items.len() + 5000;
                        this.items.insert(0, Item { id, name: format!("新的 {id}").into(), on: true });
                        cx.notify();
                    })))
                    .child(IconButton::new("side", Lucide::PanelLeft, "收起列表").on_click(cx.listener(|this, _, _, cx| {
                        this.collapsed = !this.collapsed;
                        cx.notify();
                    }))),
            )
    }

    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.items[index].id;
        self.selection.pick(id, window.modifiers(), self.items.iter().map(|item| item.id));
        cx.notify();
    }

    fn characters(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let sections: Vec<usize> = self.rows.chunks(9).map(<[Item]>::len).collect();
        VirtualList::new("rows", &self.list, self.rows.len(), cx.processor(|this, index: usize, _, cx| {
            let row = &this.rows[index];
            ThumbRow::new(("row", row.id), row.name.clone())
                .picture(icon(row.id + 3))
                .note("明日方舟：终末地")
                .selected(this.row == index)
                .trailing(SharedString::from(format!("{}/{}", index % 4, 3 + index % 7)))
                .action(IconButton::new(("star", index), Lucide::Star, "收藏").small())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.row = index;
                    cx.notify();
                }))
        }))
        .item_height(px(52.))
        .sections(sections, px(32.), move |section, _, _| {
            div()
                .size_full()
                .flex()
                .items_center()
                .text_size(text::SMALL)
                .text_color(tokens.fg3)
                .child(format!("第 {} 组", section + 1))
        })
        .key(cx.processor(|this, index: usize, _, _| this.rows[index].id))
        .current(Some(self.row))
        .on_select(cx.listener(|this, index: &usize, _, cx| {
            this.row = *index;
            cx.notify();
        }))
        .on_move(cx.listener(|this, moved: &Moved, _, cx| {
            moved.apply(&mut this.rows);
            cx.notify();
        }))
    }
}

impl Render for Library {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let portrait = CharacterCard::new("portrait", "庄方宜").portrait(icon(4)).counts(2, 5);
        div()
            .relative()
            .h(px(760.))
            .child(
                Panes::new("panes", "gallery.panes")
                    .list(self.characters(cx))
                    .content(self.cards(cx))
                    .details(
                        div()
                            .p(px(16.))
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .child(div().h(px(300.)).child(portrait))
                            .child(format!("已选择 {} 个", self.selection.len())),
                    )
                    .details_width(px(240.), px(200.), px(360.))
                    .collapsed(self.collapsed),
            )
            .child(FileDrop::new("files").target(
                |paths, _| Some(DropPlan::new(format!("导入 {} 个 Mod", paths.len())).detail("洁尔佩塔")),
                |paths, _, cx| Toast::new(format!("{} 个文件", paths.len())).info().show(cx),
            ))
    }
}
