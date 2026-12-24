use gpui_kit::*;

struct Probe;

impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(0x101018))
            .child(
                div().absolute().top(px(40.)).left(px(40.)).size(px(260.)).rounded_full().bg(rgb(0xff5f87)),
            )
            .child(
                div().absolute().top(px(160.)).left(px(260.)).size(px(300.)).bg(rgb(0x3f7cff)),
            )
            .child(
                div().absolute().top(px(60.)).left(px(330.)).text_size(px(48.)).text_color(white()).child("背景模糊测试 Backdrop"),
            )
            .child(
                div()
                    .absolute()
                    .top(px(110.))
                    .left(px(140.))
                    .w(px(420.))
                    .h(px(260.))
                    .rounded(px(24.))
                    .border_1()
                    .border_color(white().opacity(0.18))
                    .bg(white().opacity(0.08))
                    .backdrop_blur(px(24.))
                    .backdrop_saturate(1.4)
                    .p_6()
                    .text_color(white())
                    .child("玻璃面板")
                    .child(div().mt_4().w(px(120.)).h(px(40.)).bg(rgb(0x33cc88)).child("不透明按钮")),
            )
    }
}

fn main() {
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(|cx| {
        gpui_kit::init(cx);
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Probe)).detach_and_log_err(cx);
    });
}
