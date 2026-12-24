//! Pictures, viewers, drawings of the graphics card, charts and post text with made-up data:
//! `cargo run -p qaqr-ui --example kitb_media`. `KITB_PAGE` chooses the page.

use std::{sync::Arc, time::Instant};

use image::{Rgba, RgbaImage};
use qaqr_core::api::sites::{Block, Inline, RichText};
use qaqr_ui::{
    ambient::{Ambient, Scene},
    chart::{BarChart, LineChart, RankBars, ShareBar},
    gpu::sprites::{Alpha, Blend, SpriteTexture, SpriteVertex, SpriteView, Sprites, WHOLE, sprite_view},
    picture::Veil,
    prelude::*,
    rich_text::{MarkdownView, RichTextView},
    viewer::{Cropper, CropperState},
};

const ICONS: [&str; 9] = [
    "arknights.jpg", "azur-promilia.jpg", "endfield.jpg", "genshin-impact.png", "honkai-star-rail.png",
    "neverness-to-everness.jpg", "silver-palace.jpg", "wuthering-waves.jpg", "zzz.png",
];

fn icon_file(index: usize) -> String {
    let folder = std::env::var("QAQR_FIXTURES").unwrap_or("D:/StudioProjects/QAQR-wt/fixtures/icons".into());
    format!("{folder}/{}", ICONS[index % ICONS.len()])
}

/// A drawing with fine lines, in full or with a quarter of its pixels.
fn drawing(rough: bool) -> Picture {
    Picture::loaded(("drawing", rough), move || {
        let mut image = RgbaImage::from_fn(1200, 800, |x, y| {
            let (u, v) = (x as f32 / 1200., y as f32 / 800.);
            let rings = ((u - 0.5).hypot((v - 0.5) * 0.67) * 130.).sin() * 0.5 + 0.5;
            Rgba([(rings * 200. + 40. * u) as u8, (90. + 120. * v * rings) as u8, (150. + 90. * u) as u8, 255])
        });
        if rough {
            image = image::imageops::thumbnail(&image, 150, 100);
        }
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png)?;
        Ok(bytes.into_inner())
    })
}

/// A GIF of a dot that goes round.
fn moving() -> Picture {
    Picture::loaded("moving", || {
        let mut bytes = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
            for step in 0..24 {
                let angle = step as f32 / 24. * std::f32::consts::TAU;
                let (cx, cy) = (80. + angle.cos() * 45., 80. + angle.sin() * 45.);
                let image = RgbaImage::from_fn(160, 160, |x, y| {
                    let near = (x as f32 - cx).hypot(y as f32 - cy) < 18.;
                    Rgba(if near { [255, 93, 143, 255] } else { [37, 36, 44, 255] })
                });
                let delay = image::Delay::from_numer_denom_ms(40, 1);
                encoder.encode_frame(image::Frame::from_parts(image, 0, 0, delay))?;
            }
        }
        Ok(bytes)
    })
    .animated(true)
}

struct Page {
    ambient: Entity<Ambient>,
    page: String,
    viewer: ViewerState,
    comparison: ViewerState,
    model: ViewerState,
    crop: CropperState,
    free: CropperState,
    shown: usize,
    sprites: Sprites,
    since: Instant,
    text: Arc<RichText>,
}

