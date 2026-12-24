//! Two canvases drawn at the same place and compared: side by side, mixed, divided by a line, or
//! as a map of where they differ.

use std::{any::Any, cell::RefCell, fmt, rc::Rc};

use anyhow::{Context, Result};
use gpui_kit::{GpuPainter, Hsla, IntoElement, Rgba, Styled, canvas};
use gpui_renderer_d3d11::GpuFrame;
use windows::Win32::{
    Foundation::RECT,
    Graphics::{
        Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Direct3D11::*, Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    },
};

use super::{
    DynamicBuffer, PerDevice, Target, report, shader,
    sprites::{SpriteView, Sprites},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VersusMode {
    #[default]
    SideBySide,
    Mixed,
    /// The first one left of a line, the second one right of it.
    Divided,
    /// Grey where both are the same, red to yellow where they differ.
    Difference,
}

#[derive(Clone)]
pub struct Versus {
    pub sides: [Sprites; 2],
    /// Both are looked at the same way. Side by side each has half of the area.
    pub views: [SpriteView; 2],
    pub mode: VersusMode,
    /// How much of the second one is mixed in, or where the line is, from 0 to 1.
    pub amount: f32,
    /// Makes small differences more visible.
    pub gain: f32,
    /// Behind what is transparent.
    pub paper: Hsla,
}

/// An element that draws the comparison and fills its parent.
pub fn versus_view(versus: Versus) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            window.paint_gpu(bounds, Rc::new(Painter { versus, scale: window.scale_factor() }));
        },
    )
    .size_full()
}

struct Painter {
    versus: Versus,
    scale: f32,
}

impl fmt::Debug for Painter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Versus({:?})", self.versus.mode)
    }
}

impl GpuPainter for Painter {
    fn paint(&self, frame: &dyn Any) {
        if let Some(frame) = frame.downcast_ref::<GpuFrame>() {
            report(self.draw(frame), frame);
        }
    }
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Constants {
    area: [f32; 4],
    paper: [f32; 4],
    mode: i32,
    amount: f32,
    gain: f32,
    cell: f32,
}

struct Pipeline {
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    rasterizer: ID3D11RasterizerState,
    constants: DynamicBuffer,
    targets: Option<[Target; 2]>,
}

thread_local! {
    static PIPELINE: RefCell<PerDevice<Pipeline>> = RefCell::default();
}

impl Painter {
    fn draw(&self, frame: &GpuFrame) -> Result<()> {
        let area = frame.bounds;
        let (width, height) = (area.size.width.0.round(), area.size.height.0.round());
        let clip = RECT {
            left: frame.clip.left().0.max(0.).round() as i32,
            top: frame.clip.top().0.max(0.).round() as i32,
            right: frame.clip.right().0.round() as i32,
            bottom: frame.clip.bottom().0.round() as i32,
        };
        if width < 2. || height < 1. || clip.right <= clip.left || clip.bottom <= clip.top {
            return Ok(());
        }
        let versus = &self.versus;
        let side = if versus.mode == VersusMode::SideBySide { (width / 2.).ceil() } else { width };
        PIPELINE.with_borrow_mut(|pipeline| {
            let pipeline = pipeline.get(&frame.device, Pipeline::new)?;
            let size = [side as u32, height as u32];
            if pipeline.targets.as_ref().is_none_or(|targets| targets[0].size != size) {
                let make = || Target::new(&frame.device, DXGI_FORMAT_B8G8R8A8_UNORM, size, 1);
                pipeline.targets = Some([make()?, make()?]);
            }
            let targets = pipeline.targets.as_ref().context("targets missing")?;
            for ((target, sprites), view) in targets.iter().zip(&versus.sides).zip(versus.views) {
                sprites.painter(view, self.scale).paint(&target.frame(&frame.device, &frame.context));
            }
            let paper = Rgba::from(versus.paper);
            let constants = Constants {
                area: [area.origin.x.0.round(), area.origin.y.0.round(), width, height],
                paper: [paper.r, paper.g, paper.b, 1.],
                mode: versus.mode as i32,
                amount: versus.amount.clamp(0., 1.),
                gain: versus.gain,
                cell: 14. * self.scale,
            };
            let constants = [pipeline.constants.write(frame, D3D11_BIND_CONSTANT_BUFFER, &[constants])?];
            let resources = targets.each_ref().map(|target| target.resource.clone());
            let context = &frame.context;
            unsafe {
                context.OMSetRenderTargets(Some(&[Some(frame.target_view.clone())]), None);
                context.OMSetBlendState(None, None, u32::MAX);
                context.OMSetDepthStencilState(None, 0);
                context.IASetInputLayout(None);
                context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                context.VSSetShader(&pipeline.vertex, None);
                context.PSSetShader(&pipeline.pixel, None);
                context.PSSetConstantBuffers(0, Some(&constants));
                context.PSSetShaderResources(0, Some(&resources));
                context.RSSetState(&pipeline.rasterizer);
                context.RSSetScissorRects(Some(&[clip]));
                context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    Width: frame.target_size[0] as f32,
                    Height: frame.target_size[1] as f32,
                    MaxDepth: 1.,
                    ..Default::default()
                }]));
                context.Draw(3, 0);
                // The targets are drawn into again in the next frame.
                context.PSSetShaderResources(0, Some(&[None, None]));
            }
            Ok(())
        })
    }
}

