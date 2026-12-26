//! From the bytes of a file to the pixels that are shown.

use std::{io::Cursor, sync::Arc, time::Duration};

use anyhow::{Context as _, Result};
use fast_image_resize as fir;
use gpui_kit::RenderImage;
use image::{
    AnimationDecoder, DynamicImage, Frame, GenericImageView, ImageDecoder, ImageFormat, ImageReader, RgbaImage,
    codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder},
    imageops::FilterType,
};
use smallvec::SmallVec;

use super::Look;

/// What all frames of an animation may take. A longer one is shown in fewer pixels.
const MOVING_BYTES: usize = 96 * 1024 * 1024;
/// Browsers show frames that claim to last less than this for the usual time.
const SHORTEST: Duration = Duration::from_millis(20);
const USUAL: Duration = Duration::from_millis(100);

pub(super) struct Decoded {
    pub image: Arc<RenderImage>,
    pub bytes: usize,
    /// The size of the original, as it is shown.
    pub natural: (u32, u32),
    /// When each frame ends, from the beginning. Empty for a still picture.
    pub ends: Arc<[Duration]>,
}

pub(super) fn decode(bytes: &[u8], edge: u32, look: Look) -> Result<Decoded> {
    if look.moving
        && let Some(moving) = decode_moving(bytes, edge)
    {
        return Ok(moving);
    }
    let image = read(bytes)?;
    let image = match look.turns % 4 {
        1 => image.rotate90(),
        2 => image.rotate180(),
        3 => image.rotate270(),
        _ => image,
    };
    let natural = image.dimensions();
    let image = if look.blurred { hide(image) } else { shrink(image, edge) };
    let bytes = image.len();
    Ok(Decoded { image: render_image(image), bytes, natural, ends: Arc::new([]) })
}

/// Reads a picture upright. What this program cannot read, Windows may have a codec for.
fn read(bytes: &[u8]) -> Result<DynamicImage> {
    let own = || -> Result<DynamicImage> {
        let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
        let orientation = decoder.orientation()?;
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        Ok(image)
    };
    own().or_else(|error| super::codec::decode(bytes).map(DynamicImage::from).map_err(|_| error))
}

/// Something to recognise colours by, but nothing else.
fn hide(image: DynamicImage) -> RgbaImage {
    let small = image.thumbnail(56, 56).into_rgba8();
    image::imageops::blur(&small, 3.4)
}

/// Reduces a picture so that its shorter edge still covers `edge` pixels.
fn shrink(image: DynamicImage, edge: u32) -> RgbaImage {
    let (width, height) = image.dimensions();
    let scale = f64::from(edge) / f64::from(width.min(height).max(1));
    if scale >= 1. {
        return image.into_rgba8();
    }
    let target = |length: u32| ((f64::from(length) * scale).round() as u32).max(1);
    let (target_width, target_height) = (target(width), target(height));
    // Use the worker's SIMD instructions for common previews. Filter all four channels
    // independently, as image::resize_exact does, including RGB values at zero alpha.
    let output = match &image {
        DynamicImage::ImageRgb8(_) => Some(DynamicImage::new_rgb8(target_width, target_height)),
        DynamicImage::ImageRgba8(_) => Some(DynamicImage::new_rgba8(target_width, target_height)),
        _ => None,
    };
    if let Some(mut resized) = output {
        let options = fir::ResizeOptions::new()
            .resize_alg(fir::ResizeAlg::Convolution(fir::FilterType::CatmullRom))
            .use_alpha(false);
        if fir::Resizer::new().resize(&image, &mut resized, &options).is_ok() {
            return resized.into_rgba8();
        }
    }
    // A box filter does the bulk of a large reduction, a better one the last step.
    let image = if scale < 0.4 { image.thumbnail_exact(target_width * 2, target_height * 2) } else { image };
    image.resize_exact(target_width, target_height, FilterType::CatmullRom).into_rgba8()
}

