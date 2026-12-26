//! The pictures of a model.

use image::ImageReader;

use crate::prelude::*;

/// A picture of an atlas.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub path: PathBuf,
    /// The colours of the file are not multiplied with their coverage.
    pub straight: bool,
}

/// Decoded pixels, premultiplied: red, green, blue and alpha of each from the top left on.
#[derive(Clone, PartialEq)]
pub struct PageImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Page {
    pub fn decode(&self) -> Result<PageImage> {
        PageImage::open(&self.path, self.straight)
    }

    pub(super) fn size(&self) -> Result<(u32, u32)> {
        let reader = ImageReader::open(&self.path).with_context(|| self.path.display().to_string())?;
        Ok(reader.with_guessed_format()?.into_dimensions()?)
    }
}

impl PageImage {
    /// Reads a picture. `straight` pictures are premultiplied; do it before scaling them, or
    /// transparent padding bleeds into what is beside it.
    pub fn open(path: &Path, straight: bool) -> Result<Self> {
        let mut reader = ImageReader::open(path).with_context(|| path.display().to_string())?.with_guessed_format()?;
        reader.no_limits();
        let picture = reader.decode()?.into_rgba8();
        let (width, height) = picture.dimensions();
        let mut pixels = picture.into_raw();
        if straight {
            premultiply(&mut pixels);
        }
        Ok(Self { width, height, pixels })
    }
}

fn premultiply(pixels: &mut [u8]) {
    for pixel in pixels.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        if alpha == 0 {
            pixel[..3].fill(0);
        } else if alpha != 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
    }
}
