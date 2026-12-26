//! The Direct3D side: what a device needs to draw models, and the models it holds.

use std::{collections::BTreeMap, sync::Arc};

use anyhow::{Context as _, Result};
use qaqr_core::api::graphics::{Mesh, Part, Scene, Texture, preview_3d::scene::Surface};
use windows::{
    Win32::Graphics::{
        Direct3D::{D3D11_SRV_DIMENSION_TEXTURE2DMS, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP},
        Direct3D11::*,
        Dxgi::Common::*,
    },
    core::s,
};

use super::{Camera, HiddenParts, MeshOptions};
use crate::gpu::shader;

const SAMPLES: u32 = 4;
const COLOR: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const DEPTH: DXGI_FORMAT = DXGI_FORMAT_D32_FLOAT;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Frame {
    orbit: [f32; 4],
    center: [f32; 3],
    radius: f32,
    scale: [f32; 2],
    pan: [f32; 2],
    distance: f32,
    grid_height: f32,
    grid_cell: f32,
    grid_reach: f32,
    line_color: [f32; 4],
    grid_color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Draw {
    mask_channel: [f32; 4],
    flags: u32,
    opacity: f32,
    unused: [f32; 2],
}

/// Where the finished picture goes in the window, in pixels.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Placed {
    pub rect: [f32; 4],
    pub visible: [f32; 4],
    pub target: [f32; 2],
    pub corner: f32,
    pub shown: f32,
}

mod flag {
    pub const DIFFUSE: u32 = 1;
    pub const NORMAL: u32 = 2;
    pub const CUTOUT: u32 = 4;
    pub const MASK: u32 = 8;
    pub const INVERTED: u32 = 16;
    pub const LINES: u32 = 32;
    pub const SKIN: u32 = 64;
    pub const HAIR: u32 = 128;
    pub const FACE: u32 = 256;
}

/// Calls a method that hands out an interface through its last argument.
fn made<T>(make: impl FnOnce(Option<*mut Option<T>>) -> windows::core::Result<()>) -> Result<T> {
    let mut result = None;
    make(Some(&mut result))?;
    result.context("Direct3D returned nothing")
}

fn buffer<T>(device: &ID3D11Device, data: &[T], bind: D3D11_BIND_FLAG) -> Result<ID3D11Buffer> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: u32::try_from(size_of_val(data))?,
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: bind.0 as u32,
        ..Default::default()
    };
    let initial = D3D11_SUBRESOURCE_DATA { pSysMem: data.as_ptr().cast(), ..Default::default() };
    made(|result| unsafe { device.CreateBuffer(&desc, Some(&initial), result) })
}

fn update<T>(context: &ID3D11DeviceContext, buffer: &ID3D11Buffer, data: &[T]) {
    unsafe { context.UpdateSubresource(buffer, 0, None, data.as_ptr().cast(), 0, 0) };
}

/// Everything that does not depend on a model.
pub(super) struct Pipeline {
    pub device: ID3D11Device,
    layout: ID3D11InputLayout,
    mesh: (ID3D11VertexShader, ID3D11PixelShader),
    grid: (ID3D11VertexShader, ID3D11PixelShader),
    finish: (ID3D11VertexShader, ID3D11PixelShader),
    place: (ID3D11VertexShader, ID3D11PixelShader),
    frame: ID3D11Buffer,
    draw: ID3D11Buffer,
    placed: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    write_depth: ID3D11DepthStencilState,
    read_depth: ID3D11DepthStencilState,
    solid: ID3D11RasterizerState,
    wire: ID3D11RasterizerState,
}

