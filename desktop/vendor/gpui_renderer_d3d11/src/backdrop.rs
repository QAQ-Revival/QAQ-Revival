//! QAQR: the Gaussian backdrop blur and the hook for application Direct3D code.

use anyhow::{Context, Result};
use gpui::{BackdropFilter, Bounds, ScaledPixels};
use windows::Win32::Graphics::{
    Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
    Direct3D11::{
        D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
        D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC1_ALPHA, D3D11_BLEND_OP_ADD, D3D11_BLEND_SRC1_ALPHA,
        D3D11_BOX, D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_CPU_ACCESS_WRITE,
        D3D11_MAP_WRITE_DISCARD, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC,
        D3D11_VIEWPORT, ID3D11BlendState, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext,
        ID3D11PixelShader, ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView,
        ID3D11Texture2D, ID3D11VertexShader,
    },
    Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
};

/// What a [`gpui::GpuPainter`] receives: the window's device and the area to draw into.
///
/// The render target view is already bound, without a depth buffer.
pub struct GpuFrame {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub target_view: ID3D11RenderTargetView,
    /// The size of the render target, in device pixels.
    pub target_size: [u32; 2],
    /// The element's bounds, in device pixels.
    pub bounds: Bounds<ScaledPixels>,
    /// The part of the bounds that is visible.
    pub clip: Bounds<ScaledPixels>,
}

/// The reduced levels, from half the window's size down to a sixteenth.
const LEVELS: usize = 4;

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Params {
    target_size: [f32; 2],
    source_texel: [f32; 2],
    target_rect: [f32; 4],
    source_rect: [f32; 4],
    source_clamp: [f32; 4],
    shape_rect: [f32; 4],
    shape_radii: [f32; 4],
    direction: [f32; 2],
    sigma: f32,
    saturation: f32,
    opacity: f32,
    pad: [f32; 3],
}

struct Layer {
    texture: ID3D11Texture2D,
    source: Option<ID3D11ShaderResourceView>,
    target: Option<ID3D11RenderTargetView>,
    size: [u32; 2],
}

struct Textures {
    window: [u32; 2],
    copy: Layer,
    levels: Vec<[Layer; 2]>,
}

pub(crate) struct BackdropPipeline {
    vertex: ID3D11VertexShader,
    down: ID3D11PixelShader,
    blur: ID3D11PixelShader,
    composite: ID3D11PixelShader,
    replace: ID3D11BlendState,
    params: ID3D11Buffer,
    textures: Option<Textures>,
}

macro_rules! shader {
    ($name:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".cso")).as_slice()
    };
}

impl BackdropPipeline {
    pub(crate) fn new(device: &ID3D11Device) -> Result<Self> {
        unsafe {
            let pixel_shader = |bytes: &[u8]| -> Result<ID3D11PixelShader> {
                let mut shader = None;
                device.CreatePixelShader(bytes, None, Some(&mut shader))?;
                shader.context("pixel shader missing")
            };
            let mut vertex = None;
            device.CreateVertexShader(shader!("backdrop_vs"), None, Some(&mut vertex))?;

            let mut blend = D3D11_BLEND_DESC::default();
            let target = &mut blend.RenderTarget[0];
            target.BlendEnable = true.into();
            target.BlendOp = D3D11_BLEND_OP_ADD;
            target.BlendOpAlpha = D3D11_BLEND_OP_ADD;
            target.SrcBlend = D3D11_BLEND_SRC1_ALPHA;
            target.DestBlend = D3D11_BLEND_INV_SRC1_ALPHA;
            target.SrcBlendAlpha = D3D11_BLEND_SRC1_ALPHA;
            target.DestBlendAlpha = D3D11_BLEND_INV_SRC1_ALPHA;
            target.RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;
            let mut replace = None;
            device.CreateBlendState(&blend, Some(&mut replace))?;

            let desc = D3D11_BUFFER_DESC {
                ByteWidth: size_of::<Params>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            };
            let mut params = None;
            device.CreateBuffer(&desc, None, Some(&mut params))?;

            Ok(Self {
                vertex: vertex.context("vertex shader missing")?,
                down: pixel_shader(shader!("backdrop_down_ps"))?,
                blur: pixel_shader(shader!("backdrop_blur_ps"))?,
                composite: pixel_shader(shader!("backdrop_composite_ps"))?,
                replace: replace.context("blend state missing")?,
                params: params.context("constant buffer missing")?,
                textures: None,
            })
        }
    }