/// Every frame of an animation, or nothing when the picture does not move.
fn decode_moving(bytes: &[u8], edge: u32) -> Option<Decoded> {
    let source = Cursor::new(bytes);
    let frames = match image::guess_format(bytes).ok()? {
        ImageFormat::Gif => GifDecoder::new(source).ok()?.into_frames(),
        ImageFormat::WebP => {
            let decoder = WebPDecoder::new(source).ok()?;
            decoder.has_animation().then_some(decoder)?.into_frames()
        }
        ImageFormat::Png => {
            let decoder = PngDecoder::new(source).ok()?;
            decoder.is_apng().ok()?.then_some(())?;
            decoder.apng().ok()?.into_frames()
        }
        _ => return None,
    };
    let (mut edge, mut total, mut natural) = (edge, 0, (0, 0));
    let mut kept: SmallVec<[Frame; 1]> = SmallVec::new();
    let mut ends = Vec::new();
    let mut end = Duration::ZERO;
    // A damaged end still leaves what could be read before it.
    for frame in frames.map_while(Result::ok) {
        let delay = Duration::from(frame.delay());
        end += if delay < SHORTEST { USUAL } else { delay };
        ends.push(end);
        natural = frame.buffer().dimensions();
        let image = bgra(shrink(frame.into_buffer().into(), edge));
        total += image.len();
        kept.push(Frame::new(image));
        while total > MOVING_BYTES && edge > 64 {
            edge /= 2;
            total = 0;
            for frame in &mut kept {
                let image = shrink(std::mem::take(frame.buffer_mut()).into(), edge);
                total += image.len();
                *frame = Frame::new(image);
            }
        }
    }
    (kept.len() > 1).then(|| Decoded {
        image: Arc::new(RenderImage::new(kept)),
        bytes: total,
        natural,
        ends: ends.into(),
    })
}

/// The order of channels GPUI wants.
fn bgra(mut image: RgbaImage) -> RgbaImage {
    for pixel in image.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    image
}

/// Hands pixels to GPUI.
pub fn render_image(image: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new([Frame::new(bgra(image))]))
}

/// Which frame is shown after this time, and how much longer it stays.
pub(super) fn frame_at(ends: &[Duration], elapsed: Duration) -> (usize, Duration) {
    let Some(whole) = ends.last().filter(|whole| !whole.is_zero()) else { return (0, Duration::MAX) };
    let within = Duration::from_nanos((elapsed.as_nanos() % whole.as_nanos()) as u64);
    let index = ends.partition_point(|end| *end <= within).min(ends.len() - 1);
    (index, ends[index] - within)
}

/// Decodes at full size, for whoever needs the pixels themselves.
pub fn open(bytes: &[u8]) -> Result<RgbaImage> {
    read(bytes).map(DynamicImage::into_rgba8).context("picture")
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Delay, Rgba, codecs::gif::GifEncoder};

    #[test]
    fn an_animation_keeps_its_frames_and_times() {
        let mut bytes = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut bytes);
            for (color, delay) in [([255, 0, 0, 255], 50), ([0, 255, 0, 255], 0), ([0, 0, 255, 255], 200)] {
                let image = RgbaImage::from_pixel(80, 40, Rgba(color));
                encoder.encode_frame(Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(delay, 1))).unwrap();
            }
        }
        let decoded = decode(&bytes, 20, Look { moving: true, ..Default::default() }).unwrap();
        assert_eq!((decoded.image.frame_count(), decoded.natural), (3, (80, 40)));
        assert_eq!(&*decoded.ends, [50, 150, 350].map(Duration::from_millis));
        assert_eq!(decoded.image.size(1).width.0, 40);
        let at = |millis| frame_at(&decoded.ends, Duration::from_millis(millis));
        assert_eq!(at(0), (0, Duration::from_millis(50)));
        assert_eq!(at(60), (1, Duration::from_millis(90)));
        assert_eq!(at(349), (2, Duration::from_millis(1)));
        assert_eq!(at(351).0, 0);

        let still = decode(&bytes, 20, Look::default()).unwrap();
        assert_eq!((still.image.frame_count(), still.ends.len()), (1, 0));
    }

    #[test]
    fn thumbnails_keep_aspect_ratio_and_straight_alpha() {
        let original = RgbaImage::from_pixel(192, 108, Rgba([25, 120, 230, 0]));
        assert_eq!(shrink(original.clone().into(), 512), original);
        let small = shrink(original.into(), 36);
        assert_eq!(small.dimensions(), (64, 36));
        assert_eq!(small.get_pixel(20, 20), &Rgba([25, 120, 230, 0]));

        let rgb = image::RgbImage::from_pixel(48, 72, image::Rgb([31, 71, 127]));
        let small = shrink(rgb.into(), 32);
        assert_eq!(small.dimensions(), (32, 48));
        assert_eq!(small.get_pixel(20, 20), &Rgba([31, 71, 127, 255]));
    }

    #[test]
    fn a_turned_picture_changes_its_sides() {
        let mut bytes = Vec::new();
        let image = RgbaImage::from_fn(60, 20, |x, _| Rgba(if x < 30 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }));
        image.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png).unwrap();
        let turned = decode(&bytes, 64, Look { turns: 1, ..Default::default() }).unwrap();
        assert_eq!(turned.natural, (20, 60));
        // The left end is at the top now. GPUI has blue first.
        assert_eq!(turned.image.as_bytes(0).unwrap()[..4], [0, 0, 255, 255]);
    }
}
