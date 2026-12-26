//! Textured triangles in two dimensions, as Spine models are made of.
//!
//! ```ignore
//! // Once; the view keeps it.
//! let sprites = Sprites::new(vec![SpriteTexture::new(page, Alpha::Straight)]);
//! // For every frame of the animation. The buffers are used again.
//! sprites.update(|frame| {
//!     frame.quad([0., 0., 64., 64.], [0., 0., 0.5, 0.5], WHITE);
//!     frame.finish(0, Blend::Normal);
//! });
//! // In render, beneath a `Viewer::draw`:
//! sprite_view(&sprites, SpriteView { world: [-200., 0., 400., 600.], up: true, view, ..Default::default() })
//! ```

use std::{any::Any, cell::RefCell, fmt, ops::Range, rc::Rc, sync::Arc};

use anyhow::{Context, Result};
use gpui_kit::{GpuPainter, IntoElement, Pixels, Styled, canvas, px};
use gpui_renderer_d3d11::GpuFrame;
use image::RgbaImage;
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_SRV_DIMENSION_TEXTURE2D},
            Direct3D11::*,
            Dxgi::Common::*,
        },
    },
    core::s,
};

use super::{DynamicBuffer, PerDevice, report, shader};
use crate::viewer::ViewTransform;

pub const WHITE: [u8; 4] = [255; 4];
/// The rectangle that leaves out nothing of a texture.
pub const WHOLE: [f32; 4] = [0., 0., 1., 1.];

/// How the colours of a picture relate to its alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alpha {
    #[default]
    Straight,
    /// The colours are already multiplied by it.
    Premultiplied,
}

/// The pixels of an atlas page. Copies share them.
#[derive(Clone)]
pub struct SpriteTexture(Arc<RgbaImage>);

impl SpriteTexture {
    pub fn new(mut image: RgbaImage, alpha: Alpha) -> Self {
        if alpha == Alpha::Straight {
            // Smaller levels and smoothed edges are only right with premultiplied colours.
            for pixel in image.chunks_exact_mut(4) {
                let alpha = u32::from(pixel[3]);
                for channel in &mut pixel[..3] {
                    *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
                }
            }
        }
        Self(Arc::new(image))
    }

