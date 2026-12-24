//! Covers of EFMR Mods made from their 3D preview. The page draws the model, this puts it on a backdrop and
//! keeps it with the Mod.

use super::{LOADER, resolve};
use crate::{
    characters::{directories::canonical_character_key, images::images_dir},
    games::definitions::ENDFIELD,
    mods::{
        library::{Mod, PreviewMod, list_mods, notify_preview_changed},
        preview_gallery::{CUSTOM, find_preview_image, set_custom_image},
        store,
    },
    prelude::*,
};

pub const WIDTH: u32 = 960;
pub const HEIGHT: u32 = 720;
/// A picture with fewer pixels than this shows nothing.
const MIN_COVERAGE: usize = 64;
const QUALITY: u8 = 91;

/// The backdrop, a radial gradient: its centre, where it begins and ends, and its colours.
const CENTER: (f32, f32) = (480., 315.);
const RADII: (f32, f32) = (20., 620.);
const INNER: [f32; 3] = [72., 82., 102.];
const OUTER: [f32; 3] = [24., 28., 39.];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverResult {
    Saved,
    /// The model shows next to nothing. Another one of the Mod may do better.
    Empty,
    /// The Mod has a picture, or the user picked one meanwhile.
    Protected,
}

/// The EFMR Mods of a character that have no picture.
pub fn candidates(character: &str) -> Result<Vec<Mod>> {
    let mods = list_mods(character)?.mods;
    Ok(mods.into_iter().filter(|item| item.loader.as_deref() == Some(LOADER) && item.preview.is_none()).collect())
}

/// Takes [`WIDTH`] x [`HEIGHT`] straight RGBA with a transparent background.
pub fn save(character: &str, mod_name: &str, rgba: &[u8]) -> Result<CoverResult> {
    ensure!(rgba.len() == (WIDTH * HEIGHT * 4) as usize, t!("mods.efmr3d.badCover"));
    if rgba.chunks_exact(4).filter(|pixel| pixel[3] != 0).take(MIN_COVERAGE).count() < MIN_COVERAGE {
        return Ok(CoverResult::Empty);
    }
    let found = resolve(character, mod_name)?;
    if found.companion.is_none() && has_older_cover(character, mod_name) {
        return Ok(CoverResult::Protected);
    }
    let jpeg = compose(rgba)?;
    // A paste or a choice made in another window while the model was drawn always wins.
    let image = store::transaction(|| {
        if has_cover(&found)? { Ok(None) } else { set_custom_image(&found.path, &jpeg, ".jpg", None).map(Some) }
    })?;
    let Some(image) = image else { return Ok(CoverResult::Protected) };
    notify_preview_changed(character, mod_name, ENDFIELD, &image, CUSTOM, true);
    Ok(CoverResult::Saved)
}

fn has_cover(found: &PreviewMod) -> Result<bool> {
    let owner = store::owner(&found.path);
    for field in ["selection", "mime", "previewPicked"] {
        if store::get(&owner, field)?.is_some() {
            return Ok(true);
        }
    }
    Ok(find_preview_image(&found.path, &found.options).is_some())
}

/// Old versions of the manager kept covers of the primary loader's Mods beside the character's pictures,
/// and the details of a Mod still show them.
fn has_older_cover(character: &str, mod_name: &str) -> bool {
    let folder = images_dir().join(canonical_character_key(character, ENDFIELD));
    let prefix = mod_name.replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "_") + "_preview";
    std::fs::read_dir(folder).into_iter().flatten().flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        let extension = Path::new(&name).extension().unwrap_or_default().to_string_lossy().to_lowercase();
        name.starts_with(&prefix) && ["png", "jpg", "jpeg", "webp", "gif"].contains(&extension.as_str())
    })
}

/// Puts the picture on the backdrop and encodes it as JPEG.
fn compose(rgba: &[u8]) -> Result<Vec<u8>> {
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 3) as usize);
    for (index, pixel) in rgba.chunks_exact(4).enumerate() {
        let (x, y) = (index as u32 % WIDTH, index as u32 / WIDTH);
        let distance = (x as f32 + 0.5 - CENTER.0).hypot(y as f32 + 0.5 - CENTER.1);
        let at = ((distance - RADII.0) / (RADII.1 - RADII.0)).clamp(0., 1.);
        let alpha = f32::from(pixel[3]) / 255.;
        for channel in 0..3 {
            let behind = INNER[channel] + (OUTER[channel] - INNER[channel]) * at;
            pixels.push((f32::from(pixel[channel]) * alpha + behind * (1. - alpha)).round() as u8);
        }
    }
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, QUALITY)
        .encode(&pixels, WIDTH, HEIGHT, image::ExtendedColorType::Rgb8)?;
    Ok(jpeg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_lies_on_the_backdrop() {
        let mut rgba = vec![0; (WIDTH * HEIGHT * 4) as usize];
        // An opaque red block in the upper left corner.
        for y in 0..64 {
            for x in 0..64 {
                rgba[(y * WIDTH as usize + x) * 4..][..4].copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let picture = image::load_from_memory(&compose(&rgba).unwrap()).unwrap().into_rgb8();
        let near = |x, y, colour: [u8; 3]| {
            let found = picture.get_pixel(x, y).0;
            assert!(found.iter().zip(colour).all(|(a, b)| a.abs_diff(b) < 8), "{found:?} at {x},{y}");
        };
        assert_eq!(picture.dimensions(), (WIDTH, HEIGHT));
        near(20, 20, [255, 0, 0]);
        near(480, 315, [72, 82, 102]);
        near(959, 719, [24, 28, 39]);
    }

    #[test]
    fn an_empty_picture_and_a_wrong_size_are_told_apart() {
        let mut rgba = vec![0; (WIDTH * HEIGHT * 4) as usize];
        rgba[..63 * 4].fill(255);
        assert_eq!(save("a", "b", &rgba).unwrap(), CoverResult::Empty);
        assert!(save("a", "b", &rgba[4..]).is_err());
    }
}
