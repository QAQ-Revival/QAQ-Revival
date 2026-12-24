//! Pictures for the sections: the icons of the games, and some that are drawn here.

use image::{Rgba, RgbaImage};
use qaqr_ui::prelude::*;

pub const ICONS: [&str; 9] = [
    "arknights.jpg", "azur-promilia.jpg", "endfield.jpg", "genshin-impact.png", "honkai-star-rail.png",
    "neverness-to-everness.jpg", "silver-palace.jpg", "wuthering-waves.jpg", "zzz.png",
];

pub const NAMES: [&str; 8] =
    ["日常", "泳装", "礼服", "围巾与长外套 · 完整版本，带可拆卸的披风", "夜航", "雪原行动", "旧学院制服", "海滨假日"];

/// The icon of a game. `QAQR_FIXTURES` names their folder.
pub fn icon(index: usize) -> Picture {
    let folder = std::env::var("QAQR_FIXTURES").unwrap_or("D:/StudioProjects/QAQR-wt/fixtures/icons".into());
    Picture::file(format!("{folder}/{}", ICONS[index % ICONS.len()]))
}

/// A drawing with fine lines, in full or with a quarter of its pixels.
pub fn drawing(rough: bool) -> Picture {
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
pub fn moving() -> Picture {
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