impl Pipeline {
    pub fn new(device: &ID3D11Device) -> Result<Self> {
        let vertex = |code: &[u8]| -> Result<ID3D11VertexShader> {
            made(|result| unsafe { device.CreateVertexShader(code, None, result) })
        };
        let pixel = |code: &[u8]| -> Result<ID3D11PixelShader> {
            made(|result| unsafe { device.CreatePixelShader(code, None, result) })
        };
        let element = |name, slot, format| D3D11_INPUT_ELEMENT_DESC {
            SemanticName: name,
            Format: format,
            InputSlot: slot,
            InputSlotClass: D3D11_INPUT_PER_VERTEX_DATA,
            ..Default::default()
        };
        let elements = [
            element(s!("POSITION"), 0, DXGI_FORMAT_R32G32B32_FLOAT),
            element(s!("NORMAL"), 1, DXGI_FORMAT_R32G32B32_FLOAT),
            element(s!("TEXCOORD"), 2, DXGI_FORMAT_R32G32_FLOAT),
        ];
        let layout = made(|result| unsafe { device.CreateInputLayout(&elements, shader!("mesh_vs"), result) })?;

        let mut blend = D3D11_BLEND_DESC::default();
        let target = &mut blend.RenderTarget[0];
        target.BlendEnable = true.into();
        (target.SrcBlend, target.DestBlend, target.BlendOp) =
            (D3D11_BLEND_ONE, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_OP_ADD);
        (target.SrcBlendAlpha, target.DestBlendAlpha, target.BlendOpAlpha) =
            (D3D11_BLEND_ONE, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_OP_ADD);
        target.RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8;

        let depth = |write| {
            let desc = D3D11_DEPTH_STENCIL_DESC {
                DepthEnable: true.into(),
                DepthWriteMask: write,
                DepthFunc: D3D11_COMPARISON_LESS_EQUAL,
                ..Default::default()
            };
            made(|result| unsafe { device.CreateDepthStencilState(&desc, result) })
        };
        let rasterizer = |fill| {
            let desc = D3D11_RASTERIZER_DESC {
                FillMode: fill,
                CullMode: D3D11_CULL_NONE,
                DepthClipEnable: true.into(),
                MultisampleEnable: true.into(),
                ..Default::default()
            };
            made(|result| unsafe { device.CreateRasterizerState(&desc, result) })
        };
        let sampler = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_WRAP,
            AddressV: D3D11_TEXTURE_ADDRESS_WRAP,
            AddressW: D3D11_TEXTURE_ADDRESS_WRAP,
            MaxLOD: D3D11_FLOAT32_MAX,
            ..Default::default()
        };
        Ok(Self {
            layout,
            mesh: (vertex(shader!("mesh_vs"))?, pixel(shader!("mesh_ps"))?),
            grid: (vertex(shader!("grid_vs"))?, pixel(shader!("grid_ps"))?),
            finish: (vertex(shader!("finish_vs"))?, pixel(shader!("finish_ps"))?),
            place: (vertex(shader!("place_vs"))?, pixel(shader!("place_ps"))?),
            frame: buffer(device, &[Frame::default()], D3D11_BIND_CONSTANT_BUFFER)?,
            draw: buffer(device, &[Draw::default()], D3D11_BIND_CONSTANT_BUFFER)?,
            placed: buffer(device, &[Placed::default()], D3D11_BIND_CONSTANT_BUFFER)?,
            sampler: made(|result| unsafe { device.CreateSamplerState(&sampler, result) })?,
            blend: made(|result| unsafe { device.CreateBlendState(&blend, result) })?,
            write_depth: depth(D3D11_DEPTH_WRITE_MASK_ALL)?,
            read_depth: depth(D3D11_DEPTH_WRITE_MASK_ZERO)?,
            solid: rasterizer(D3D11_FILL_SOLID)?,
            wire: rasterizer(D3D11_FILL_WIREFRAME)?,
            device: device.clone(),
        })
    }

    /// Draws a model into `target`, on nothing.
    pub fn draw(
        &self,
        context: &ID3D11DeviceContext,
        model: &GpuModel,
        scene: &Scene,
        camera: &Camera,
        options: &MeshOptions,
        target: &Target,
    ) {
        let [width, height] = target.size;
        let (scale, distance) = camera.scale(width as f32 / height as f32);
        let (yaw, pitch) = (camera.view.yaw.sin_cos(), camera.view.pitch.sin_cos());
        let radius = camera.view.radius;
        // About twelve cells across the model, of a round size.
        let cell = 10f32.powf((radius / 5.).log10().round());
        let floor = scene.parts().map(|part| part.bounds.min[2]).fold(f32::INFINITY, f32::min);
        let frame = Frame {
            orbit: [yaw.1, yaw.0, pitch.1, pitch.0],
            center: camera.view.center,
            radius,
            scale,
            pan: camera.pan,
            distance,
            grid_height: if floor.is_finite() { floor } else { 0. },
            grid_cell: cell,
            grid_reach: radius * 2.2,
            line_color: options.line_color,
            grid_color: options.grid.unwrap_or_default(),
        };
        update(context, &self.frame, &[frame]);
        let constants = [Some(self.frame.clone()), Some(self.draw.clone())];
        unsafe {
            context.PSSetShaderResources(0, Some(&[const { None }; 4]));
            context.OMSetRenderTargets(Some(&[Some(target.color_view.clone())]), Some(&target.depth_view));
            context.ClearRenderTargetView(&target.color_view, &[0.; 4]);
            context.ClearDepthStencilView(&target.depth_view, D3D11_CLEAR_DEPTH.0, 1., 0);
            context.RSSetViewports(Some(&[viewport(target.size)]));
            context.GSSetShader(None, None);
            context.VSSetConstantBuffers(0, Some(&constants));
            context.PSSetConstantBuffers(0, Some(&constants));
            context.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            context.VSSetShader(&self.mesh.0, None);
            context.PSSetShader(&self.mesh.1, None);
            context.IASetInputLayout(&self.layout);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.RSSetState(if options.wire { &self.wire } else { &self.solid });
            context.OMSetDepthStencilState(&self.write_depth, 0);
            context.OMSetBlendState(None, None, u32::MAX);
        }
        let shown = |mesh: usize, part: usize| !options.hidden.contains(&(mesh, part));
        let mut transparent = Vec::new();
        for (index, mesh) in scene.meshes.iter().enumerate() {
            model.bind(context, index);
            for (number, part) in mesh.parts.iter().enumerate().filter(|(number, _)| shown(index, *number)) {
                if !options.wire && part.is_transparent() {
                    transparent.push((depth_of(part, camera), index, number));
                } else {
                    self.draw_part(context, model, part, options);
                }
            }
        }
        unsafe {
            if options.grid.is_some() {
                context.RSSetState(&self.solid);
                context.VSSetShader(&self.grid.0, None);
                context.PSSetShader(&self.grid.1, None);
                context.IASetInputLayout(None);
                context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
                context.OMSetDepthStencilState(&self.read_depth, 0);
                context.OMSetBlendState(&self.blend, None, u32::MAX);
                context.Draw(4, 0);
            }
            if !transparent.is_empty() {
                context.VSSetShader(&self.mesh.0, None);
                context.PSSetShader(&self.mesh.1, None);
                context.IASetInputLayout(&self.layout);
                context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                context.OMSetDepthStencilState(&self.read_depth, 0);
                context.OMSetBlendState(&self.blend, None, u32::MAX);
            }
        }
        transparent.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, mesh, part) in transparent {
            model.bind(context, mesh);
            self.draw_part(context, model, &scene.meshes[mesh].parts[part], options);
        }
        unsafe {
            context.PSSetShaderResources(0, Some(&[const { None }; 4]));
            context.OMSetRenderTargets(None, None);
            if options.wire || !options.materials {
                context.ResolveSubresource(&target.resolved, 0, &target.color, 0, COLOR);
            } else {
                context.OMSetRenderTargets(Some(&[Some(target.output.clone())]), None);
                context.OMSetDepthStencilState(None, 0);
                context.OMSetBlendState(None, None, u32::MAX);
                context.VSSetShader(&self.finish.0, None);
                context.PSSetShader(&self.finish.1, None);
                context.IASetInputLayout(None);
                context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
                context.PSSetShaderResources(0, Some(&target.samples));
                context.Draw(4, 0);
                context.PSSetShaderResources(0, Some(&[None, None]));
                context.OMSetRenderTargets(None, None);
            }
        }
    }

    fn draw_part(&self, context: &ID3D11DeviceContext, model: &GpuModel, part: &Part, options: &MeshOptions) {
        let textured = options.materials && !options.wire;
        let map = |index: Option<usize>, on: bool| {
            index.filter(|_| on && textured).and_then(|index| model.textures.get(index)?.clone())
        };
        let maps = [map(part.diffuse, true), map(part.normal, options.normals), map(part.cutout, true), map(part.mask, true)];
        let mut flags = if options.wire { flag::LINES } else { 0 };
        for (map, flag) in maps.iter().zip([flag::DIFFUSE, flag::NORMAL, flag::CUTOUT, flag::MASK]) {
            if map.is_some() {
                flags |= flag;
            }
        }
        if textured {
            flags |= match part.surface {
                Surface::Face => flag::FACE,
                Surface::Hair => flag::HAIR,
                Surface::Skin => flag::SKIN,
                Surface::Standard => 0,
            };
        }
        if part.mask_inverted {
            flags |= flag::INVERTED;
        }
        let mut mask_channel = [0.; 4];
        mask_channel[part.mask_channel.min(3) as usize] = 1.;
        update(context, &self.draw, &[Draw { mask_channel, flags, opacity: part.opacity, unused: [0.; 2] }]);
        unsafe {
            context.PSSetShaderResources(0, Some(&maps));
            context.DrawIndexed(part.count, part.offset, 0);
        }
    }

    /// Puts the finished picture onto the window.
    pub fn place(
        &self,
        context: &ID3D11DeviceContext,
        window: &ID3D11RenderTargetView,
        window_size: [u32; 2],
        target: &Target,
        placed: Placed,
    ) {
        update(context, &self.placed, &[placed]);
        let constants = [Some(self.placed.clone())];
        unsafe {
            context.OMSetRenderTargets(Some(&[Some(window.clone())]), None);
            context.RSSetViewports(Some(&[viewport(window_size)]));
            context.RSSetState(&self.solid);
            context.VSSetConstantBuffers(2, Some(&constants));
            context.PSSetConstantBuffers(2, Some(&constants));
            context.VSSetShader(&self.place.0, None);
            context.PSSetShader(&self.place.1, None);
            context.IASetInputLayout(None);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            context.OMSetDepthStencilState(None, 0);
            context.OMSetBlendState(&self.blend, None, u32::MAX);
            context.PSSetShaderResources(0, Some(&[Some(target.resolved_view.clone())]));
            context.Draw(4, 0);
            context.PSSetShaderResources(0, Some(&[None]));
        }
    }
}