impl Page {
    fn new(cx: &mut Context<Self>) -> Self {
        let ambient = cx.new(|_| Ambient::default());
        ambient.update(cx, |ambient, cx| ambient.show(Scene::Glow(icon_file(2).into()), cx));
        let disc = RgbaImage::from_fn(64, 64, |x, y| {
            let away = (x as f32 - 31.5).hypot(y as f32 - 31.5);
            Rgba([255, 255, 255, ((31. - away).clamp(0., 1.) * 255.) as u8])
        });
        let run = |text: &str| Inline { text: text.into(), ..Default::default() };
        let text = RichText {
            blocks: vec![
                Block::Heading { level: 1, text: vec![run("围巾与长外套 1.4")] },
                Block::Paragraph {
                    text: vec![
                        run("新增两种颜色，"),
                        Inline { bold: true, ..run("需要 EFMR 1.1.0.300 以上") },
                        run("。下载在 "),
                        Inline { link: Some("https://example.com/files".into()), ..run("这个页面") },
                        run("，解压密码是 "),
                        Inline { code: true, ..run("scarf-2026") },
                        run("。旧版本请先删除，否则两个版本会同时生效，领口会出现重影。"),
                    ],
                },
                Block::List {
                    ordered: true,
                    items: ["关闭游戏", "把压缩包拖进窗口", "启用后按 F10"]
                        .map(|line| RichText { blocks: vec![Block::Paragraph { text: vec![run(line)] }] })
                        .to_vec(),
                },
                Block::Quote {
                    content: RichText { blocks: vec![Block::Paragraph { text: vec![run("感谢大家的支持，下一个是礼服。")] }] },
                },
                Block::Code { text: "[TextureOverrideCoat]\nhash = 4a1f2b3c\nhandling = skip".into() },
                Block::Image { url: "1".into(), name: "正面".into(), link: None },
                Block::Rule,
                Block::Paragraph { text: vec![Inline { strike: true, ..run("限时开放") }, run(" 已经结束")] },
            ],
        };
        Self {
            ambient,
            page: std::env::var("KITB_PAGE").unwrap_or("viewer".into()),
            viewer: ViewerState::new(cx),
            comparison: ViewerState::new(cx),
            model: ViewerState::new(cx),
            crop: CropperState::new(cx),
            free: CropperState::new(cx),
            shown: 0,
            sprites: Sprites::new(vec![SpriteTexture::new(disc, Alpha::Straight)]),
            since: Instant::now(),
            text: Arc::new(text),
        }
    }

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
        let pages = (0..9).map(|index| LightboxPage::new(Picture::file(icon_file(index))).name(ICONS[index])).collect();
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

