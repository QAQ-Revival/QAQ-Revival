use qaqr_ui::{
    prelude::*,
    theme::{from_hex, to_hex},
};

use crate::{line, shelf};

struct Pickers {
    color: Hsla,
    own: Option<Hsla>,
    keys: Vec<SharedString>,
    code: SharedString,
}

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Pickers {
        color: from_hex(0x4cb0ff),
        own: None,
        keys: vec!["Alt".into(), "F".into()],
        code: "".into(),
    })
    .into()
}

const SWATCHES: [u32; 7] = [0xff5d8f, 0x4cb0ff, 0x4cc38a, 0xf0b232, 0xa78bfa, 0xff6b62, 0xb0aebb];

impl Render for Pickers {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = line()
            .gap(px(20.))
            .child(ColorField::new("color", self.color).swatches(SWATCHES.map(from_hex)).on_change(cx.listener(
                |this, color, _, cx| {
                    this.color = *color;
                    cx.notify();
                },
            )))
            .child(
                ColorField::new("own", self.own)
                    .on_commit(cx.listener(|this, color, _, cx| {
                        this.own = Some(*color);
                        cx.notify();
                    }))
                    .on_clear({
                        let this = cx.weak_entity();
                        move |_, cx| {
                            let _ = this.update(cx, |this, cx| {
                                this.own = None;
                                cx.notify();
                            });
                        }
                    }),
            )
            .child(ColorField::new("plain", from_hex(0xf0b232)).plain())
            .child(ColorField::new("off", from_hex(0x3ecf8e)).disabled(true))
            .child(to_hex(self.color));
        let keys = line()
            .items_start()
            .child(
                KeyCapture::new("keys", "")
                    .names(self.keys.clone())
                    .accept(|chord| if chord.code == "KeyW" { Err("W 用来走路".into()) } else { Ok(()) })
                    .on_change(cx.listener(|this, chord: &Chord, _, cx| {
                        this.keys = chord.names();
                        this.code = chord.code.into();
                        cx.notify();
                    }))
                    .on_clear({
                        let this = cx.weak_entity();
                        move |_, cx| {
                            let _ = this.update(cx, |this, cx| {
                                this.keys.clear();
                                cx.notify();
                            });
                        }
                    }),
            )
            .child(KeyCapture::new("conflict", "Ctrl + F6").conflict(Some("与「重新加载」相同".into())).on_restore(|_, _| {}))
            .child(KeyCapture::new("off", "Num +").disabled(true))
            .child(self.code.clone());
        div().child(shelf("颜色", cx).child(colors)).child(shelf("快捷键", cx).child(keys))
    }
}