/// How near a part is, for drawing transparent ones from the back.
fn depth_of(part: &Part, camera: &Camera) -> f32 {
    let middle = [0, 1, 2].map(|axis| part.bounds.min[axis] + part.bounds.max[axis]);
    let ((yaw_sin, yaw_cos), (pitch_sin, pitch_cos)) = (camera.view.yaw.sin_cos(), camera.view.pitch.sin_cos());
    (middle[0] * yaw_sin - middle[1] * yaw_cos) * pitch_cos + middle[2] * pitch_sin
}

fn viewport(size: [u32; 2]) -> D3D11_VIEWPORT {
    D3D11_VIEWPORT { Width: size[0] as f32, Height: size[1] as f32, MaxDepth: 1., ..Default::default() }
}

/// Where a model is drawn before it goes to the window.
pub(super) struct Target {
    pub size: [u32; 2],
    color: ID3D11Texture2D,
    color_view: ID3D11RenderTargetView,
    depth_view: ID3D11DepthStencilView,
    samples: [Option<ID3D11ShaderResourceView>; 2],
    output: ID3D11RenderTargetView,
    pub resolved: ID3D11Texture2D,
    resolved_view: ID3D11ShaderResourceView,
}

impl Target {
    pub fn new(device: &ID3D11Device, size: [u32; 2]) -> Result<Self> {
        let texture = |format, samples, bind: D3D11_BIND_FLAG| -> Result<ID3D11Texture2D> {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: size[0],
                Height: size[1],
                MipLevels: 1,
                ArraySize: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: samples, Quality: 0 },
                BindFlags: bind.0 as u32,
                ..Default::default()
            };
            made(|result| unsafe { device.CreateTexture2D(&desc, None, result) })
        };
        let readable = |bind: D3D11_BIND_FLAG| D3D11_BIND_FLAG(bind.0 | D3D11_BIND_SHADER_RESOURCE.0);
        let color = texture(COLOR, SAMPLES, readable(D3D11_BIND_RENDER_TARGET))?;
        let depth = texture(DXGI_FORMAT_R32_TYPELESS, SAMPLES, readable(D3D11_BIND_DEPTH_STENCIL))?;
        let resolved = texture(COLOR, 1, readable(D3D11_BIND_RENDER_TARGET))?;
        let depth_target = D3D11_DEPTH_STENCIL_VIEW_DESC {
            Format: DEPTH,
            ViewDimension: D3D11_DSV_DIMENSION_TEXTURE2DMS,
            ..Default::default()
        };
        let depth_samples = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R32_FLOAT,
            ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2DMS,
            ..Default::default()
        };
        Ok(Self {
            size,
            output: made(|result| unsafe { device.CreateRenderTargetView(&resolved, None, result) })?,
            samples: [
                Some(made(|result| unsafe { device.CreateShaderResourceView(&color, None, result) })?),
                Some(made(|result| unsafe { device.CreateShaderResourceView(&depth, Some(&depth_samples), result) })?),
            ],
            color_view: made(|result| unsafe { device.CreateRenderTargetView(&color, None, result) })?,
            depth_view: made(|result| unsafe { device.CreateDepthStencilView(&depth, Some(&depth_target), result) })?,
            resolved_view: made(|result| unsafe { device.CreateShaderResourceView(&resolved, None, result) })?,
            color,
            resolved,
        })
    }
}