    fn viewers(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.animate();
        window.request_animation_frame();
        let sprites = self.sprites.clone();
        let cell = || div().flex_1().min_w_0().h_full();
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(12.))
                    .child(cell().child(
                        Viewer::new("pictures", &self.viewer, Picture::file(icon_file(self.shown)).exchange("place"))
                            .pages(self.shown, 9, cx.listener(|this, page: &usize, _, cx| {
                                this.shown = *page;
                                this.viewer.reset();
                                cx.notify();
                            }))
                            .on_full_screen(cx.listener(|this, _: &(), window, cx| this.lightbox(window, cx))),
                    ))
                    .child(cell().child(Viewer::compare(
                        "comparison",
                        &self.comparison,
                        Comparison::new(drawing(true), drawing(false)).labels("原版", "高清"),
                    ))),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(px(12.))
                    .child(cell().child(
                        Viewer::draw("model", &self.model, move |view, _, _| {
                            sprite_view(&sprites, SpriteView {
                                world: [-210., -210., 420., 420.],
                                up: true,
                                view,
                                corner: radius::CARD,
                                ..Default::default()
                            })
                        })
                        .content_size(size(px(1.), px(1.)))
                        .checkered(),
                    ))
                    .child(cell().child(Cropper::new(&self.crop, drawing(false)).aspect(0.75).turnable()))
                    .child(cell().child(Cropper::new(&self.free, Picture::file(icon_file(3))))),
            )
    }

    fn pictures(&self, cx: &mut Context<Self>) -> Div {
        let tokens = cx.tokens().clone();
        let place = |name: &'static str, picture: AnyElement| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(div().size(px(190.)).child(picture))
                .child(div().text_size(text::SMALL).text_color(tokens.fg3).child(name))
        };
        let round = |picture: Picture| picture.rounded(radius::CARD);
        let missing = Picture::loaded("missing", || anyhow::bail!("nothing here"));
        div()
            .flex()
            .flex_wrap()
            .content_start()
            .gap(px(16.))
            .child(place("文件", round(Picture::file(icon_file(0))).into_any_element()))
            .child(place("动图", round(moving()).into_any_element()))
            .child(place("模糊", round(Picture::file(icon_file(4))).blurred(true).into_any_element()))
            .child(place("点击显示", Veil::new("veil", round(Picture::file(icon_file(8))), true).into_any_element()))
            .child(place("旋转", round(Picture::file(icon_file(3))).turned(1).into_any_element()))
            .child(place("失败", round(missing).into_any_element()))
            .child(
                div().w_full().child(
                    (0..9).fold(ThumbStrip::new("outfits", self.shown), |strip, index| {
                        strip.picture(Some(Picture::file(icon_file(index)))).label(["泳装", "礼服", "日常"][index % 3]).count("2/5")
                    })
                    .on_change(cx.listener(|this, index: &usize, _, cx| {
                        this.shown = *index;
                        cx.notify();
                    })),
                ),
            )
    }

    fn charts(&self) -> Div {
        let days: Vec<SharedString> = (1..=30).map(|day| format!("12-{day:02}").into()).collect();
        let wave = |phase: f64| (0..30).map(|day| ((day as f64 * 0.4 + phase).sin() * 30. + 45.).round()).collect();
        let cell = || div().flex_1().min_w_0().h(px(260.));
        div()
            .flex()
            .flex_col()
            .gap(px(26.))
            .child(
                div()
                    .flex()
                    .gap(px(30.))
                    .child(cell().child(LineChart::new("one", days.clone()).series("下载", wave(0.))))
                    .child(cell().child(
                        LineChart::new("three", days)
                            .series("角色", wave(1.))
                            .series("武器", wave(2.4))
                            .series("常驻", wave(4.)),
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap(px(30.))
                    .child(cell().child((1..=12).fold(BarChart::new("months"), |chart, month| {
                        chart.bar(format!("{month} 月"), (month * 37 % 90) as f64)
                    })))
                    .child(cell().child(
                        [("莱万汀", 78.), ("洁尔佩塔", 64.), ("庄方宜", 41.), ("陈千语", 12.), ("赛希", 3.)]
                            .into_iter()
                            .enumerate()
                            .fold(RankBars::new("pity"), |bars, (index, (name, value))| {
                                bars.row(name, value).picture(Picture::file(icon_file(index))).details("第 214 抽 · 2026-12-03")
                            }),
                    )),
            )
            .child(
                ShareBar::new("stars").share("五星", 14.).hue(3).share("四星", 118.).hue(4).share("三星", 812.).hue(0),
            )
    }

    fn texts(&self) -> Div {
        div()
            .flex()
            .gap(px(40.))
            .child(
                div().flex_1().min_w_0().child(
                    RichTextView::new("post", self.text.clone())
                        .picture(|_| drawing(false))
                        .on_link(|url, _, _| println!("link {url}")),
                ),
            )
            .child(div().flex_1().min_w_0().child(MarkdownView::new(
                "notes",
                "## 1.5.0\n\n- 新增 **画质增强**\n- 修复 `F10` 后贴图丢失\n\n> 更新后需要重启游戏\n\n| 项目 | 版本 |\n| --- | --- |\n| EFMR | 1.1.0.312 |\n\n更多见 [说明](https://example.com)",
            )))
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let page = match self.page.as_str() {
            "pictures" => self.pictures(cx),
            "charts" => self.charts(),
            "text" => self.texts(),
            _ => self.viewers(window, cx),
        };
        div()
            .size_full()
            .relative()
            .font_family(theme::FONT)
            .text_size(text::BODY)
            .text_color(tokens.fg)
            .child(self.ambient.clone())
            .child(
                div().absolute().inset_0().p(px(8.)).child(
                    div().size_full().overflow_hidden().island(&tokens).child(page.size_full().p(px(20.))),
                ),
            )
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
    qaqr_core::prefs::set("qaqr.theme", if std::env::var_os("KITB_LIGHT").is_some() { "light" } else { "dark" });
    gpui_kit::application().with_assets(qaqr_ui::Assets).run(|cx| {
        gpui_kit::init(cx);
        qaqr_ui::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1440.), px(900.)), cx))),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_, cx| cx.new(Page::new)).detach_and_log_err(cx);
    });
}
