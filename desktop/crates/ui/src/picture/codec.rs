//! The codecs of Windows, for formats like AVIF and HEIC that this program does not bring along.

use std::cell::RefCell;

use anyhow::{Result, ensure};
use image::RgbaImage;
use windows::Win32::{
    Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory, WICBitmapDitherTypeNone,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    },
    System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
};

/// No picture this program shows is longer than this.
const LONGEST: u32 = 32_768;

thread_local! {
    static FACTORY: RefCell<Option<IWICImagingFactory>> = const { RefCell::new(None) };
}

fn factory() -> Result<IWICImagingFactory> {
    FACTORY.with_borrow_mut(|kept| {
        if let Some(factory) = kept {
            return Ok(factory.clone());
        }
        let factory: IWICImagingFactory = unsafe {
            // Fails harmlessly on a thread that has already chosen its model.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?
        };
        *kept = Some(factory.clone());
        Ok(factory)
    })
}

pub(super) fn decode(bytes: &[u8]) -> Result<RgbaImage> {
    let factory = factory()?;
    unsafe {
        // The stream only borrows the bytes; everything that reads it ends with this function.
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &decoder.GetFrame(0)?,
            &GUID_WICPixelFormat32bppRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.,
            WICBitmapPaletteTypeCustom,
        )?;
        let (mut width, mut height) = (0, 0);
        converter.GetSize(&mut width, &mut height)?;
        ensure!(width > 0 && height > 0 && width <= LONGEST && height <= LONGEST, "picture of {width} x {height}");
        let mut image = RgbaImage::new(width, height);
        converter.CopyPixels(std::ptr::null(), width * 4, &mut image)?;
        Ok(image)
    }
}

#[cfg(test)]
mod tests {
    use image::{ImageFormat, Rgba, RgbaImage};

    #[test]
    fn windows_reads_a_picture() {
        let picture = RgbaImage::from_pixel(5, 3, Rgba([10, 200, 30, 255]));
        let mut bytes = Vec::new();
        picture.write_to(&mut std::io::Cursor::new(&mut bytes), ImageFormat::Png).unwrap();
        assert_eq!(super::decode(&bytes).unwrap(), picture);
        assert!(super::decode(b"no picture").is_err());
    }
}
