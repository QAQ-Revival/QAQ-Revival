//! The main window: the rail on the left, the bar on top, the page in between.

use qaqr_ui::{
    ambient::{Ambient, Scene},
    button::ButtonKind,
    label::tooltip,
    motion,
    prelude::*,
};
use std::path::PathBuf;

pub fn open(cx: &mut App) {
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions { title: Some("QAQ-Revival".into()), appears_transparent: true, ..Default::default() }),
        window_min_size: Some(size(px(960.), px(640.))),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1440.), px(900.)), cx))),
        ..Default::default()
    };
    gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| Shell::new(window, cx))).detach_and_log_err(cx);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Library,
    Downloads,
    Presets,
    Game,
    Settings,
}

struct Shell {
    ambient: Entity<Ambient>,
    tab: Tab,
    game: usize,
    enabled: Vec<bool>,
    selected: usize,
    character: usize,
}

const GAMES: [(&str, &str); 6] = [
    ("endfield", "明日方舟：终末地"),
    ("arknights", "明日方舟"),
    ("wuthering-waves", "鸣潮"),
    ("genshin-impact", "原神"),
    ("zzz", "绝区零"),
    ("honkai-star-rail", "崩坏：星穹铁道"),
];

fn game_icon(id: &str) -> PathBuf {
    let folder = PathBuf::from("D:/StudioProjects/QAQR-wt/fixtures/icons");
    ["png", "jpg"].iter().map(|kind| folder.join(format!("{id}.{kind}"))).find(|path| path.exists()).unwrap_or_default()
}

fn covers() -> &'static Vec<PathBuf> {
    static COVERS: std::sync::OnceLock<Vec<PathBuf>> = std::sync::OnceLock::new();
    COVERS.get_or_init(|| {
        let folder = PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("QAQ-Revival/character-image-cache");
        let mut files: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
        files.sort();
        files.truncate(40);
        files
    })
}

