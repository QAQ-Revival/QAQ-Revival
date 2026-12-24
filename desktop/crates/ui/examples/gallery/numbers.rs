use qaqr_ui::prelude::*;

use crate::{line, shelf};

struct Numbers {
    volume: f64,
    sharpness: f64,
    parallel: f64,
    settled: f64,
}

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Numbers { volume: 60., sharpness: 0.35, parallel: 3., settled: 0.35 }).into()
}

impl Render for Numbers {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let column = || div().w_full().max_w(px(520.)).flex().flex_col().gap(px(12.));
        let volume = Slider::new("volume", self.volume).range(0., 100.).step(5.).unit("%").on_change(cx.listener(
            |this, value, _, cx| {
                this.volume = *value;
                cx.notify();
            },
        ));
        let sharpness = Slider::new("sharpness", self.sharpness)
            .step(0.05)
            .marks([0.5])
            .field()
            .on_change(cx.listener(|this, value, _, cx| {
                this.sharpness = *value;
                cx.notify();
            }))
            .on_commit(cx.listener(|this, value, _, cx| {
                this.settled = *value;
                cx.notify();
            }));
        let strength = Slider::new("strength", 1.6).range(0., 2.).step(0.1).format(|value| format!("{value:.1} 倍"));
        div()
            .child(
                shelf("滑杆", cx).child(
                    column()
                        .child(volume)
                        .child(sharpness)
                        .child(strength)
                        .child(
                            Slider::new("invalid", 1200.)
                                .field()
                                .unit("尼特")
                                .range(400., 10000.)
                                .step(50.)
                                .invalid(Some("显示器最高只有 800 尼特".into())),
                        )
                        .child(Slider::new("off", 0.4).disabled(true)),
                ),
            )
            .child(
                shelf("数字", cx).child(
                    line()
                        .child(NumberField::new("parallel", self.parallel).range(1., 8.).on_commit(cx.listener(
                            |this, value, _, cx| {
                                this.parallel = *value;
                                cx.notify();
                            },
                        )))
                        .child(NumberField::new("delay", 250.).step(50.).range(0., 5000.).unit("毫秒"))
                        .child(NumberField::new("off", 60.).unit("FPS").disabled(true))
                        .child(format!("同时下载 {}，锐化停在 {}", self.parallel, self.settled)),
                ),
            )
    }
}
