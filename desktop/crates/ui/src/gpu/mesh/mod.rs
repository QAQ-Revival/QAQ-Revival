//! Models: triangles with materials, drawn by Direct3D at their place in a page.
//!
//! ```ignore
//! let model = MeshModel::new(scene);                          // keep it in the view
//! let camera = Camera::new(View::of(scene.parts()).unwrap()); // change it on drags
//! div().size_full().child(mesh_view("model", &model, camera, options))
//! ```
//!
//! The background stays transparent. A model goes to the graphics card when it is first drawn, and
//! again when Windows replaced the device.

mod camera;
mod renderer;

use std::{
    any::Any,
    cell::RefCell,
    collections::{BTreeMap, HashSet},
    mem,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use anyhow::{Context as _, Result};
use gpui_kit::{
    App, ElementId, GpuPainter, IntoElement, ParentElement, Pixels, RenderOnce, Styled, Window, canvas, div, px,
};
use gpui_renderer_d3d11::GpuFrame;
use image::RgbaImage;
use parking_lot::Mutex;
use qaqr_core::api::graphics::Scene;
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0},
            Direct3D11::*,
            Dxgi::Common::DXGI_SAMPLE_DESC,
        },
    },
    core::Interface,
};

pub use camera::{Camera, Projection, place};
use renderer::{GpuModel, Pipeline, Placed, Target};

/// Parts that are not drawn, by the number of their mesh and their own.
pub type HiddenParts = Arc<HashSet<(usize, usize)>>;

/// Fitting is more expensive than ordinary blend shapes. The editor prepares these on a worker
/// and keeps the last completed pose on screen while another slider event is being handled.
#[derive(Clone, Debug)]
pub struct FittedPose {
    pub weights: Arc<BTreeMap<String, f32>>,
    points: Arc<Vec<Option<Arc<Vec<[f32; 3]>>>>>,
}

impl FittedPose {
    pub fn new(scene: &Scene, weights: BTreeMap<String, f32>) -> Self {
        let points = Arc::new(scene.fitted_positions(&weights));
        Self { weights: Arc::new(weights), points }
    }
}

impl PartialEq for FittedPose {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.points, &other.points)
    }
}

/// How a model is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshOptions {
    pub hidden: HiddenParts,
    /// The weights of shapes, -1 to 1, by their ids.
    pub weights: Arc<BTreeMap<String, f32>>,
    pub fitted: Option<FittedPose>,
    /// Lines instead of surfaces.
    pub wire: bool,
    /// Textures; without them everything is of one light colour.
    pub materials: bool,
    pub normals: bool,
    /// The colour of the lines, premultiplied.
    pub line_color: [f32; 4],
    /// The colour of a grid on the ground.
    pub grid: Option<[f32; 4]>,
}

impl Default for MeshOptions {
    fn default() -> Self {
        Self {
            hidden: HiddenParts::default(),
            weights: Arc::default(),
            fitted: None,
            wire: false,
            materials: true,
            normals: true,
            line_color: [0.62, 0.89, 1., 1.],
            grid: None,
        }
    }
}

#[derive(Default)]
enum Upload {
    #[default]
    Needed,
    Running,
    Ready(GpuModel),
    Failed(String),
}

struct Shared {
    id: u64,
    scene: Arc<Scene>,
    upload: Arc<Mutex<Upload>>,
}

/// A decoded model and its copy on the graphics card, which goes when the last clone does.
#[derive(Clone)]
pub struct MeshModel(Rc<Shared>);

impl MeshModel {
    pub fn new(scene: Arc<Scene>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(Rc::new(Shared { id: NEXT.fetch_add(1, Ordering::Relaxed), scene, upload: Arc::default() }))
    }

    pub fn scene(&self) -> &Arc<Scene> {
        &self.0.scene
    }

    /// True once it is on the graphics card. Nothing is seen before.
    pub fn is_ready(&self) -> bool {
        matches!(*self.0.upload.lock(), Upload::Ready(_))
    }

    /// Why it cannot be drawn.
    pub fn error(&self) -> Option<String> {
        match &*self.0.upload.lock() {
            Upload::Failed(error) => Some(error.clone()),
            _ => None,
        }
    }

    /// Positions in [`Scene::textures`] of those the graphics card refused.
    pub fn failed_textures(&self) -> Vec<usize> {
        match &*self.0.upload.lock() {
            Upload::Ready(model) => model.failed_textures(),
            _ => Vec::new(),
        }
    }

    /// Tries once more after an error.
    pub fn retry(&self) {
        let mut upload = self.0.upload.lock();
        if matches!(*upload, Upload::Failed(_)) {
            *upload = Upload::Needed;
        }
    }

    fn is_waiting(&self) -> bool {
        matches!(*self.0.upload.lock(), Upload::Needed | Upload::Running)
    }

    /// Copies the model to the device on a thread of its own.
    fn start_upload(&self, upload: &mut Upload, device: &ID3D11Device) {
        let (scene, slot, device) = (self.0.scene.clone(), self.0.upload.clone(), device.clone());
        *upload = Upload::Running;
        qaqr_core::task::detach("model upload", move || {
            let result = GpuModel::new(&device, &scene);
            *slot.lock() = match result {
                Ok(model) => Upload::Ready(model),
                Err(error) => Upload::Failed(format!("{error:#}")),
            };
        });
    }
}

