//! Drawing with the graphics card inside an element.
//!
//! [`Window::paint_gpu`](gpui_kit::Window::paint_gpu) runs a [`GpuPainter`] at its place in the
//! paint order with the window's own Direct3D 11 device. What a painter creates belongs to that
//! device and is made again when Windows replaces it.

pub mod mesh;
pub mod sprites;
pub mod versus;

use anyhow::{Context, Result};
use gpui_kit::{Bounds, GpuPainter, ScaledPixels, point, size};
use gpui_renderer_d3d11::GpuFrame;
use image::RgbaImage;
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0},
            Direct3D11::*,
            Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
        },
    },
    core::Interface,
};

/// A shader compiled by the build script.
macro_rules! shader {
    ($name:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".cso")).as_slice()
    };
}
pub(crate) use shader;

/// Something made for one device, and made again for another.
pub struct PerDevice<T>(Option<(ID3D11Device, T)>);

impl<T> Default for PerDevice<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T> PerDevice<T> {
    /// What belongs to `device`. Objects of a device that is gone are dropped here.
    pub fn get(&mut self, device: &ID3D11Device, make: impl FnOnce(&ID3D11Device) -> Result<T>) -> Result<&mut T> {
        if self.0.as_ref().is_none_or(|(owner, _)| owner != device) {
            self.0 = None;
            self.0 = Some((device.clone(), make(device)?));
        }
        self.0.as_mut().map(|(_, value)| value).context("device objects missing")
    }
}

/// A buffer the processor writes anew each time it is used.
#[derive(Default)]
pub struct DynamicBuffer {
    buffer: Option<ID3D11Buffer>,
    bytes: usize,
}

impl DynamicBuffer {
    /// Copies `data` into the buffer, which grows when it has to.
    pub fn write<T: Copy>(&mut self, frame: &GpuFrame, bind: D3D11_BIND_FLAG, data: &[T]) -> Result<Option<ID3D11Buffer>> {
        let bytes = size_of_val(data);
        if bytes == 0 {
            return Ok(None);
        }
        unsafe {
            if self.bytes < bytes {
                let capacity = bytes.next_power_of_two().max(1024);
                let desc = D3D11_BUFFER_DESC {
                    ByteWidth: capacity as u32,
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: bind.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    ..Default::default()
                };
                (self.buffer, self.bytes) = (None, 0);
                frame.device.CreateBuffer(&desc, None, Some(&mut self.buffer))?;
                self.bytes = capacity;
            }
            let buffer = self.buffer.as_ref().context("buffer missing")?;
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            frame.context.Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
            std::ptr::copy_nonoverlapping(data.as_ptr().cast::<u8>(), mapped.pData.cast::<u8>(), bytes);
            frame.context.Unmap(buffer, 0);
            Ok(Some(buffer.clone()))
        }
    }
}

/// A texture painters can draw into, to use it in another drawing.
pub struct Target {
    pub texture: ID3D11Texture2D,
    pub view: ID3D11RenderTargetView,
    /// For a shader. A multisampled target has none; resolve it into another one first.
    pub resource: Option<ID3D11ShaderResourceView>,
    pub size: [u32; 2],
}

impl Target {
    pub fn new(device: &ID3D11Device, format: DXGI_FORMAT, [width, height]: [u32; 2], samples: u32) -> Result<Self> {
        let readable = samples <= 1;
        let bind = D3D11_BIND_RENDER_TARGET.0 | if readable { D3D11_BIND_SHADER_RESOURCE.0 } else { 0 };
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: samples.max(1), Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: bind as u32,
            ..Default::default()
        };
        unsafe {
            let (mut texture, mut view, mut resource) = (None, None, None);
            device.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture = texture.context("texture missing")?;
            device.CreateRenderTargetView(&texture, None, Some(&mut view))?;
            if readable {
                device.CreateShaderResourceView(&texture, None, Some(&mut resource))?;
            }
            Ok(Self { texture, view: view.context("target view missing")?, resource, size: [width, height] })
        }
    }

    /// Empties the texture and makes the frame a painter needs to fill it. The painter that asks
    /// has to bind its own target again afterwards.
    pub fn frame(&self, device: &ID3D11Device, context: &ID3D11DeviceContext) -> GpuFrame {
        let [width, height] = self.size.map(|length| ScaledPixels(length as f32));
        let bounds = Bounds::new(point(ScaledPixels(0.), ScaledPixels(0.)), size(width, height));
        unsafe {
            context.ClearRenderTargetView(&self.view, &[0.; 4]);
            context.OMSetRenderTargets(Some(&[Some(self.view.clone())]), None);
        }
        GpuFrame {
            device: device.clone(),
            context: context.clone(),
            target_view: self.view.clone(),
            target_size: self.size,
            bounds,
            clip: bounds,
        }
    }
}

/// Runs a painter without a window and returns what it drew, with straight alpha. For covers and
/// thumbnails; call it on a worker thread, which gets a device of its own.
pub fn offscreen(width: u32, height: u32, painter: &dyn GpuPainter) -> Result<RgbaImage> {
    thread_local! {
        static DEVICE: std::cell::RefCell<Option<(ID3D11Device, ID3D11DeviceContext)>> = const { std::cell::RefCell::new(None) };
    }
    let (device, context) = DEVICE.with_borrow_mut(|kept| -> Result<_> {
        let usable = kept.as_ref().is_some_and(|(device, _)| unsafe { device.GetDeviceRemovedReason() }.is_ok());
        if !usable {
            *kept = Some(create_device()?);
        }
        kept.clone().context("device missing")
    })?;
    let Target { texture, .. } = {
        let target = Target::new(&device, DXGI_FORMAT_B8G8R8A8_UNORM, [width, height], 1)?;
        painter.paint(&target.frame(&device, &context));
        target
    };
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    let mut image = RgbaImage::new(width, height);
    unsafe {
        context.ClearState();
        texture.GetDesc(&mut desc);
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut copy = None;
        device.CreateTexture2D(&desc, None, Some(&mut copy))?;
        let copy = copy.context("texture missing")?;
        context.CopyResource(&copy, &texture);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        for (y, row) in image.chunks_exact_mut(width as usize * 4).enumerate() {
            let source = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
            std::ptr::copy_nonoverlapping(source, row.as_mut_ptr(), row.len());
        }
        context.Unmap(&copy, 0);
    }
    for pixel in image.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        let alpha = u32::from(pixel[3]);
        if alpha > 0 && alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    Ok(image)
}

fn create_device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut last = None;
    for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let (mut device, mut context) = (None, None);
        let created = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        };
        match (created, device, context) {
            (Ok(()), Some(device), Some(context)) => return Ok((device, context)),
            (Err(error), ..) => last = Some(error),
            _ => {}
        }
    }
    Err(last.map_or_else(|| anyhow::anyhow!("no Direct3D device"), Into::into))
}

/// Reports an error of a painter once, not in every frame.
pub fn report(result: Result<()>, frame: &GpuFrame) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static LAST: AtomicUsize = AtomicUsize::new(0);
    if let Err(error) = result {
        let device = frame.device.as_raw() as usize;
        if LAST.swap(device, Ordering::Relaxed) != device {
            log::error!("graphics: {error:#}");
        }
    }
}