    /// Blurs `bounds` of `render_target` in place. The caller restores its pipeline state.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        sampler: &Option<ID3D11SamplerState>,
        render_target: &ID3D11Texture2D,
        render_target_view: &ID3D11RenderTargetView,
        window: [u32; 2],
        bounds: Bounds<ScaledPixels>,
        clip: Bounds<ScaledPixels>,
        filter: &BackdropFilter,
    ) -> Result<()> {
        let visible = bounds.intersect(&clip);
        let window_size = [window[0] as f32, window[1] as f32];
        let left = visible.left().as_f32().max(0.);
        let top = visible.top().as_f32().max(0.);
        let right = visible.right().as_f32().min(window_size[0]);
        let bottom = visible.bottom().as_f32().min(window_size[1]);
        let sigma = filter.blur_radius.as_f32();
        if right <= left || bottom <= top || sigma <= 0.05 {
            return Ok(());
        }

        // Halve until the Gaussian spans only a few texels.
        let mut level = 0;
        while level + 1 < LEVELS && sigma / (2 << level) as f32 > 5. {
            level += 1;
        }
        let texel = (2 << level) as f32;

        // Everything within three deviations of the visible part contributes. Aligning the
        // area to the smallest level keeps every level's pixels on the same grid.
        let reach = sigma * 3. + texel * 2.;
        let align = (2 << (LEVELS - 1)) as f32;
        let area = [
            ((left - reach).max(0.) / align).floor() * align,
            ((top - reach).max(0.) / align).floor() * align,
            (((right + reach) / align).ceil() * align).min(window_size[0]),
            (((bottom + reach) / align).ceil() * align).min(window_size[1]),
        ];

        if self.textures.as_ref().is_none_or(|textures| textures.window != window) {
            self.textures = Some(Textures::new(device, window)?);
        }
        let textures = self.textures.as_ref().context("backdrop textures missing")?;

        unsafe {
            context.OMSetRenderTargets(None, None);
            context.CopySubresourceRegion(
                &textures.copy.texture,
                0,
                area[0] as u32,
                area[1] as u32,
                0,
                render_target,
                0,
                Some(&D3D11_BOX {
                    left: area[0] as u32,
                    top: area[1] as u32,
                    front: 0,
                    right: area[2] as u32,
                    bottom: area[3] as u32,
                    back: 1,
                }),
            );
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            context.VSSetShader(&self.vertex, None);
            context.OMSetDepthStencilState(None, 0);
            context.OMSetBlendState(None, None, 0xFFFFFFFF);
            let params = [Some(self.params.clone())];
            context.VSSetConstantBuffers(2, Some(&params));
            context.PSSetConstantBuffers(2, Some(&params));
            context.PSSetSamplers(0, Some(std::slice::from_ref(sampler)));
        }

        let base = Params {
            saturation: filter.saturation,
            opacity: filter.opacity,
            ..Default::default()
        };
        let mut source = &textures.copy;
        let mut source_scale = 1.;
        for index in 0..=level {
            let target = &textures.levels[index][0];
            let scale = (2 << index) as f32;
            self.pass(context, &self.down, source, source_scale, target, scale, area, base)?;
            source = target;
            source_scale = scale;
        }
        let blurred = Params {
            sigma: sigma / texel,
            ..base
        };
        let [first, second] = &textures.levels[level];
        for (from, to, direction) in [(first, second, [1., 0.]), (second, first, [0., 1.])] {
            let params = Params { direction, ..blurred };
            self.pass(context, &self.blur, from, texel, to, texel, area, params)?;
        }

        let params = Params {
            target_size: window_size,
            source_texel: [1. / first.size[0] as f32, 1. / first.size[1] as f32],
            target_rect: [left, top, right - left, bottom - top],
            source_rect: [
                left / texel / first.size[0] as f32,
                top / texel / first.size[1] as f32,
                (right - left) / texel / first.size[0] as f32,
                (bottom - top) / texel / first.size[1] as f32,
            ],
            source_clamp: clamp(area, texel, first.size),
            shape_rect: [
                bounds.origin.x.as_f32(),
                bounds.origin.y.as_f32(),
                bounds.size.width.as_f32(),
                bounds.size.height.as_f32(),
            ],
            shape_radii: [
                filter.corner_radii.top_left.as_f32(),
                filter.corner_radii.top_right.as_f32(),
                filter.corner_radii.bottom_right.as_f32(),
                filter.corner_radii.bottom_left.as_f32(),
            ],
            ..base
        };
        self.write(context, params)?;
        unsafe {
            context.PSSetShaderResources(0, Some(&[None]));
            context.OMSetRenderTargets(Some(&[Some(render_target_view.clone())]), None);
            context.OMSetBlendState(&self.replace, None, 0xFFFFFFFF);
            context.RSSetViewports(Some(&[viewport(window)]));
            context.PSSetShaderResources(0, Some(std::slice::from_ref(&first.source)));
            context.PSSetShader(&self.composite, None);
            context.Draw(4, 0);
            context.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn pass(
        &self,
        context: &ID3D11DeviceContext,
        shader: &ID3D11PixelShader,
        source: &Layer,
        source_scale: f32,
        target: &Layer,
        target_scale: f32,
        area: [f32; 4],
        params: Params,
    ) -> Result<()> {
        let size = [source.size[0] as f32 * source_scale, source.size[1] as f32 * source_scale];
        self.write(
            context,
            Params {
                target_size: [target.size[0] as f32, target.size[1] as f32],
                source_texel: [1. / source.size[0] as f32, 1. / source.size[1] as f32],
                target_rect: [
                    area[0] / target_scale,
                    area[1] / target_scale,
                    (area[2] - area[0]) / target_scale,
                    (area[3] - area[1]) / target_scale,
                ],
                source_rect: [
                    area[0] / size[0],
                    area[1] / size[1],
                    (area[2] - area[0]) / size[0],
                    (area[3] - area[1]) / size[1],
                ],
                source_clamp: clamp(area, source_scale, source.size),
                ..params
            },
        )?;
        unsafe {
            context.PSSetShaderResources(0, Some(&[None]));
            context.OMSetRenderTargets(Some(std::slice::from_ref(&target.target)), None);
            context.RSSetViewports(Some(&[viewport(target.size)]));
            context.PSSetShaderResources(0, Some(std::slice::from_ref(&source.source)));
            context.PSSetShader(shader, None);
            context.Draw(4, 0);
        }
        Ok(())
    }

    fn write(&self, context: &ID3D11DeviceContext, params: Params) -> Result<()> {
        unsafe {
            let mut mapped = Default::default();
            context.Map(&self.params, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapped))?;
            mapped.pData.cast::<Params>().write_unaligned(params);
            context.Unmap(&self.params, 0);
        }
        Ok(())
    }
}