    pub fn size(&self) -> (u32, u32) {
        self.0.dimensions()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct SpriteVertex {
    pub position: [f32; 2],
    /// From 0 to 1, beginning at the upper left corner of the texture.
    pub uv: [f32; 2],
    /// Multiplies the texture; straight RGBA.
    pub light: [u8; 4],
    /// Spine's dark colour, which tints the dark parts. Its alpha is not used.
    pub dark: [u8; 4],
    /// The part of the texture that may be seen: left, top, right, bottom. Beyond it nothing is
    /// drawn, so neighbours in an atlas do not shine through.
    pub within: [f32; 4],
}

impl Default for SpriteVertex {
    fn default() -> Self {
        Self { position: [0.; 2], uv: [0.; 2], light: WHITE, dark: [0; 4], within: WHOLE }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Blend {
    #[default]
    Normal,
    Additive,
    Multiply,
    Screen,
}

impl Blend {
    const ALL: [Blend; 4] = [Blend::Normal, Blend::Additive, Blend::Multiply, Blend::Screen];

    /// Source and destination factors for premultiplied colours.
    fn factors(self) -> (D3D11_BLEND, D3D11_BLEND) {
        match self {
            Blend::Normal => (D3D11_BLEND_ONE, D3D11_BLEND_INV_SRC_ALPHA),
            Blend::Additive => (D3D11_BLEND_ONE, D3D11_BLEND_ONE),
            Blend::Multiply => (D3D11_BLEND_DEST_COLOR, D3D11_BLEND_INV_SRC_ALPHA),
            Blend::Screen => (D3D11_BLEND_ONE, D3D11_BLEND_INV_SRC_COLOR),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Draw { texture: usize, blend: Blend },
    /// The triangles of a polygon nothing is drawn outside of.
    Clip,
    ClipEnd,
}

struct Batch {
    kind: Kind,
    indices: Range<u32>,
}

/// The triangles of one moment. Call [`finish`](Self::finish) whenever texture or blend mode
/// change, and once at the end.
#[derive(Default)]
pub struct SpriteFrame {
    pub vertices: Vec<SpriteVertex>,
    /// Three for each triangle, counted from the first vertex of the frame. Both sides are seen.
    pub indices: Vec<u32>,
    batches: Vec<Batch>,
}

impl SpriteFrame {
    fn end(&mut self, kind: Kind) {
        let start = self.batches.last().map_or(0, |batch| batch.indices.end);
        let end = self.indices.len() as u32;
        match self.batches.last_mut() {
            Some(batch) if batch.kind == kind && kind != Kind::Clip => batch.indices.end = end,
            _ if start == end && kind != Kind::ClipEnd => {}
            _ => self.batches.push(Batch { kind, indices: start..end }),
        }
    }

    /// Draws the triangles added since the last call with this texture and blend mode.
    pub fn finish(&mut self, texture: usize, blend: Blend) {
        self.end(Kind::Draw { texture, blend });
    }

    /// Hides what follows outside of a polygon, until [`clip_end`](Self::clip_end) or the next
    /// polygon. It may be concave; where it overlaps itself is outside. Finish what was added
    /// before.
    pub fn clip(&mut self, polygon: &[[f32; 2]]) {
        let first = self.vertices.len() as u32;
        let vertex = |position: &[f32; 2]| SpriteVertex { position: *position, ..Default::default() };
        self.vertices.extend(polygon.iter().map(vertex));
        for corner in 1..(polygon.len() as u32).saturating_sub(1) {
            self.indices.extend([first, first + corner, first + corner + 1]);
        }
        self.finish_clip();
    }

    /// Begins a clip from the triangles just appended, already a fan of the outline.
    pub fn finish_clip(&mut self) {
        self.end(Kind::Clip);
    }

    pub fn clip_end(&mut self) {
        self.end(Kind::ClipEnd);
    }

    /// Adds triangles whose indices begin at 0.
    pub fn triangles(&mut self, vertices: &[SpriteVertex], indices: impl IntoIterator<Item = u32>) {
        let first = self.vertices.len() as u32;
        self.vertices.extend_from_slice(vertices);
        self.indices.extend(indices.into_iter().map(|index| index + first));
    }

    /// Adds a rectangle; both are left, top, right, bottom.
    pub fn quad(&mut self, place: [f32; 4], uv: [f32; 4], light: [u8; 4]) {
        let corner = |x: usize, y: usize| SpriteVertex {
            position: [place[x], place[y]],
            uv: [uv[x], uv[y]],
            light,
            ..Default::default()
        };
        self.triangles(&[corner(0, 1), corner(2, 1), corner(2, 3), corner(0, 3)], [0, 1, 2, 0, 2, 3]);
    }
}

struct Inner {
    textures: Vec<SpriteTexture>,
    frame: SpriteFrame,
    /// Raised by every update; the buffers on the card keep the last one they were given.
    revision: u64,
    uploaded: PerDevice<Uploaded>,
}

/// Textures and the triangles drawn with them. Copies share one canvas.
#[derive(Clone)]
pub struct Sprites(Rc<RefCell<Inner>>);

impl Sprites {
    /// The textures are uploaded when first drawn and freed with the last copy.
    pub fn new(textures: Vec<SpriteTexture>) -> Self {
        Self(Rc::new(RefCell::new(Inner {
            textures,
            frame: SpriteFrame::default(),
            revision: 0,
            uploaded: PerDevice::default(),
        })))
    }

    /// Replaces the triangles. The view still has to be drawn again.
    pub fn update(&self, fill: impl FnOnce(&mut SpriteFrame)) {
        let mut inner = self.0.borrow_mut();
        let frame = &mut inner.frame;
        frame.vertices.clear();
        frame.indices.clear();
        frame.batches.clear();
        fill(frame);
        inner.revision += 1;
    }

    /// The smallest rectangle around all triangles: left, lowest y, width, height.
    pub fn bounds(&self) -> Option<[f32; 4]> {
        let inner = self.0.borrow();
        let mut points = inner.frame.vertices.iter().map(|vertex| vertex.position);
        let [mut left, mut low] = points.next()?;
        let (mut right, mut high) = (left, low);
        for [x, y] in points {
            (left, right) = (left.min(x), right.max(x));
            (low, high) = (low.min(y), high.max(y));
        }
        Some([left, low, right - left, high - low])
    }

    /// For [`Window::paint_gpu`](gpui_kit::Window::paint_gpu), [`offscreen`](super::offscreen)
    /// or a [`Target`](super::Target). `scale` is the number of device pixels in a logical one.
    pub fn painter(&self, view: SpriteView, scale: f32) -> impl GpuPainter + use<> {
        Painter { sprites: self.clone(), view, scale }
    }
}

/// How a canvas is looked at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteView {
    /// What is shown whole when nothing is zoomed: left, lowest y, width, height.
    pub world: [f32; 4],
    /// Whether y grows upwards, as in Spine.
    pub up: bool,
    pub view: ViewTransform,
    /// The corners of the area are cut off with this radius.
    pub corner: Pixels,
    pub opacity: f32,
}

impl Default for SpriteView {
    fn default() -> Self {
        Self { world: [0., 0., 1., 1.], up: false, view: ViewTransform::default(), corner: px(0.), opacity: 1. }
    }
}

/// An element that draws a canvas and fills its parent.
pub fn sprite_view(sprites: &Sprites, view: SpriteView) -> impl IntoElement + use<> {
    let sprites = sprites.clone();
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            window.paint_gpu(bounds, Rc::new(sprites.painter(view, window.scale_factor())));
        },
    )
    .size_full()
}

struct Painter {
    sprites: Sprites,
    view: SpriteView,
    scale: f32,
}

impl fmt::Debug for Painter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Sprites({:?})", self.view)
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
    scale: [f32; 2],
    offset: [f32; 2],
    shape: [f32; 4],
    radius: f32,
    opacity: f32,
    pad: [f32; 2],
}

/// What a canvas has on the card.
struct Uploaded {
    textures: Vec<Option<ID3D11ShaderResourceView>>,
    vertices: DynamicBuffer,
    indices: DynamicBuffer,
    topology: Vec<u32>,
    buffers: (Option<ID3D11Buffer>, Option<ID3D11Buffer>),
    revision: Option<u64>,
}

/// What all canvases of a device share.
struct Pipeline {
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    sampler: ID3D11SamplerState,
    blends: Vec<ID3D11BlendState>,
    /// Writes no colour, for the polygons of a clip.
    no_color: ID3D11BlendState,
    /// Tests nothing. The default would compare depths as soon as a stencil is bound.
    open: ID3D11DepthStencilState,
    invert: ID3D11DepthStencilState,
    inside: ID3D11DepthStencilState,
    rasterizer: ID3D11RasterizerState,
    constants: DynamicBuffer,
    stencil: Option<([u32; 2], ID3D11DepthStencilView)>,
}

thread_local! {
    static PIPELINE: RefCell<PerDevice<Pipeline>> = RefCell::default();
}

impl Painter {
    fn draw(&self, frame: &GpuFrame) -> Result<()> {
        let mut inner = self.sprites.0.borrow_mut();
        let Inner { textures, frame: triangles, revision, uploaded } = &mut *inner;
        let area = frame.bounds;
        let (width, height) = (area.size.width.0, area.size.height.0);
        let clip = RECT {
            left: frame.clip.left().0.max(0.).round() as i32,
            top: frame.clip.top().0.max(0.).round() as i32,
            right: frame.clip.right().0.round() as i32,
            bottom: frame.clip.bottom().0.round() as i32,
        };
        let visible = width >= 1. && height >= 1. && clip.right > clip.left && clip.bottom > clip.top;
        if triangles.batches.is_empty() || !visible {
            return Ok(());
        }
        let uploaded = uploaded.get(&frame.device, |_| {
            Ok(Uploaded {
                textures: vec![None; textures.len()],
                vertices: DynamicBuffer::default(),
                indices: DynamicBuffer::default(),
                topology: Vec::new(),
                buffers: (None, None),
                revision: None,
            })
        })?;
        if uploaded.revision != Some(*revision) {
            // Only pages of the current pose need a texture. Other animations may never be opened.
            for batch in &triangles.batches {
                if let Kind::Draw { texture, .. } = batch.kind
                    && let Some(slot) = uploaded.textures.get_mut(texture)
                    && slot.is_none()
                {
                    *slot = upload(frame, &textures[texture].0)?;
                }
            }
            uploaded.buffers.0 = uploaded.vertices.write(frame, D3D11_BIND_VERTEX_BUFFER, &triangles.vertices)?;
            // Motion usually changes positions but leaves every triangle intact.
            if uploaded.topology != triangles.indices {
                uploaded.buffers.1 = uploaded.indices.write(frame, D3D11_BIND_INDEX_BUFFER, &triangles.indices)?;
                uploaded.topology.clone_from(&triangles.indices);
            }
            uploaded.revision = Some(*revision);
        }
        PIPELINE.with_borrow_mut(|pipeline| {
            let pipeline = pipeline.get(&frame.device, Pipeline::new)?;
            let constants = [pipeline.constants.write(frame, D3D11_BIND_CONSTANT_BUFFER, &[self.constants(frame)])?];
            let clips = triangles.batches.iter().any(|batch| batch.kind == Kind::Clip);
            let stencil = if clips { Some(pipeline.stencil(frame)?) } else { None };
            let context = &frame.context;
            unsafe {
                context.OMSetRenderTargets(Some(&[Some(frame.target_view.clone())]), stencil.as_ref());
                context.OMSetDepthStencilState(&pipeline.open, 0);
                context.IASetInputLayout(&pipeline.layout);
                context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                let stride = size_of::<SpriteVertex>() as u32;
                context.IASetVertexBuffers(0, 1, Some(&uploaded.buffers.0), Some(&stride), Some(&0));
                context.IASetIndexBuffer(uploaded.buffers.1.as_ref(), DXGI_FORMAT_R32_UINT, 0);
                context.VSSetShader(&pipeline.vertex, None);
                context.PSSetShader(&pipeline.pixel, None);
                context.VSSetConstantBuffers(0, Some(&constants));
                context.PSSetConstantBuffers(0, Some(&constants));
                context.PSSetSamplers(0, Some(&[Some(pipeline.sampler.clone())]));
                context.RSSetState(&pipeline.rasterizer);
                context.RSSetScissorRects(Some(&[clip]));
                context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    Width: frame.target_size[0] as f32,
                    Height: frame.target_size[1] as f32,
                    MaxDepth: 1.,
                    ..Default::default()
                }]));
                for batch in &triangles.batches {
                    match batch.kind {
                        Kind::Draw { texture, blend } => {
                            let Some(Some(texture)) = uploaded.textures.get(texture) else { continue };
                            context.PSSetShaderResources(0, Some(&[Some(texture.clone())]));
                            context.OMSetBlendState(&pipeline.blends[blend as usize], None, u32::MAX);
                            context.DrawIndexed(batch.indices.len() as u32, batch.indices.start, 0);
                        }
                        Kind::Clip => {
                            if let Some(stencil) = &stencil {
                                context.ClearDepthStencilView(stencil, D3D11_CLEAR_STENCIL.0 as u32, 1., 0);
                            }
                            context.OMSetBlendState(&pipeline.no_color, None, u32::MAX);
                            context.OMSetDepthStencilState(&pipeline.invert, 0);
                            context.DrawIndexed(batch.indices.len() as u32, batch.indices.start, 0);
                            context.OMSetDepthStencilState(&pipeline.inside, 1);
                        }
                        Kind::ClipEnd => context.OMSetDepthStencilState(&pipeline.open, 0),
                    }
                }
                context.PSSetShaderResources(0, Some(&[None]));
                context.OMSetRenderTargets(Some(&[Some(frame.target_view.clone())]), None);
            }
            Ok(())
        })
    }

    fn constants(&self, frame: &GpuFrame) -> Constants {
        let area = frame.bounds;
        let (width, height) = (area.size.width.0, area.size.height.0);
        let [left, low, world_width, world_height] = self.view.world;
        let ViewTransform { zoom, pan } = self.view.view;
        let fit = (width / world_width.max(f32::EPSILON)).min(height / world_height.max(f32::EPSILON)) * zoom;
        let direction = if self.view.up { -1. } else { 1. };
        // Where the middle of the world is on the target, in pixels.
        let middle = [
            area.origin.x.0 + width / 2. + f32::from(pan.x) * self.scale,
            area.origin.y.0 + height / 2. + f32::from(pan.y) * self.scale,
        ];
        let [target_width, target_height] = frame.target_size.map(|length| length as f32);
        let scale = [fit * 2. / target_width, -fit * direction * 2. / target_height];
        Constants {
            scale,
            offset: [
                middle[0] * 2. / target_width - 1. - (left + world_width / 2.) * scale[0],
                1. - middle[1] * 2. / target_height - (low + world_height / 2.) * scale[1],
            ],
            shape: [area.origin.x.0, area.origin.y.0, width, height],
            radius: (f32::from(self.view.corner) * self.scale).min(width.min(height) / 2.),
            opacity: self.view.opacity,
            pad: [0.; 2],
        }
    }
}