/// What a place on the page keeps between frames: the finished picture, drawn again only when
/// something about it changed.
#[derive(Default)]
struct Kept {
    target: Option<(ID3D11Device, Target)>,
    drawn: Option<(u64, Camera, MeshOptions)>,
}

thread_local! {
    static PIPELINE: RefCell<Option<Rc<Pipeline>>> = const { RefCell::new(None) };
}

fn pipeline(device: &ID3D11Device) -> Result<Rc<Pipeline>> {
    PIPELINE.with_borrow_mut(|slot| {
        if let Some(pipeline) = slot.as_ref().filter(|pipeline| same(&pipeline.device, device)) {
            return Ok(pipeline.clone());
        }
        Ok(slot.insert(Rc::new(Pipeline::new(device)?)).clone())
    })
}

fn same(a: &ID3D11Device, b: &ID3D11Device) -> bool {
    a.as_raw() == b.as_raw()
}

struct Painter {
    model: MeshModel,
    camera: Camera,
    options: MeshOptions,
    corner: f32,
    kept: Rc<RefCell<Kept>>,
}

impl std::fmt::Debug for Painter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "model {}", self.model.0.id)
    }
}

impl GpuPainter for Painter {
    fn paint(&self, frame: &dyn Any) {
        let Some(frame) = frame.downcast_ref::<GpuFrame>() else { return };
        if let Err(error) = self.draw(frame) {
            log::error!("model: {error:#}");
            // A lost device is replaced; the next frame uploads the model again.
            if unsafe { frame.device.GetDeviceRemovedReason() }.is_ok() {
                *self.model.0.upload.lock() = Upload::Failed(format!("{error:#}"));
            }
        }
    }
}

impl Painter {
    fn draw(&self, frame: &GpuFrame) -> Result<()> {
        let bounds = frame.bounds;
        let size = [bounds.size.width, bounds.size.height].map(|side| side.as_f32().round().max(0.) as u32);
        let visible = [frame.clip.left(), frame.clip.top(), frame.clip.right(), frame.clip.bottom()].map(|at| at.as_f32());
        if size.contains(&0) || visible[2] <= visible[0] || visible[3] <= visible[1] {
            return Ok(());
        }
        let mut upload = self.model.0.upload.lock();
        match &mut *upload {
            Upload::Ready(model) if same(&model.device, &frame.device) => {}
            Upload::Needed | Upload::Ready(_) => return Ok(self.model.start_upload(&mut upload, &frame.device)),
            Upload::Running | Upload::Failed(_) => return Ok(()),
        }
        let Upload::Ready(model) = &mut *upload else { return Ok(()) };
        let pipeline = pipeline(&frame.device)?;
        let mut kept = self.kept.borrow_mut();
        let kept = &mut *kept;
        let fits = |(device, target): &(ID3D11Device, Target)| same(device, &frame.device) && target.size == size;
        if !kept.target.as_ref().is_some_and(fits) {
            *kept = Kept { target: Some((frame.device.clone(), Target::new(&frame.device, size)?)), drawn: None };
        }
        let (_, target) = kept.target.as_ref().context("nothing to draw into")?;
        let wanted = (self.model.0.id, self.camera, &self.options);
        if kept.drawn.as_ref().is_none_or(|(id, camera, options)| (*id, *camera, options) != wanted) {
            model.pose(&frame.context, &self.model.0.scene, &self.options);
            pipeline.draw(&frame.context, model, &self.model.0.scene, &self.camera, &self.options, target);
            kept.drawn = Some((self.model.0.id, self.camera, self.options.clone()));
        }
        let placed = Placed {
            rect: [bounds.left().as_f32(), bounds.top().as_f32(), size[0] as f32, size[1] as f32],
            visible,
            target: frame.target_size.map(|side| side as f32),
            corner: self.corner,
            shown: 1.,
        };
        pipeline.place(&frame.context, &frame.target_view, frame.target_size, target, placed);
        Ok(())
    }
}

/// A model that fills the element it is put into.
#[derive(IntoElement)]
pub struct MeshView {
    id: ElementId,
    model: MeshModel,
    camera: Camera,
    options: MeshOptions,
    corner: Pixels,
}

pub fn mesh_view(id: impl Into<ElementId>, model: &MeshModel, camera: Camera, options: MeshOptions) -> MeshView {
    MeshView { id: id.into(), model: model.clone(), camera, options, corner: px(0.) }
}

impl MeshView {
    pub fn rounded(mut self, radius: Pixels) -> Self {
        self.corner = radius;
        self
    }
}

impl RenderOnce for MeshView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let kept = window.use_keyed_state(self.id, cx, |_, _| Rc::<RefCell<Kept>>::default()).read(cx).clone();
        let (model, camera, options, corner) = (self.model, self.camera, self.options, self.corner);
        div().size_full().child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    if model.is_waiting() {
                        window.request_animation_frame();
                    }
                    let corner = f32::from(corner) * window.scale_factor();
                    window.paint_gpu(bounds, Rc::new(Painter { model, camera, options, corner, kept }));
                },
            )
            .size_full(),
        )
    }
}

