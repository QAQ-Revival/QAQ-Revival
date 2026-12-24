//! Pictures pasted or dropped onto a Mod.

use std::{io::Cursor, thread, time::Duration};

use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader, codecs::bmp::BmpDecoder};
use windows::Win32::{
    Foundation::HGLOBAL,
    System::{
        DataExchange::{CloseClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardFormatNameW, OpenClipboard},
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        Ole::{CF_DIB, CF_DIBV5},
    },
};

use crate::prelude::*;

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_PIXELS: u64 = 64 * 1024 * 1024;
/// 0.92, what browsers use for pictures.
const WEBP_QUALITY: f32 = 92.;

/// A picture as it is stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedImage {
    pub bytes: Vec<u8>,
    /// `png`, `webp` and so on.
    pub extension: &'static str,
}

fn invalid() -> Error {
    Error::msg(t!("backend.ipc.mods.invalidImageData"))
}

/// The kind of a complete picture, by its first and last bytes.
fn format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return None;
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(ImageFormat::Png);
    }
    if bytes.starts_with(&[0xff, 0xd8]) {
        return Some(ImageFormat::Jpeg);
    }
    if bytes.starts_with(b"BM") {
        return Some(ImageFormat::Bmp);
    }
    if (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) && bytes.len() >= 14 && bytes.ends_with(b";") {
        return Some(ImageFormat::Gif);
    }
    let webp = bytes.starts_with(b"RIFF")
        && bytes.len() >= 20
        && riff_length(bytes) == Some(bytes.len())
        && [b"WEBPVP8 ", b"WEBPVP8L", b"WEBPVP8X"].iter().any(|kind| &bytes[8..16] == *kind);
    webp.then_some(ImageFormat::WebP)
}

fn riff_length(bytes: &[u8]) -> Option<usize> {
    let size = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?);
    usize::try_from(size).ok()?.checked_add(8)
}

/// The animation chunk of an APNG comes before the first picture. Pixels are not searched.
fn is_animated_png(bytes: &[u8]) -> bool {
    let mut at = 8;
    while let Some(head) = bytes.get(at..at + 8) {
        let size = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        match &head[4..] {
            b"IDAT" => return false,
            b"acTL" if size == 8 && at + 20 <= bytes.len() => return true,
            _ => at += size.saturating_add(12),
        }
    }
    false
}

/// Checks a picture and turns stills into WebP. Animations and WebP keep their bytes.
pub fn encode(bytes: &[u8]) -> Result<EncodedImage> {
    let format = format(bytes).ok_or_else(invalid)?;
    let picture = decode(bytes, format).map_err(|error| {
        debug!("pasted picture: {error:#}");
        invalid()
    })?;
    let kept = match format {
        ImageFormat::Gif => Some("gif"),
        ImageFormat::WebP => Some("webp"),
        ImageFormat::Png if is_animated_png(bytes) => Some("png"),
        _ => None,
    };
    if let Some(extension) = kept {
        return Ok(EncodedImage { bytes: bytes.to_vec(), extension });
    }
    let pixels = picture.into_rgba8();
    let encoder = webp::Encoder::from_rgba(&pixels, pixels.width(), pixels.height());
    let encoded = encoder.encode_simple(false, WEBP_QUALITY).map_err(|_| invalid())?;
    Ok(EncodedImage { bytes: encoded.to_vec(), extension: "webp" })
}

/// The first picture of a file, turned the way a camera noted.
fn decode(bytes: &[u8], format: ImageFormat) -> Result<DynamicImage> {
    let mut decoder = ImageReader::with_format(Cursor::new(bytes), format).into_decoder()?;
    let (width, height) = decoder.dimensions();
    ensure!(width > 0 && height > 0 && u64::from(width) * u64::from(height) <= MAX_PIXELS, "{width}x{height}");
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

/// The picture on the clipboard, an animated one in its own format. `None` when there is none.
pub fn from_clipboard() -> Result<Option<Vec<u8>>> {
    let clipboard = Clipboard::open()?;
    let formats = clipboard.formats();
    // A bitmap is a single frame. The original comes first when the program offers it.
    for (name, expected) in
        [("gif", ImageFormat::Gif), ("webp", ImageFormat::WebP), ("apng", ImageFormat::Png), ("png", ImageFormat::Png)]
    {
        let mime = format!("image/{name}");
        let found = formats.iter().find(|(_, label)| label.eq_ignore_ascii_case(name) || label.eq_ignore_ascii_case(&mime));
        if let Some(bytes) = found.and_then(|(id, _)| clipboard.read(*id)).map(without_padding)
            && format(&bytes) == Some(expected)
        {
            return Ok(Some(bytes));
        }
    }
    let bitmap = [CF_DIBV5, CF_DIB].into_iter().find_map(|id| clipboard.read(id.0.into()));
    drop(clipboard);
    bitmap.map(|bytes| bitmap_to_png(&bytes)).transpose()
}

/// Clipboard memory may be longer than what was put into it.
fn without_padding(mut bytes: Vec<u8>) -> Vec<u8> {
    if bytes.starts_with(b"RIFF") {
        bytes.truncate(riff_length(&bytes).unwrap_or(usize::MAX));
    } else if bytes.starts_with(b"GIF8") {
        let end = bytes.iter().rposition(|byte| *byte != 0).map_or(0, |last| last + 1);
        bytes.truncate(end);
    }
    bytes
}

fn bitmap_to_png(bitmap: &[u8]) -> Result<Vec<u8>> {
    let decoder = BmpDecoder::new_without_file_header(Cursor::new(bitmap)).map_err(|_| invalid())?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|_| invalid())?.into_rgba8();
    // Many programs leave the fourth byte of a pixel empty instead of opaque.
    if picture.pixels().all(|pixel| pixel.0[3] == 0) {
        picture.pixels_mut().for_each(|pixel| pixel.0[3] = 255);
    }
    let mut png = Vec::new();
    picture.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
    Ok(png)
}

