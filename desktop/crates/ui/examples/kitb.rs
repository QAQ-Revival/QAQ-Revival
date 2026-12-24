//! Grids, lists, panes and cards with made-up data: `cargo run -p qaqr-ui --example kitb`.

use qaqr_ui::{ambient::{Ambient, Scene}, prelude::*};
use std::path::PathBuf;

const ICONS: [&str; 9] = [
    "arknights.jpg", "azur-promilia.jpg", "endfield.jpg", "genshin-impact.png", "honkai-star-rail.png",
    "neverness-to-everness.jpg", "silver-palace.jpg", "wuthering-waves.jpg", "zzz.png",
];

fn picture(index: usize) -> Picture {
    let folder = PathBuf::from(std::env::var("QAQR_FIXTURES").unwrap_or("D:/StudioProjects/QAQR-wt/fixtures/icons".into()));
    Picture::file(folder.join(ICONS[index % ICONS.len()]))
}

#[derive(Clone)]
struct Item {
    id: usize,
    name: SharedString,
    on: bool,
}

struct Gallery {
    ambient: Entity<Ambient>,
    grid: VirtualState,
    list: VirtualState,
    items: Vec<Item>,
    rows: Vec<Item>,
    selection: Selection<usize>,
    row: usize,
    collapsed: bool,
    choosing: bool,
}

impl Gallery {
    fn new(cx: &mut Context<Self>) -> Self {
        let names = ["日常", "泳装", "礼服", "围巾与长外套 · 完整版本，带可拆卸的披风", "夜航", "雪原行动", "旧学院制服", "海滨假日"];
        let make = |count: usize| {
            (0..count).map(|id| Item { id, name: format!("{} {}", names[id % 8], id + 1).into(), on: id % 3 == 0 }).collect()
        };
        let ambient = cx.new(|_| Ambient::default());
        ambient.update(cx, |ambient, cx| {
            ambient.show(Scene::Glow("D:/StudioProjects/QAQR-wt/fixtures/icons/endfield.jpg".into()), cx)
        });
        Self {
            ambient,
            grid: VirtualState::new(cx),
            list: VirtualState::new(cx),
            items: make(4000),
            rows: make(600),
            selection: Selection::default(),
            row: 1,
            collapsed: false,
            choosing: false,
        }
    }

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
                        .picture(picture(id))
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
                .picture(picture(row.id + 3))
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

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        div()
            .size_full()
            .relative()
            .font_family(theme::FONT)
            .text_size(text::BODY)
            .text_color(tokens.fg)
            .child(self.ambient.clone())
            .child(
                div().absolute().inset_0().p(px(8.)).child(
                    Panes::new("panes", "kitb.panes")
                        .list(self.characters(cx))
                        .content(self.cards(cx))
                        .details(
                            div().p(px(16.)).flex().flex_col().gap(px(12.)).child(
                                div().h(px(300.)).child(
                                    CharacterCard::new("portrait", "庄方宜").portrait(picture(4)).counts(2, 5),
                                ),
                            ).child(format!("已选择 {} 个", self.selection.len())),
                        )
                        .collapsed(self.collapsed),
                ),
            )
            .child(FileDrop::new("files").target(
                |paths, _| Some(DropPlan::new(format!("导入 {} 个 Mod", paths.len())).detail("洁尔佩塔")),
                |paths, _, _| println!("dropped {paths:?}"),
            ))
    }
}

fn main() {
    // The gallery never reads or writes the user's own preferences.
    for name in ["QAQR_USER_DATA", "QAQR_DATA_DIR"] {
        if std::env::var_os(name).is_none() {
            let folder = std::env::temp_dir().join("qaqr-gallery").join(name);
            // SAFETY: no other thread is running yet.
            unsafe { std::env::set_var(name, folder) };
        }
    }
    if std::env::var("KITB_LIGHT").is_ok() {
        qaqr_core::prefs::set("qaqr.theme", "light");
    }
    gpui_kit::application().with_assets(qaqr_ui::Assets).run(|cx| {
        gpui_kit::init(cx);
        qaqr_ui::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1440.), px(900.)), cx))),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_, cx| cx.new(Gallery::new)).detach_and_log_err(cx);
    });
}