fn device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut last = None;
    for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let (mut device, mut context) = (None, None);
        let created = unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_FLAG(0),
                Some(&[D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        };
        match created {
            Ok(()) => return Ok((device.context("no device")?, context.context("no context")?)),
            Err(error) => last = Some(error),
        }
    }
    Err(last.context("no device")?.into())
}

/// Draws pictures of models without a window. Make one on a worker and use it for all of them.
pub struct MeshPictures {
    pipeline: Pipeline,
    context: ID3D11DeviceContext,
    target: Target,
}

impl MeshPictures {
    pub fn new(width: u32, height: u32) -> Result<Self> {
        let (device, context) = device()?;
        Ok(Self { pipeline: Pipeline::new(&device)?, target: Target::new(&device, [width, height])?, context })
    }

    /// A picture with a transparent background.
    pub fn draw(&self, scene: &Scene, camera: &Camera, options: &MeshOptions) -> Result<RgbaImage> {
        let device = &self.pipeline.device;
        let mut model = GpuModel::new(device, scene)?;
        model.pose(&self.context, scene, options);
        self.pipeline.draw(&self.context, &model, scene, camera, options, &self.target);
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { self.target.resolved.GetDesc(&mut desc) };
        desc.SampleDesc = DXGI_SAMPLE_DESC { Count: 1, Quality: 0 };
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut copy = None;
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut copy)) }?;
        let copy = copy.context("no texture")?;
        let mut image = RgbaImage::new(desc.Width, desc.Height);
        let line = desc.Width as usize * 4;
        unsafe {
            self.context.CopyResource(&copy, &self.target.resolved);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            for (row, pixels) in image.chunks_exact_mut(line).enumerate() {
                let source = mapped.pData.cast::<u8>().add(row * mapped.RowPitch as usize);
                pixels.copy_from_slice(std::slice::from_raw_parts(source, line));
            }
            self.context.Unmap(&copy, 0);
        }
        for pixel in image.pixels_mut() {
            let alpha = u32::from(pixel[3]);
            if alpha != 0 && alpha != 255 {
                for channel in &mut pixel.0[..3] {
                    *channel = (u32::from(*channel) * 255 / alpha).min(255) as u8;
                }
            }
        }
        Ok(image)
    }
}

const _: () = assert!(mem::size_of::<Placed>().is_multiple_of(16));

#[cfg(test)]
mod tests {
    use super::*;
    use qaqr_core::api::graphics::View;

    /// A square in the plane of the picture, from -1 to 1.
    fn square() -> Scene {
        let positions = vec![[-1., 0., -1.], [1., 0., -1.], [1., 0., 1.], [-1., 0., 1.]];
        let uvs = vec![[0., 1.], [1., 1.], [1., 0.], [0., 0.]];
        Scene::solid("square", positions, Some(uvs), vec![0, 1, 2, 0, 2, 3])
    }

    #[test]
    fn a_model_covers_the_middle_and_leaves_the_rest_clear() {
        let scene = square();
        let camera = Camera::new(View::of(scene.parts()).unwrap());
        let pictures = MeshPictures::new(200, 100).unwrap();
        for projection in [Projection::Orthographic, Projection::Perspective(30.)] {
            let camera = camera.projection(projection);
            let image = pictures.draw(&scene, &camera, &MeshOptions::default()).unwrap();
            let covered = image.pixels().filter(|pixel| pixel[3] == 255).count();
            // The square is nine tenths of the height of 100.
            assert!((7900..=8300).contains(&covered), "{projection:?}: {covered}");
            assert_eq!(image.get_pixel(5, 50)[3], 0);
            assert!(image.get_pixel(100, 50)[0] > 90);
        }
        let hidden = MeshOptions { hidden: Arc::new(HashSet::from([(0, 0)])), ..Default::default() };
        let image = pictures.draw(&scene, &camera, &hidden).unwrap();
        assert!(image.pixels().all(|pixel| pixel[3] == 0));
    }

    #[test]
    fn a_shape_moves_the_vertices_and_goes_back() {
        let mut scene = square();
        scene.meshes[0].shapes.push(qaqr_core::api::graphics::Shape {
            id: "narrow".into(),
            name: "narrow".into(),
            delta: vec![[0.5, 0., 0.], [-0.5, 0., 0.], [-0.5, 0., 0.], [0.5, 0., 0.]],
        });
        let camera = Camera::new(View::of(scene.parts()).unwrap());
        let pictures = MeshPictures::new(100, 100).unwrap();
        let count = |weight: f32| {
            let weights = Arc::new(BTreeMap::from([("narrow".to_owned(), weight)]));
            let image = pictures.draw(&scene, &camera, &MeshOptions { weights, ..Default::default() }).unwrap();
            image.pixels().filter(|pixel| pixel[3] == 255).count()
        };
        let (whole, half) = (count(0.), count(1.));
        assert!((half as f32 / whole as f32 - 0.5).abs() < 0.03, "{half} of {whole}");
    }
}
