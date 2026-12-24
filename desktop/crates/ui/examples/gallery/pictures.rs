use qaqr_ui::prelude::*;

use crate::{
    samples::{ICONS, NAMES, icon, moving},
    shelf,
};

struct Pictures {
    shown: usize,
}

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Pictures { shown: 0 }).into()
}

impl Render for Pictures {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let place = |name: &'static str, picture: AnyElement| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(div().size(px(170.)).child(picture))
                .child(div().text_size(text::SMALL).text_color(tokens.fg3).child(name))
        };
        let round = |picture: Picture| picture.rounded(radius::CARD);
        let missing = Picture::loaded("missing", || Err(std::io::Error::other("nothing here").into()));
        let strip = |id: &'static str, named: bool| {
            (0..ICONS.len()).fold(ThumbStrip::new(id, self.shown), |strip, index| {
                let strip = strip.picture(Some(icon(index)));
                if named { strip.label(NAMES[index % NAMES.len()]).count("2/5") } else { strip }
            })
        };
        div()
            .child(
                shelf("图片", cx).child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(16.))
                        .child(place("文件", round(icon(0)).into_any_element()))
                        .child(place("动图", round(moving()).into_any_element()))
                        .child(place("模糊", round(icon(4)).blurred(true).into_any_element()))
                        .child(place("点击显示", Veil::new("veil", round(icon(8)), true).into_any_element()))
                        .child(place("旋转", round(icon(3)).turned(1).into_any_element()))
                        .child(place("更换时淡入", round(icon(self.shown)).exchange("exchange").into_any_element()))
                        .child(place("失败", round(missing).into_any_element())),
                ),
            )
            .child(shelf("缩略图", cx).children([("plain", false), ("named", true)].map(|(id, named)| {
                strip(id, named).on_change(cx.listener(|this, index: &usize, _, cx| {
                    this.shown = *index;
                    cx.notify();
                }))
            })))
    }
}