/// The system clipboard, open until dropped.
struct Clipboard;

impl Clipboard {
    fn open() -> Result<Self> {
        let mut tries = 0;
        loop {
            // SAFETY: no window has to own the clipboard for reading it.
            match unsafe { OpenClipboard(None) } {
                Ok(()) => return Ok(Self),
                // Another program is using it for a moment.
                Err(_) if tries < 10 => {
                    tries += 1;
                    thread::sleep(Duration::from_millis(20));
                }
                Err(error) => return Err(error.into()),
            }
        }
    }

    /// The formats programs named themselves.
    fn formats(&self) -> Vec<(u32, String)> {
        let (mut formats, mut id) = (Vec::new(), 0);
        loop {
            // SAFETY: the clipboard is open and the name is written into a buffer of known length.
            id = unsafe { EnumClipboardFormats(id) };
            if id == 0 {
                return formats;
            }
            let mut name = [0u16; 128];
            let length = unsafe { GetClipboardFormatNameW(id, &mut name) };
            if length > 0 {
                formats.push((id, String::from_utf16_lossy(&name[..length as usize])));
            }
        }
    }

    fn read(&self, id: u32) -> Option<Vec<u8>> {
        // SAFETY: the clipboard owns the memory and stays open while it is copied.
        unsafe {
            let memory = HGLOBAL(GetClipboardData(id).ok()?.0);
            let size = GlobalSize(memory);
            let start = GlobalLock(memory).cast::<u8>();
            if start.is_null() {
                return None;
            }
            let bytes = (size <= 4 * MAX_BYTES).then(|| std::slice::from_raw_parts(start, size).to_vec());
            let _ = GlobalUnlock(memory);
            bytes
        }
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: opened by `open`.
        let _ = unsafe { CloseClipboard() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    fn png() -> Vec<u8> {
        let mut bytes = Vec::new();
        let picture = image::RgbaImage::from_fn(15, 26, |x, y| image::Rgba([x as u8 * 16, y as u8 * 9, 0, 128]));
        picture.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png).unwrap();
        bytes
    }

    #[test]
    fn a_still_becomes_webp_with_its_size_and_transparency() {
        let encoded = encode(&png()).unwrap();
        assert_eq!((encoded.extension, format(&encoded.bytes)), ("webp", Some(ImageFormat::WebP)));
        let picture = decode(&encoded.bytes, ImageFormat::WebP).unwrap().into_rgba8();
        assert_eq!((picture.dimensions(), picture.get_pixel(3, 3).0[3]), ((15, 26), 128));
    }

    #[test]
    fn animations_and_webp_keep_their_bytes_and_broken_data_is_refused() {
        let gif = STANDARD.decode("R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==").unwrap();
        let webp = STANDARD.decode("UklGRiIAAABXRUJQVlA4IBYAAAAwAQCdASoBAAEADsD+JaQAA3AAAAAA").unwrap();
        let still = png();
        let animation = [&[0, 0, 0, 8][..], b"acTL", &[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]].concat();
        let animated = [&still[..33], &animation, &still[33..]].concat();
        assert!(is_animated_png(&animated) && !is_animated_png(&still));
        for (bytes, extension) in [(&gif, "gif"), (&webp, "webp")] {
            assert_eq!(encode(bytes).unwrap(), EncodedImage { bytes: bytes.clone(), extension });
        }
        let padded = [&gif[..], &[0; 9]].concat();
        assert_eq!(format(&padded), None);
        assert_eq!(without_padding(padded), gif);
        assert!(encode(b"not a picture").is_err());
        assert!(encode(&still[..40]).is_err());
    }
}