/// The texel centers inside `area` of a texture reduced by `scale`.
fn clamp(area: [f32; 4], scale: f32, size: [u32; 2]) -> [f32; 4] {
    let [width, height] = [size[0] as f32, size[1] as f32];
    [
        (area[0] / scale + 0.5) / width,
        (area[1] / scale + 0.5) / height,
        (area[2] / scale - 0.5) / width,
        (area[3] / scale - 0.5) / height,
    ]
}

fn viewport(size: [u32; 2]) -> D3D11_VIEWPORT {
    D3D11_VIEWPORT {
        TopLeftX: 0.,
        TopLeftY: 0.,
        Width: size[0] as f32,
        Height: size[1] as f32,
        MinDepth: 0.,
        MaxDepth: 1.,
    }
}

impl Textures {
    fn new(device: &ID3D11Device, window: [u32; 2]) -> Result<Self> {
        let copy = Layer::new(device, window)?;
        let mut levels = Vec::with_capacity(LEVELS);
        for index in 0..LEVELS {
            let size = window.map(|length| length.div_ceil(2 << index).max(1));
            levels.push([Layer::new(device, size)?, Layer::new(device, size)?]);
        }
        Ok(Self { window, copy, levels })
    }
}

impl Layer {
    fn new(device: &ID3D11Device, size: [u32; 2]) -> Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size[0],
            Height: size[1],
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        unsafe {
            let mut texture = None;
            device.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture = texture.context("backdrop texture missing")?;
            let mut source = None;
            device.CreateShaderResourceView(&texture, None, Some(&mut source))?;
            let mut target = None;
            device.CreateRenderTargetView(&texture, None, Some(&mut target))?;
            Ok(Self { texture, source, target, size })
        }
    }
}
