//! Every control in every state. `cargo run -p qaqr-ui --example gallery`
//!
//! A section is a file in `gallery/` with a `pub fn view(&mut Window, &mut App) -> AnyView`, listed
//! in [`SECTIONS`]. `GALLERY=fields` starts with a section, `GALLERY_THEME=light` in the light theme.

use qaqr_ui::{
    ambient::Ambient,
    prelude::*,
    theme::{Appearance, Mode},
};

#[path = "gallery/buttons.rs"]
mod buttons;
#[path = "gallery/charts.rs"]
mod charts;
#[path = "gallery/choices.rs"]
mod choices;
#[path = "gallery/collections.rs"]
mod collections;
#[path = "gallery/dialogs.rs"]
mod dialogs;
#[path = "gallery/feedback.rs"]
mod feedback;
#[path = "gallery/fields.rs"]
mod fields;
#[path = "gallery/menus.rs"]
mod menus;
#[path = "gallery/models.rs"]
mod models;
#[path = "gallery/navigation.rs"]
mod navigation;
#[path = "gallery/numbers.rs"]
mod numbers;
#[path = "gallery/pickers.rs"]
mod pickers;
#[path = "gallery/pictures.rs"]
mod pictures;
#[path = "gallery/post.rs"]
mod post;
#[path = "gallery/samples.rs"]
mod samples;
#[path = "gallery/settings.rs"]
mod settings;
#[path = "gallery/viewers.rs"]
mod viewers;

type Build = fn(&mut Window, &mut App) -> AnyView;

const SECTIONS: &[(&str, &str, Build)] = &[
    ("buttons", "按钮", buttons::view),
    ("fields", "输入", fields::view),
    ("choices", "选项", choices::view),
    ("numbers", "数值", numbers::view),
    ("pickers", "颜色与按键", pickers::view),
    ("menus", "菜单与下拉", menus::view),
    ("settings", "设置行", settings::view),
    ("dialogs", "对话框", dialogs::view),
    ("navigation", "导航", navigation::view),
    ("feedback", "状态与提示", feedback::view),
    ("collections", "列表与卡片", collections::view),
    ("pictures", "图片", pictures::view),
    ("viewers", "查看与裁剪", viewers::view),
    ("charts", "图表", charts::view),
    ("post", "文字", post::view),
    ("models", "模型", models::view),
];

/// One group of examples in a section.
pub fn shelf(title: &'static str, cx: &App) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.))
        .pb(px(22.))
        .child(div().text_size(text::SMALL).text_color(cx.tokens().fg3).child(title))
}

/// Examples side by side.
pub fn line() -> Div {
    div().w_full().flex().flex_wrap().items_center().gap(px(10.))
}

struct Gallery {
    ambient: Entity<Ambient>,
    section: usize,
    view: AnyView,
}

impl Gallery {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let wanted = std::env::var("GALLERY").unwrap_or_default();
        let section = SECTIONS.iter().position(|section| section.0 == wanted).unwrap_or(0);
        Self { ambient: cx.new(|_| Ambient::default()), section, view: (SECTIONS[section].2)(window, cx) }
    }

    fn list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        div()
            .w(px(190.))
            .h_full()
            .flex_none()
            .island(&tokens)
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(SECTIONS.iter().enumerate().map(|(index, (id, title, build))| {
                let active = index == self.section;
                div()
                    .id(*id)
                    .h(px(36.))
                    .px(px(11.))
                    .flex()
                    .items_center()
                    .rounded(radius::CONTROL)
                    .cursor_pointer()
                    .when(active, |row| row.bg(tokens.accent_soft).text_color(tokens.accent_text))
                    .when(!active, |row| row.hover(|style| style.bg(tokens.hover)))
                    .child(*title)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.section = index;
                        this.view = build(window, cx);
                        cx.notify();
                    }))
            }))
            .child(div().flex_1())
            .child(
                Segmented::new("theme", tokens.dark)
                    .icon(true, Lucide::Moon, "深色")
                    .icon(false, Lucide::Sun, "浅色")
                    .on_change(|dark, _, cx| {
                        let mode = if *dark { Mode::Dark } else { Mode::Light };
                        theme::apply(Appearance { mode, ..cx.appearance().clone() }, cx);
                    }),
            )
    }
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let (id, title, _) = SECTIONS[self.section];
        let page = ScrollPage::new(id).corner(radius::ISLAND).bar(PageHead::new(title)).child(self.view.clone());
        div()
            .size_full()
            .relative()
            .bg(tokens.bg)
            .font_family(theme::FONT)
            .text_color(tokens.fg)
            .text_size(text::BODY)
            .child(div().absolute().inset_0().child(self.ambient.clone()))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .p(px(8.))
                    .flex()
                    .gap(px(8.))
                    .child(self.list(cx))
                    .child(div().flex_1().min_w_0().h_full().island(&tokens).child(page)),
            )
    }
}

fn main() {
    gpui_kit::application().with_assets(qaqr_ui::Assets).run(|cx| {
        gpui_kit::init(cx);
        qaqr_ui::init(cx);
        if std::env::var("GALLERY_THEME").is_ok_and(|theme| theme == "light") {
            theme::apply(Appearance { mode: Mode::Light, ..cx.appearance().clone() }, cx);
        }
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| cx.new(|cx| Gallery::new(window, cx)))
            .detach_and_log_err(cx);
    });
}