impl Pipeline {
    fn new(device: &ID3D11Device) -> Result<Self> {
        let (mut vertex, mut pixel, mut rasterizer) = (None, None, None);
        let desc = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            DepthClipEnable: true.into(),
            ScissorEnable: true.into(),
            ..Default::default()
        };
        unsafe {
            device.CreateVertexShader(shader!("versus_vs"), None, Some(&mut vertex))?;
            device.CreatePixelShader(shader!("versus_ps"), None, Some(&mut pixel))?;
            device.CreateRasterizerState(&desc, Some(&mut rasterizer))?;
        }
        Ok(Self {
            vertex: vertex.context("vertex shader missing")?,
            pixel: pixel.context("pixel shader missing")?,
            rasterizer: rasterizer.context("rasterizer state missing")?,
            constants: DynamicBuffer::default(),
            targets: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::{
        offscreen,
        sprites::{Alpha, Blend, SpriteTexture, WHITE, WHOLE},
    };
    use image::RgbaImage;

    fn canvas_of(color: [u8; 4]) -> Sprites {
        let texture = SpriteTexture::new(RgbaImage::from_pixel(4, 4, image::Rgba(color)), Alpha::Straight);
        let sprites = Sprites::new(vec![texture]);
        sprites.update(|frame| {
            frame.quad([0., 0., 1., 1.], WHOLE, WHITE);
            frame.finish(0, Blend::Normal);
        });
        sprites
    }

    #[test]
    fn each_mode_shows_both_sides() {
        let sides = [canvas_of([255, 0, 0, 255]), canvas_of([0, 0, 255, 255])];
        let view = SpriteView { world: [0., 0., 1., 1.], ..Default::default() };
        let look = |mode, amount, sides: [Sprites; 2]| {
            let versus = Versus { sides, views: [view; 2], mode, amount, gain: 1., paper: gpui_kit::black() };
            offscreen(64, 32, &Painter { versus, scale: 1. }).unwrap()
        };
        let at = |image: &RgbaImage, x: u32| image.get_pixel(x, 16).0;
        let beside = look(VersusMode::SideBySide, 0., sides.clone());
        assert_eq!((at(&beside, 16), at(&beside, 48)), ([255, 0, 0, 255], [0, 0, 255, 255]));
        let divided = look(VersusMode::Divided, 0.5, sides.clone());
        assert_eq!((at(&divided, 28), at(&divided, 36)), ([255, 0, 0, 255], [0, 0, 255, 255]));
        let mixed = at(&look(VersusMode::Mixed, 0.5, sides.clone()), 32);
        assert!(mixed[0].abs_diff(128) < 2 && mixed[2].abs_diff(128) < 2);
        let same = at(&look(VersusMode::Difference, 0., [sides[0].clone(), sides[0].clone()]), 32);
        let other = at(&look(VersusMode::Difference, 0., sides), 32);
        assert!(same[0] < 60 && other[0] == 255 && other[1] > 200);
    }
}