struct GpuMesh {
    /// Positions, normals and texture coordinates.
    vertices: [Option<ID3D11Buffer>; 3],
    indices: ID3D11Buffer,
    /// The buffers hold the mesh as it was read, not a deformed one.
    original: bool,
}

/// A model on a device.
pub(super) struct GpuModel {
    pub device: ID3D11Device,
    meshes: Vec<GpuMesh>,
    textures: Vec<Option<ID3D11ShaderResourceView>>,
    /// Which parts and shapes the vertices were computed for.
    pose: Option<(HiddenParts, Arc<BTreeMap<String, f32>>)>,
}

impl GpuModel {
    /// May run on any thread. A texture the device refuses is left out.
    pub fn new(device: &ID3D11Device, scene: &Scene) -> Result<Self> {
        let mesh = |mesh: &Mesh| -> Result<GpuMesh> {
            let missing: Vec<[f32; 2]>;
            let uvs = match &mesh.uvs {
                Some(uvs) => uvs,
                None => {
                    missing = vec![[0.; 2]; mesh.positions.len()];
                    &missing
                }
            };
            let vertices = [
                Some(buffer(device, &mesh.positions, D3D11_BIND_VERTEX_BUFFER)?),
                Some(buffer(device, &mesh.normals, D3D11_BIND_VERTEX_BUFFER)?),
                Some(buffer(device, uvs, D3D11_BIND_VERTEX_BUFFER)?),
            ];
            Ok(GpuMesh { vertices, indices: buffer(device, &mesh.indices, D3D11_BIND_INDEX_BUFFER)?, original: true })
        };
        let textures = scene.textures.iter().map(|texture| {
            upload(device, texture).inspect_err(|error| log::warn!("texture {}: {error:#}", texture.name)).ok()
        });
        Ok(Self {
            device: device.clone(),
            meshes: scene.meshes.iter().map(mesh).collect::<Result<_>>()?,
            textures: textures.collect(),
            pose: None,
        })
    }