/// Copies a picture to the card with all its smaller levels.
fn upload(frame: &GpuFrame, image: &RgbaImage) -> Result<Option<ID3D11ShaderResourceView>> {
    let (width, height) = image.dimensions();
    if width == 0 || height == 0 {
        return Ok(None);
    }
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 0,
        ArraySize: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
    };
    let view = D3D11_SHADER_RESOURCE_VIEW_DESC {
        Format: desc.Format,
        ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
        Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: 0, MipLevels: u32::MAX },
        },
    };
    unsafe {
        let mut texture = None;
        frame.device.CreateTexture2D(&desc, None, Some(&mut texture))?;
        let texture = texture.context("texture missing")?;
        let mut resource = None;
        frame.device.CreateShaderResourceView(&texture, Some(&view), Some(&mut resource))?;
        let resource = resource.context("texture view missing")?;
        frame.context.UpdateSubresource(&texture, 0, None, image.as_raw().as_ptr().cast(), width * 4, 0);
        frame.context.GenerateMips(&resource);
        Ok(Some(resource))
    }
}

impl Pipeline {
    fn new(device: &ID3D11Device) -> Result<Self> {
        let element = |name, index, format, offset| D3D11_INPUT_ELEMENT_DESC {
            SemanticName: name,
            SemanticIndex: index,
            Format: format,
            AlignedByteOffset: offset,
            InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
            ..Default::default()
        };
        let elements = [
            element(s!("POSITION"), 0, DXGI_FORMAT_R32G32_FLOAT, 0),
            element(s!("TEXCOORD"), 0, DXGI_FORMAT_R32G32_FLOAT, 8),
            element(s!("COLOR"), 0, DXGI_FORMAT_R8G8B8A8_UNORM, 16),
            element(s!("COLOR"), 1, DXGI_FORMAT_R8G8B8A8_UNORM, 20),
            element(s!("TEXCOORD"), 1, DXGI_FORMAT_R32G32B32A32_FLOAT, 24),
        ];
        let blend_state = |blend: Option<Blend>| -> Result<ID3D11BlendState> {
            let (source, destination) = blend.unwrap_or_default().factors();
            let mut desc = D3D11_BLEND_DESC::default();
            desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: blend.is_some().into(),
                SrcBlend: source,
                DestBlend: destination,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: if blend.is_some() { D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8 } else { 0 },
            };
            let mut state = None;
            unsafe { device.CreateBlendState(&desc, Some(&mut state))? };
            state.context("blend state missing")
        };
        let stencil_state = |on: bool, test: D3D11_COMPARISON_FUNC, pass: D3D11_STENCIL_OP| -> Result<_> {
            let face = D3D11_DEPTH_STENCILOP_DESC {
                StencilFailOp: D3D11_STENCIL_OP_KEEP,
                StencilDepthFailOp: D3D11_STENCIL_OP_KEEP,
                StencilPassOp: pass,
                StencilFunc: test,
            };
            let desc = D3D11_DEPTH_STENCIL_DESC {
                DepthFunc: D3D11_COMPARISON_ALWAYS,
                StencilEnable: on.into(),
                StencilReadMask: 1,
                StencilWriteMask: 1,
                FrontFace: face,
                BackFace: face,
                ..Default::default()
            };
            let mut state = None;
            unsafe { device.CreateDepthStencilState(&desc, Some(&mut state))? };
            let state: Option<ID3D11DepthStencilState> = state;
            state.context("stencil state missing")
        };
        unsafe {
            let (mut vertex, mut pixel, mut layout, mut sampler, mut rasterizer) = (None, None, None, None, None);
            device.CreateVertexShader(shader!("sprites_vs"), None, Some(&mut vertex))?;
            device.CreatePixelShader(shader!("sprites_ps"), None, Some(&mut pixel))?;
            device.CreateInputLayout(&elements, shader!("sprites_vs"), Some(&mut layout))?;
            let desc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                // Drawings look sharper with slightly larger levels.
                MipLODBias: -0.4,
                MaxAnisotropy: 1,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            device.CreateSamplerState(&desc, Some(&mut sampler))?;
            let desc = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                DepthClipEnable: true.into(),
                ScissorEnable: true.into(),
                ..Default::default()
            };
            device.CreateRasterizerState(&desc, Some(&mut rasterizer))?;
            Ok(Self {
                vertex: vertex.context("vertex shader missing")?,
                pixel: pixel.context("pixel shader missing")?,
                layout: layout.context("input layout missing")?,
                sampler: sampler.context("sampler missing")?,
                rasterizer: rasterizer.context("rasterizer state missing")?,
                blends: Blend::ALL.into_iter().map(|blend| blend_state(Some(blend))).collect::<Result<_>>()?,
                no_color: blend_state(None)?,
                open: stencil_state(false, D3D11_COMPARISON_ALWAYS, D3D11_STENCIL_OP_KEEP)?,
                invert: stencil_state(true, D3D11_COMPARISON_ALWAYS, D3D11_STENCIL_OP_INVERT)?,
                inside: stencil_state(true, D3D11_COMPARISON_EQUAL, D3D11_STENCIL_OP_KEEP)?,
                constants: DynamicBuffer::default(),
                stencil: None,
            })
        }
    }

    /// A stencil as large as the target.
    fn stencil(&mut self, frame: &GpuFrame) -> Result<ID3D11DepthStencilView> {
        if let Some((_, view)) = self.stencil.as_ref().filter(|(size, _)| *size == frame.target_size) {
            return Ok(view.clone());
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: frame.target_size[0],
            Height: frame.target_size[1],
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_D24_UNORM_S8_UINT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_DEPTH_STENCIL.0 as u32,
            ..Default::default()
        };
        let (mut texture, mut view) = (None, None);
        unsafe {
            frame.device.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture = texture.context("stencil missing")?;
            frame.device.CreateDepthStencilView(&texture, None, Some(&mut view))?;
        }
        let view = view.context("stencil view missing")?;
        self.stencil = Some((frame.target_size, view.clone()));
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn texture(color: [u8; 4]) -> SpriteTexture {
        SpriteTexture::new(RgbaImage::from_pixel(8, 8, Rgba(color)), Alpha::Straight)
    }

    #[track_caller]
    fn near(image: &RgbaImage, x: u32, y: u32, wanted: [u8; 4]) {
        let found = image.get_pixel(x, y).0;
        assert!((0..4).all(|index| found[index].abs_diff(wanted[index]) <= 2), "{x},{y}: {found:?} not {wanted:?}");
    }

    #[test]
    fn blend_modes_and_directions() {
        let sprites = Sprites::new(vec![texture([128, 128, 128, 255]), texture([255, 128, 0, 128])]);
        sprites.update(|frame| {
            frame.quad([0., 0., 4., 1.], WHOLE, WHITE);
            frame.finish(0, Blend::Normal);
            for (index, blend) in Blend::ALL.into_iter().enumerate() {
                let left = index as f32;
                frame.quad([left, 0., left + 1., 0.5], WHOLE, WHITE);
                frame.finish(1, blend);
            }
        });
        assert_eq!(sprites.bounds(), Some([0., 0., 4., 1.]));
        let view = SpriteView { world: [0., 0., 4., 1.], up: true, ..Default::default() };
        let image = super::super::offscreen(80, 20, &sprites.painter(view, 1.)).unwrap();
        // y grows upwards, so the squares lie in the lower half.
        near(&image, 10, 5, [128, 128, 128, 255]);
        near(&image, 10, 15, [192, 128, 64, 255]);
        near(&image, 30, 15, [255, 192, 128, 255]);
        near(&image, 50, 15, [128, 96, 64, 255]);
        near(&image, 70, 15, [192, 160, 128, 255]);
    }

    #[test]
    fn polygons_and_uv_rectangles_hide_what_is_outside() {
        let sprites = Sprites::new(vec![texture([255, 255, 255, 255])]);
        sprites.update(|frame| {
            // An L: the upper right quarter is cut out.
            frame.clip(&[[0., 0.], [10., 0.], [10., 10.], [20., 10.], [20., 20.], [0., 20.]]);
            frame.quad([0., 0., 20., 20.], WHOLE, [255, 0, 0, 255]);
            frame.finish(0, Blend::Normal);
            frame.clip_end();
            let corner = |x: f32, y: f32| SpriteVertex {
                position: [20. + x * 20., y * 20.],
                uv: [x, y],
                within: [0., 0., 0.5, 1.],
                ..Default::default()
            };
            frame.triangles(&[corner(0., 0.), corner(1., 0.), corner(1., 1.), corner(0., 1.)], [0, 1, 2, 0, 2, 3]);
            frame.finish(0, Blend::Normal);
        });
        let view = SpriteView { world: [0., 0., 40., 20.], ..Default::default() };
        let image = super::super::offscreen(80, 40, &sprites.painter(view, 1.)).unwrap();
        near(&image, 10, 10, [255, 0, 0, 255]);
        near(&image, 30, 30, [255, 0, 0, 255]);
        near(&image, 30, 10, [0, 0, 0, 0]);
        near(&image, 50, 20, [255, 255, 255, 255]);
        near(&image, 70, 20, [0, 0, 0, 0]);
    }
}
