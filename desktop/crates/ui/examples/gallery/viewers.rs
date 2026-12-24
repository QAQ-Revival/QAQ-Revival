use std::time::Instant;

use qaqr_ui::{
    gpu::sprites::{Alpha, Blend, SpriteTexture, SpriteVertex, SpriteView, Sprites, WHOLE, sprite_view},
    prelude::*,
};

use crate::{
    samples::{ICONS, drawing, icon},
    shelf,
};

struct Viewers {
    viewer: ViewerState,
    comparison: ViewerState,
    model: ViewerState,
    crop: CropperState,
    free: CropperState,
    shown: usize,
    sprites: Sprites,
    since: Instant,
}

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    let disc = image::RgbaImage::from_fn(64, 64, |x, y| {
        let away = (x as f32 - 31.5).hypot(y as f32 - 31.5);
        image::Rgba([255, 255, 255, ((31. - away).clamp(0., 1.) * 255.) as u8])
    });
    let sprites = Sprites::new(vec![SpriteTexture::new(disc, Alpha::Straight)]);
    cx.new(|cx| Viewers {
        viewer: ViewerState::new(cx),
        comparison: ViewerState::new(cx),
        model: ViewerState::new(cx),
        crop: CropperState::new(cx),
        free: CropperState::new(cx),
        shown: 0,
        sprites,
        since: Instant::now(),
    })
    .into()
}

impl Viewers {
    /// A few hundred discs on a turning spiral, half of them glowing, seen through a triangle.
    fn animate(&self) {
        let time = self.since.elapsed().as_secs_f32();
        self.sprites.update(|frame| {
            for index in 0..400 {
                let part = index as f32 / 400.;
                let angle = part * 24. + time * 0.6;
                let (x, y) = (angle.cos() * part * 180., angle.sin() * part * 180.);
                let side = 5. + part * 16.;
                let light = [255, (90. + part * 160.) as u8, (220. - part * 120.) as u8, 200];
                frame.quad([x - side, y - side, x + side, y + side], WHOLE, light);
                if index % 100 == 99 {
                    frame.finish(0, if index % 200 == 99 { Blend::Normal } else { Blend::Additive });
                }
            }
            frame.clip(&[[-60., -200.], [60., -200.], [0., -110.]]);
            let corner = |x: f32, y: f32| SpriteVertex { position: [x, y], uv: [0.5, 0.5], ..Default::default() };
            frame.triangles(
                &[corner(-80., -200.), corner(80., -200.), corner(80., -100.), corner(-80., -100.)],
                [0, 1, 2, 0, 2, 3],
            );
            frame.finish(0, Blend::Normal);
            frame.clip_end();
        });
    }

    fn lightbox(&self, window: &mut Window, cx: &mut Context<Self>) {
        let pages = (0..9).map(|index| LightboxPage::new(icon(index)).name(ICONS[index])).collect();
        Lightbox::new(pages)
            .at(self.shown)
            .below(|_, _, _| {
                Segmented::new("quality", 0).option(0, "原版").option(1, "高清").on_change(|_, _, _| ())
            })
            .on_page(cx.listener(|this, page: &usize, _, cx| {
                this.shown = *page;
                cx.notify();
            }))
            .follow(&cx.entity())
            .open(window, cx);
    }
}

impl Render for Viewers {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.animate();
        window.request_animation_frame();
        let sprites = self.sprites.clone();
        let row = || div().h(px(400.)).flex().gap(px(12.));
        let cell = || div().flex_1().min_w_0().h_full();
        let pictures = Viewer::new("pictures", &self.viewer, icon(self.shown).exchange("place"))
            .pages(self.shown, ICONS.len(), cx.listener(|this, page: &usize, _, cx| {
                this.shown = *page;
                this.viewer.reset();
                cx.notify();
            }))
            .on_full_screen(cx.listener(|this, _: &(), window, cx| this.lightbox(window, cx)));
        let comparison = Comparison::new(drawing(true), drawing(false)).labels("原版", "高清");
        let model = Viewer::draw("model", &self.model, move |view, _, _| {
            let world = [-210., -210., 420., 420.];
            sprite_view(&sprites, SpriteView { world, up: true, view, corner: radius::CARD, ..Default::default() })
        });
        div()
            .child(
                shelf("图片与前后对比", cx).child(
                    row()
                        .child(cell().child(pictures))
                        .child(cell().child(Viewer::compare("comparison", &self.comparison, comparison))),
                ),
            )
            .child(
                shelf("显卡绘制与裁剪", cx).child(
                    row()
                        .child(cell().child(model.content_size(size(px(1.), px(1.))).checkered()))
                        .child(cell().child(Cropper::new(&self.crop, drawing(false)).aspect(0.75).turnable()))
                        .child(cell().child(Cropper::new(&self.free, icon(3)))),
                ),
            )
    }
}