    /// The textures the device refused.
    pub fn failed_textures(&self) -> Vec<usize> {
        let failed = self.textures.iter().enumerate().filter(|(_, texture)| texture.is_none());
        failed.map(|(index, _)| index).collect()
    }

    /// Moves the vertices to where the shapes put them, with normals of the parts that are shown.
    pub fn pose(&mut self, context: &ID3D11DeviceContext, scene: &Scene, options: &MeshOptions) {
        let same = self.pose.as_ref().is_some_and(|(hidden, weights)| {
            *hidden == options.hidden && (Arc::ptr_eq(weights, &options.weights) || *weights == options.weights)
        });
        if same {
            return;
        }
        self.pose = Some((options.hidden.clone(), options.weights.clone()));
        let computed;
        let fitted = if let Some(pose) = &options.fitted {
            &*pose.points
        } else {
            computed = scene.fitted_positions(&options.weights);
            &computed
        };
        for (index, (mesh, buffers)) in scene.meshes.iter().zip(&mut self.meshes).enumerate() {
            let shown = |part: usize| !options.hidden.contains(&(index, part));
            if !(0..mesh.parts.len()).any(shown) { continue; }
            let points = fitted.get(index).and_then(Option::as_ref);
            let positions = match points {
                Some(p) => std::borrow::Cow::Borrowed(p.as_slice()),
                None => mesh.deformed(&options.weights),
            };
            let original = points.is_none() && matches!(positions, std::borrow::Cow::Borrowed(_))
                && (0..mesh.parts.len()).all(shown);
            if original && buffers.original {
                continue;
            }
            let [Some(place), Some(facing), _] = &buffers.vertices else { continue };
            update(context, place, &positions);
            if original {
                update(context, facing, &mesh.normals);
            } else {
                update(context, facing, &mesh.surface_normals(&positions, shown));
            }
            buffers.original = original;
        }
    }

