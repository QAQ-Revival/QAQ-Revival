//! What lies behind the islands: the user's wallpaper, or a glow in the colours of the game.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::{
    Context, Corners, Hsla, IntoElement, ParentElement, Render, RenderImage, Rgba, Styled, Task, Window,
    canvas, div, point, px, size,
};
use image::{Rgb32FImage, RgbaImage, imageops::FilterType};
use qaqr_core::task;

use crate::{picture::render_image, theme::ThemeExt};

const CROSSFADE: Duration = Duration::from_millis(420);
/// The glow is smooth, so a small picture stretched over the window is enough.
const GLOW: (u32, u32) = (640, 400);

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Scene {
    /// Only the window colour.
    #[default]
    Plain,
    /// Light in the colours of this picture, a game's icon.
    Glow(PathBuf),
    Wallpaper {
        path: PathBuf,
        /// The CSS blur radius.
        blur: f32,
        /// How much of the window colour lies over the picture.
        overlay: f32,
        focus: (f32, f32),
    },
}

struct Layer {
    image: Arc<RenderImage>,
    focus: (f32, f32),
    since: Instant,
}

/// The view that draws the background. Put it below everything else in the window.
#[derive(Default)]
pub struct Ambient {
    scene: Scene,
    /// The window colour the picture was painted for.
    look: Option<Hsla>,
    layers: Vec<Layer>,
    loading: Option<Task<()>>,
}

impl Ambient {
    pub fn show(&mut self, scene: Scene, cx: &mut Context<Self>) {
        if self.scene != scene {
            self.scene = scene;
            self.look = None;
            cx.notify();
        }
    }

    fn load(&mut self, background: Hsla, dark: bool, cx: &mut Context<Self>) {
        let scene = self.scene.clone();
        self.loading = Some(cx.spawn(async move |this, cx| {
            let focus = match &scene {
                Scene::Wallpaper { focus, .. } => *focus,
                _ => (0., 0.),
            };
            let image = task::run(move || paint(&scene, background, dark)).await;
            let _ = this.update(cx, |this, cx| {
                match image {
                    Some(image) => this.layers.push(Layer { image: render_image(image), focus, since: Instant::now() }),
                    None => this.layers.clear(),
                }
                cx.notify();
            });
        }));
    }
}

impl Render for Ambient {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens();
        let (background, dark, crossfade) = (tokens.bg, tokens.dark, tokens.effects);
        if self.look != Some(background) {
            self.look = Some(background);
            self.load(background, dark, cx);
        }
        // Once the newest layer covers the window, the older ones are not needed.
        if let Some(last) = self.layers.last() {
            if last.since.elapsed() >= CROSSFADE || !crossfade {
                self.layers.drain(..self.layers.len() - 1);
            } else {
                window.request_animation_frame();
            }
        }
        div().absolute().inset_0().bg(background).children(self.layers.iter().map(|layer| {
            let (image, focus) = (layer.image.clone(), layer.focus);
            let faded = (layer.since.elapsed().as_secs_f32() / CROSSFADE.as_secs_f32()).min(1.);
            let shown = if crossfade { faded } else { 1. };
            div().absolute().inset_0().opacity(shown).child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let pixels = image.size(0);
                        let picture = size(px(pixels.width.0 as f32), px(pixels.height.0 as f32));
                        let scale = (bounds.size.width / picture.width).max(bounds.size.height / picture.height);
                        let drawn = size(picture.width * scale, picture.height * scale);
                        let origin = bounds.origin
                            + point(
                                (bounds.size.width - drawn.width) * focus.0,
                                (bounds.size.height - drawn.height) * focus.1,
                            );
                        let drawn = gpui_kit::Bounds::new(origin, drawn);
                        let _ = window.paint_image(bounds, drawn, Corners::default(), image.clone(), 0, false);
                    },
                )
                .size_full(),
            )
        }))
    }
}

fn paint(scene: &Scene, background: Hsla, dark: bool) -> Option<RgbaImage> {
    match scene {
        Scene::Plain => None,
        Scene::Glow(path) => glow(path, background, dark),
        Scene::Wallpaper { path, blur, overlay, .. } => wallpaper(path, *blur, *overlay, background),
    }
}

/// Spreads the picture's colours from the upper left corner over the window colour.
fn glow(path: &Path, background: Hsla, dark: bool) -> Option<RgbaImage> {
    let picture = image::load_from_memory(&fs::read(path).ok()?).ok()?;
    let mut small = picture.resize_exact(24, 24, FilterType::Triangle).into_rgb32f();
    enrich(&mut small, if dark { 1.45 } else { 1.25 });
    let small = image::imageops::blur(&small, 3.2);
    let (width, height) = GLOW;
    let smooth = image::imageops::resize(&small, width, height, FilterType::CatmullRom);
    let base: Rgba = background.into();
    let base = [base.r, base.g, base.b];
    let strength = if dark { 0.5 } else { 0.34 };
    let mut output = RgbaImage::new(width, height);
    for (x, y, pixel) in output.enumerate_pixels_mut() {
        let (u, v) = (x as f32 / width as f32, y as f32 / height as f32);
        let near = falloff(((u + 0.02) * 1.05).hypot((v + 0.06) * 0.95), 1.02);
        let far = falloff((u - 1.04).hypot((v - 1.1) * 0.9), 0.78);
        let amount = strength * (near + far * 0.55).min(1.);
        // Ordered noise of less than one step hides the bands of a dark gradient.
        let grain = (dither(x, y) - 0.5) / 255.;
        let color = smooth.get_pixel(x, y).0;
        for channel in 0..3 {
            let value = base[channel] + (color[channel].clamp(0., 1.) - base[channel]) * amount + grain;
            pixel.0[channel] = (value.clamp(0., 1.) * 255.).round() as u8;
        }
        pixel.0[3] = 255;
    }
    Some(output)
}

fn enrich(picture: &mut Rgb32FImage, saturation: f32) {
    for pixel in picture.pixels_mut() {
        let [r, g, b] = pixel.0;
        let gray = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        pixel.0 = [r, g, b].map(|channel| (gray + (channel - gray) * saturation).clamp(0., 1.));
    }
}

fn falloff(distance: f32, reach: f32) -> f32 {
    let t = (1. - distance / reach).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn dither(x: u32, y: u32) -> f32 {
    (52.982_918 * (0.067_110_56 * x as f32 + 0.005_837_15 * y as f32).fract()).fract()
}

fn wallpaper(path: &Path, blur: f32, overlay: f32, background: Hsla) -> Option<RgbaImage> {
    let picture = image::load_from_memory(&fs::read(path).ok()?).ok()?;
    // Large enough for a 4K window; blurred pictures need less.
    let limit = if blur > 0.5 { 1920 } else { 3840 };
    let scale = (limit as f32 / picture.width().max(1) as f32).min(1.);
    let picture = if scale < 1. {
        picture.resize((picture.width() as f32 * scale) as u32, u32::MAX, FilterType::CatmullRom)
    } else {
        picture
    };
    let mut picture = picture.into_rgba8();
    if blur > 0.5 {
        picture = image::imageops::fast_blur(&picture, blur * scale.max(0.5));
    }
    let base: Rgba = background.into();
    let base = [base.r, base.g, base.b].map(|channel| channel * 255.);
    let overlay = overlay.clamp(0., 0.8);
    for pixel in picture.pixels_mut() {
        for channel in 0..3 {
            pixel.0[channel] = (f32::from(pixel.0[channel]) * (1. - overlay) + base[channel] * overlay).round() as u8;
        }
        pixel.0[3] = 255;
    }
    Some(picture)
}