impl Shell {
    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let ambient = cx.new(|_| Ambient::default());
        ambient.update(cx, |ambient, cx| ambient.show(Scene::Glow(game_icon(GAMES[0].0)), cx));
        Self { ambient, tab: Tab::Library, game: 0, enabled: (0..24).map(|index| index % 3 == 0).collect(), selected: 1, character: 2 }
    }

    fn rail(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let tabs = [
            (Tab::Library, Lucide::LayoutGrid, "Mod 库"),
            (Tab::Downloads, Lucide::Compass, "下载"),
            (Tab::Presets, Lucide::Layers, "预设"),
            (Tab::Game, Lucide::Gamepad2, "游戏"),
            (Tab::Settings, Lucide::Settings2, "设置"),
        ];
        let position = tabs.iter().position(|tab| tab.0 == self.tab).unwrap_or(0) as f32;
        let position = motion::animate("rail-tab", position, motion::NORMAL, window, cx);
        let item = px(60.);
        div()
            .w(px(76.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .h(px(60.))
                    .w_full()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .child(icon(Lucide::Layers2, px(24.), tokens.accent)),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .absolute()
                            .top(item * position)
                            .left(px(8.))
                            .w(px(60.))
                            .h(px(56.))
                            .rounded(px(14.))
                            .bg(tokens.accent_soft)
                            .child(
                                div()
                                    .absolute()
                                    .left(px(-8.))
                                    .top(px(18.))
                                    .w(px(3.))
                                    .h(px(20.))
                                    .rounded_r(px(3.))
                                    .bg(tokens.accent),
                            ),
                    )
                    .children(tabs.into_iter().map(|(tab, name, label)| {
                        let active = tab == self.tab;
                        let color = if active { tokens.accent_text } else { tokens.fg2 };
                        div()
                            .id(label)
                            .group(label)
                            .w(px(76.))
                            .h(item)
                            .pb(px(4.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(5.))
                            .cursor_pointer()
                            .text_size(text::TINY)
                            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                            .text_color(color)
                            .when(!active, |tab| tab.hover(|style| style.text_color(tokens.fg)))
                            .child(icon(name, px(20.), color))
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.tab = tab;
                                cx.notify();
                            }))
                    })),
            )
            .child(div().flex_1())
            .child(div().w(px(28.)).h(px(1.)).mb(px(10.)).bg(tokens.line_strong))
            .child(div().flex().flex_col().gap(px(10.)).pb(px(14.)).children(GAMES.iter().enumerate().map(|(index, (id, name))| {
                let active = index == self.game;
                let shown = motion::animate(("game", index), if active { 1. } else { 0. }, motion::NORMAL, window, cx);
                div()
                    .id(*id)
                    .relative()
                    .w(px(76.))
                    .h(px(42.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(21.) - px(11.) * shown)
                            .w(px(3.))
                            .h(px(22.) * shown)
                            .rounded_r(px(3.))
                            .bg(tokens.fg),
                    )
                    .child(
                        div()
                            .size(px(42.))
                            .p(px(3.))
                            .rounded(px(14.))
                            .border_2()
                            .border_color(tokens.accent.opacity(shown))
                            .child(
                                div()
                                    .size_full()
                                    .opacity(0.72 + 0.28 * shown)
                                    .hover(|style| style.opacity(1.))
                                    .child(Picture::file(game_icon(id)).rounded(px(9.))),
                            ),
                    )
                    .tooltip(tooltip(*name))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.game = index;
                        this.ambient.update(cx, |ambient, cx| ambient.show(Scene::Glow(game_icon(GAMES[index].0)), cx));
                        cx.notify();
                    }))
            })))
    }

    fn top_bar(&self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        div()
            .h(px(60.))
            .w_full()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .pr(px(6.))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .h_full()
                    .items_center()
                    .gap(px(12.))
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .font_family(theme::FONT_DISPLAY)
                            .text_size(text::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.fg)
                            .child(GAMES[self.game].1),
                    )
                    .child(Badge::new("EFMR 1.1.0.312").icon(Lucide::Box))
                    .child(Badge::new("游戏未运行")),
            )
            .child(IconButton::new("jobs", Lucide::Download, "下载与后台任务"))
            .child(IconButton::new("updates", Lucide::RefreshCw, "游戏更新"))
            .child(IconButton::new("overlay", Lucide::PictureInPicture2, "悬浮窗"))
            .child(
                div()
                    .ml(px(6.))
                    .h(px(38.))
                    .flex()
                    .items_center()
                    .rounded(px(12.))
                    .bg(tokens.accent_fill())
                    .shadow(tokens.glow())
                    .text_color(tokens.accent_fg)
                    .child(
                        div()
                            .id("launch")
                            .h_full()
                            .pl(px(16.))
                            .pr(px(14.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .rounded_l(px(12.))
                            .cursor_pointer()
                            .hover(|style| style.bg(white().opacity(0.14)))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(14.))
                            .child(icon(Lucide::Play, px(16.), tokens.accent_fg))
                            .child("EFMR 启动"),
                    )
                    .child(div().w(px(1.)).h(px(18.)).bg(tokens.accent_fg.opacity(0.24)))
                    .child(
                        div()
                            .id("launch-more")
                            .h_full()
                            .w(px(34.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_r(px(12.))
                            .cursor_pointer()
                            .hover(|style| style.bg(white().opacity(0.14)))
                            .child(icon(Lucide::ChevronDown, px(16.), tokens.accent_fg)),
                    ),
            )
            .child(div().w(px(4.)))
            .children(
                [
                    (WindowControlArea::Min, Lucide::Minus),
                    (WindowControlArea::Max, Lucide::Square),
                    (WindowControlArea::Close, Lucide::X),
                ]
                .into_iter()
                .map(|(area, name)| {
                    let close = matches!(area, WindowControlArea::Close);
                    div()
                        .id(format!("{name:?}"))
                        .w(px(42.))
                        .h(px(34.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(9.))
                        .hover(|style| style.bg(if close { rgb(0xe5484d).into() } else { tokens.control_hover }))
                        .window_control_area(area)
                        .child(icon(name, px(if matches!(name, Lucide::Square) { 12. } else { 16. }), tokens.fg2))
                }),
            )
    }

    fn characters(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let names = ["佩丽卡", "别礼", "洁尔佩塔", "庄方宜", "艾尔黛拉", "莱万汀", "陈千语", "伊冯", "赛希", "秋栗", "余烬", "汤汤", "萤石", "弧光", "昼雪"];
        div()
            .w(px(236.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .overflow_hidden()
            .island(&tokens)
            .child(
                div().p(px(12.)).pb(px(8.)).child(
                    div()
                        .h(px(34.))
                        .px(px(11.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .rounded(radius::CONTROL)
                        .bg(tokens.field)
                        .border_1()
                        .border_color(tokens.line)
                        .text_color(tokens.fg3)
                        .child(icon(Lucide::Search, px(15.), tokens.fg3))
                        .child("搜索角色"),
                ),
            )
            .child(div().id("characters").flex_1().overflow_y_scroll().px(px(8.)).pb(px(8.)).children(names.iter().enumerate().map(
                |(index, name)| {
                    let active = index == self.character;
                    div()
                        .id(*name)
                        .h(px(52.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .rounded(px(11.))
                        .cursor_pointer()
                        .when(active, |row| row.bg(tokens.accent_soft))
                        .when(!active, |row| row.hover(|style| style.bg(tokens.hover)))
                        .child(div().size(px(38.)).flex_none().child(Picture::maybe(covers().get(index)).rounded(px(10.)).focus(0.5, 0.1)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                                .text_color(if active { tokens.accent_text } else { tokens.fg })
                                .child(*name),
                        )
                        .child(div().text_size(text::SMALL).text_color(tokens.fg3).child(format!("{}/{}", index % 4, 3 + index % 7)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.character = index;
                            cx.notify();
                        }))
                },
            )))
    }

    fn mods(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let names = ["日常", "泳装", "礼服", "围巾与长外套 · 完整版本", "夜航", "雪原行动", "旧学院制服", "海滨假日"];
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .overflow_hidden()
            .island(&tokens)
            .child(
                div().id("mods").size_full().overflow_y_scroll().pt(px(118.)).px(px(16.)).pb(px(16.)).child(
                    div().grid().grid_cols(4).gap(px(14.)).children((0..self.enabled.len()).map(|index| {
                        let on = self.enabled[index];
                        let selected = index == self.selected;
                        div()
                            .id(index)
                            .group("card")
                            .relative()
                            .h(px(268.))
                            .rounded(radius::CARD)
                            .overflow_hidden()
                            .cursor_pointer()
                            .shadow(tokens.shadow_card())
                            .child(Picture::maybe(covers().get(index + 3)).rounded(radius::CARD).focus(0.5, 0.15))
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .bottom_0()
                                    .h(px(110.))
                                    .rounded_b(radius::CARD)
                                    .bg(tokens.image_scrim()),
                            )
                            .child(div().absolute().top(px(10.)).left(px(10.)).child(Badge::new(["EFMR", "EFF"][index % 2]).on_image()))
                            .child(
                                div()
                                    .absolute()
                                    .left(px(12.))
                                    .right(px(12.))
                                    .bottom(px(11.))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(white())
                                            .child(names[index % names.len()]),
                                    )
                                    .child(Switch::new(("on", index), on).on_change(cx.listener(move |this, value: &bool, _, cx| {
                                        this.enabled[index] = *value;
                                        cx.notify();
                                    }))),
                            )
                            .child(div().absolute().inset_0().rounded(radius::CARD).border_2().border_color(if selected {
                                tokens.accent
                            } else {
                                white().opacity(0.06)
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selected = index;
                                cx.notify();
                            }))
                    })),
                ),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .rounded_t(px(15.))
                    .bar(&tokens)
                    .border_b_1()
                    .border_color(tokens.line)
                    .px(px(16.))
                    .py(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(
                                div()
                                    .font_family(theme::FONT_DISPLAY)
                                    .text_size(text::TITLE)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("洁尔佩塔"),
                            )
                            .child(
                                Segmented::new("loader", 0)
                                    .option(0, "全部")
                                    .count("3/6")
                                    .option(1, "EFMR")
                                    .count("2/4")
                                    .option(2, "EFF")
                                    .count("1/2"),
                            )
                            .child(div().flex_1())
                            .child(Button::new("collections", "合集").ghost().icon(Lucide::FolderTree))
                            .child(
                                Segmented::new("view", 1).icon(0, Lucide::List, "列表").icon(1, Lucide::LayoutGrid, "图库"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(34.))
                                    .px(px(11.))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .rounded(radius::CONTROL)
                                    .bg(tokens.field)
                                    .border_1()
                                    .border_color(tokens.line)
                                    .text_color(tokens.fg3)
                                    .child(icon(Lucide::Search, px(15.), tokens.fg3))
                                    .child("搜索 Mod"),
                            )
                            .child(Button::new("tags", "标签").icon(Lucide::Tag))
                            .child(
                                Segmented::new("sort", 0).option(0, "名称").option(1, "状态").option(2, "时间").option(3, "自定义"),
                            ),
                    ),
            )
    }

    fn details(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        div()
            .w(px(332.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .overflow_hidden()
            .island(&tokens)
            .child(
                div()
                    .h(px(300.))
                    .relative()
                    .child(
                        Picture::maybe(covers().get(self.selected + 3))
                            .corners(Corners { top_left: px(15.), top_right: px(15.), ..Default::default() })
                            .focus(0.5, 0.1),
                    )
                    .child(
                        div()
                            .absolute()
                            .right(px(10.))
                            .bottom(px(10.))
                            .flex()
                            .gap(px(2.))
                            .p(px(3.))
                            .rounded_full()
                            .plate(&tokens)
                            .child(IconButton::new("zoom", Lucide::Maximize2, "全屏查看").small())
                            .child(IconButton::new("preview", Lucide::ImagePlus, "更换预览图").small()),
                    ),
            )
            .child(
                div()
                    .p(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .child(div().flex_1().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child("礼服"))
                            .child(Switch::new("detail-on", true)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.))
                            .child(Badge::new("EFMR"))
                            .child(Badge::new("使用中").tone(qaqr_ui::label::Tone::Success).icon(Lucide::Check))
                            .child(Badge::new("有更新").tone(qaqr_ui::label::Tone::Info)),
                    )
                    .child(qaqr_ui::surface::hairline(&tokens))
                    .child(div().text_color(tokens.fg2).text_size(text::SMALL).child("快捷键"))
                    .children([("切换外套", "Ctrl + 1"), ("切换发型", "Ctrl + 2"), ("显示武器", "H")].map(|(name, key)| {
                        div().flex().items_center().child(div().flex_1().child(name)).child(qaqr_ui::label::Key::new(key))
                    })),
            )
            .child(div().flex_1())
            .child(
                div()
                    .p(px(12.))
                    .flex()
                    .gap(px(8.))
                    .child(Button::new("pin", "置顶").icon(Lucide::Pin))
                    .child(Button::new("folder", "文件夹").icon(Lucide::FolderOpen))
                    .child(div().flex_1())
                    .child(Button::new("delete", "删除").kind(ButtonKind::Danger).icon(Lucide::Trash)),
            )
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        div()
            .size_full()
            .relative()
            .font_family(theme::FONT)
            .text_size(text::BODY)
            .text_color(tokens.fg)
            .child(self.ambient.clone())
            .child(
                div().absolute().inset_0().flex().child(self.rail(window, cx)).child(
                    div().flex_1().min_w_0().h_full().flex().flex_col().child(self.top_bar(window, cx)).child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .gap(px(8.))
                            .pr(px(8.))
                            .pb(px(8.))
                            .child(self.characters(cx))
                            .child(self.mods(cx))
                            .child(self.details(cx)),
                    ),
                ),
            )
    }
}