    fn bind(&self, context: &ID3D11DeviceContext, mesh: usize) {
        let Some(mesh) = self.meshes.get(mesh) else { return };
        let strides = [12, 12, 8];
        let offsets = [0; 3];
        unsafe {
            context.IASetVertexBuffers(
                0,
                3,
                Some(mesh.vertices.as_ptr()),
                Some(strides.as_ptr()),
                Some(offsets.as_ptr()),
            );
            context.IASetIndexBuffer(&mesh.indices, DXGI_FORMAT_R32_UINT, 0);
        }
    }
}

fn upload(device: &ID3D11Device, texture: &Texture) -> Result<ID3D11ShaderResourceView> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: texture.width,
        Height: texture.height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT(texture.format as i32),
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_IMMUTABLE,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        ..Default::default()
    };
    // Compressed formats have a row for every four lines.
    let compressed = (DXGI_FORMAT_BC1_TYPELESS.0..=DXGI_FORMAT_BC5_SNORM.0).contains(&desc.Format.0)
        || (DXGI_FORMAT_BC6H_TYPELESS.0..=DXGI_FORMAT_BC7_UNORM_SRGB.0).contains(&desc.Format.0);
    let rows = if compressed { texture.height.div_ceil(4) } else { texture.height } as usize;
    anyhow::ensure!(texture.data.len() >= rows * texture.row_pitch as usize, "the data ends early");
    let initial = D3D11_SUBRESOURCE_DATA {
        pSysMem: texture.data.as_ptr().cast(),
        SysMemPitch: texture.row_pitch,
        ..Default::default()
    };
    let resource = made(|result| unsafe { device.CreateTexture2D(&desc, Some(&initial), result) })?;
    made(|result| unsafe { device.CreateShaderResourceView(&resource, None, result) })
}
