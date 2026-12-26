//! A model on a stage: which animation plays, where it is, what the camera frames.

use std::{ops::Range, sync::{Arc, OnceLock}};

use super::{
    data::{Blend, ModelFile, Shape, SkeletonData},
    pages::Page,
    skeleton::Skeleton,
};
use crate::{
    games::arknights::preview::{ItemFiles, Role},
    prelude::*,
};

/// Moments of an animation the framing looks at.
const FRAMED_MOMENTS: usize = 8;
const ZOOM: (f64, f64) = (0.01, 100.);

/// A model that was read. Shared by everything that shows it.
pub struct SpineModel {
    pub pages: Vec<Page>,
    pub role: Option<Role>,
    data: Arc<SkeletonData>,
    /// What the game's camera shows of a moving illustration.
    view: Option<Bounds>,
    /// Framing an animation samples the pose eight times. The result belongs to the model, not the player.
    frames: Vec<OnceLock<Bounds>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnimationInfo {
    pub name: String,
    /// In seconds; 0 for a pose.
    pub duration: f64,
}

/// A rectangle in the units of the model. The y axis points up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Bounds {
    /// The smallest rectangle around both.
    pub fn union(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let right = (self.x + self.width).max(other.x + other.width);
        let top = (self.y + self.height).max(other.y + other.height);
        Self { x, y, width: right - x, height: top - y }
    }
}

/// The point of the model at the centre of the stage, and pixels for one unit of the model.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Camera {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

/// What a player was showing, for one that takes over from it.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerState {
    pub animation: Option<String>,
    pub time: f64,
    pub playing: bool,
    /// The zoom is relative to the one that fits.
    pub camera: Camera,
}

/// One corner of a triangle, laid out for a vertex buffer.
///
/// With `texel` the premultiplied colour of the page at `uv`, the colour of a pixel is
/// `(texel.a − texel.rgb) · dark + texel.rgb · light.rgb` with the alpha `texel.a · light.a`.
///
/// Sample at `uv` clamped into `bounds`, with the mipmap level of the unclamped `uv`, and leave
/// the pixel out when clamping moved it by more than one texel. Sheets of small figures are
/// packed so tightly that a filter would reach into the neighbour.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub position: [f32; 2],
    pub uv: [f32; 2],
    /// Premultiplied.
    pub light: [f32; 4],
    pub dark: [f32; 3],
    /// Left, top, right and bottom of the region in the page.
    pub bounds: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawKind {
    Triangles { page: usize, blend: Blend },
    /// The outline of a clip as a fan of triangles, without colour. Clear the stencil buffer and
    /// invert it under each of them: inside the outline it is hit an odd number of times. What
    /// follows is drawn only where the stencil is set.
    ClipStart,
    ClipEnd,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    pub kind: DrawKind,
    /// Into the indexes of the geometry.
    pub indices: Range<u32>,
}

/// Everything of one frame, from back to front.
#[derive(Default)]
pub struct Geometry {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub draws: Vec<Draw>,
}

impl Geometry {
    fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
        self.draws.clear();
    }

    /// Adds triangles to the last draw when it is of the same kind.
    fn push(&mut self, kind: DrawKind, vertices: impl Iterator<Item = Vertex>, triangles: impl Iterator<Item = u32>) {
        let base = self.vertices.len() as u32;
        self.vertices.extend(vertices);
        let from = self.indices.len() as u32;
        self.indices.extend(triangles.map(|at| base + at));
        let to = self.indices.len() as u32;
        match self.draws.last_mut() {
            Some(last) if last.kind == kind && matches!(kind, DrawKind::Triangles { .. }) => last.indices.end = to,
            _ => self.draws.push(Draw { kind, indices: from..to }),
        }
    }
}

impl SpineModel {
    /// Reads an unpacked model. The pictures are only measured.
    pub fn load(files: &ItemFiles, role: Option<Role>) -> Result<Arc<Self>> {
        let name = files.model.as_deref().context("The item is no model")?;
        Self::open(&files.path(name), role)
    }

    /// Reads a `model.json`. `role` is the item's, and by default the one the file names.
    pub fn open(file: &Path, role: Option<Role>) -> Result<Arc<Self>> {
        let text = std::fs::read(file).with_context(|| file.display().to_string())?;
        let model: ModelFile = serde_json::from_slice(&text).with_context(|| file.display().to_string())?;
        let role = role.or(model.role);
        let folder = file.parent().unwrap_or(Path::new(""));
        let pages: Vec<Page> =
            model.atlas.pages.iter().map(|page| Page { path: folder.join(&page.image), straight: page.straight }).collect();
        let sizes = pages.iter().map(Page::size).collect::<Result<Vec<_>>>()?;
        let view = model.view.as_deref().and_then(|view| match *view {
            [left, bottom, right, top] => Some(Bounds { x: left, y: bottom, width: right - left, height: top - bottom }),
            _ => None,
        });
        let data = Arc::new(SkeletonData::new(model.skeleton, model.atlas, &sizes, role)?);
        let frames = (0..=data.animations.len()).map(|_| OnceLock::new()).collect();
        Ok(Arc::new(Self { pages, role, data, view, frames }))
    }

    /// Pictures the model names and its atlas does not have.
    pub fn missing_regions(&self) -> usize {
        self.data.missing_regions.len()
    }
}

/// The order animations are listed in and the one a player opens with. The pose comes first in
/// the list; the player opens with something that moves.
pub(super) fn animation_choices(animations: &[AnimationInfo], role: Option<Role>) -> (Vec<usize>, Option<usize>) {
    let named = |name: &str| animations.iter().position(|animation| animation.name.eq_ignore_ascii_case(name));
    let chibi = role.is_some_and(Role::is_chibi);
    let preferred: &[&str] = match role {
        Some(Role::Build) => &["relax", "default"],
        _ if chibi => &["idle", "default"],
        _ => &["idle", "default", "relax", "loop"],
    };
    let pose = if chibi { named("default") } else { None };
    let others = (0..animations.len()).filter(|at| Some(*at) != pose);
    let choices: Vec<usize> = preferred.iter().filter_map(|name| named(name)).collect();
    let moving = choices.iter().copied().find(|at| animations[*at].duration > 0.);
    let initial = moving.or(choices.first().copied()).or((!animations.is_empty()).then_some(0));
    (pose.into_iter().chain(others).collect(), initial)
}

/// Plays one model. Each window has its own.
pub struct SpinePlayer {
    model: Arc<SpineModel>,
    skeleton: Skeleton,
    /// Indexes of the model's animations in the order they are listed.
    order: Vec<usize>,
    animations: Vec<AnimationInfo>,
    /// The place of the current one in `animations`.
    animation: Option<usize>,
    time: f64,
    pub playing: bool,
    pub speed: f64,
    camera: Camera,
    /// The zoom that shows the whole framing.
    fitted: f64,
    bounds: Bounds,
    /// The stage in pixels.
    size: (f64, f64),
    geometry: Geometry,
    drawn: Option<(Option<usize>, f64)>,
    outline: Vec<f32>,
}

impl SpinePlayer {
    pub fn new(model: Arc<SpineModel>) -> Self {
        let own: Vec<AnimationInfo> = model
            .data
            .animations
            .iter()
            .map(|animation| AnimationInfo { name: animation.name.clone(), duration: animation.duration })
            .collect();
        let (order, initial) = animation_choices(&own, model.role);
        let mut player = Self {
            skeleton: Skeleton::new(model.data.clone()),
            animations: order.iter().map(|at| own[*at].clone()).collect(),
            animation: None,
            order,
            time: 0.,
            playing: true,
            speed: 1.,
            camera: Camera::default(),
            fitted: 1.,
            bounds: Bounds::default(),
            size: (1., 1.),
            geometry: Geometry::default(),
            drawn: None,
            outline: Vec::new(),
            model,
        };
        player.play(initial.and_then(|initial| player.order.iter().position(|at| *at == initial)));
        player
    }

    pub fn model(&self) -> &Arc<SpineModel> {
        &self.model
    }

    pub fn animations(&self) -> &[AnimationInfo] {
        &self.animations
    }

    pub fn animation(&self) -> Option<&AnimationInfo> {
        self.animation.map(|at| &self.animations[at])
    }

    /// Starts an animation and frames it. An unknown name shows the model as it was built.
    pub fn set_animation(&mut self, name: &str) {
        self.play(self.animations.iter().position(|animation| animation.name == name));
    }

    fn play(&mut self, animation: Option<usize>) {
        self.animation = animation;
        self.time = 0.;
        let model = self.model.clone();
        let index = animation.map_or(0, |at| self.order[at] + 1);
        self.bounds = *model.frames[index].get_or_init(|| self.framing());
        self.reset_camera();
    }

    pub fn duration(&self) -> f64 {
        self.animation().map_or(0., |animation| animation.duration)
    }

    pub fn time(&self) -> f64 {
        self.time
    }

    pub fn seek(&mut self, time: f64) {
        if self.animation.is_some() {
            self.time = time.clamp(0., self.duration());
        }
    }

    /// Lets time pass. Returns whether the picture changed.
    pub fn advance(&mut self, seconds: f64) -> bool {
        let duration = self.duration();
        if !self.playing || duration <= 0. {
            return false;
        }
        self.time = (self.time + seconds * self.speed) % duration;
        true
    }

    /// What the stage frames: the game's own view, or the whole of the animation.
    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    fn framing(&mut self) -> Bounds {
        if let Some(view) = self.model.view {
            return view;
        }
        let duration = self.duration();
        let moments = if duration > 0. { FRAMED_MOMENTS } else { 1 };
        (0..moments)
            .filter_map(|moment| {
                self.pose(duration * moment as f64 / moments as f64);
                self.pose_bounds()
            })
            .reduce(Bounds::union)
            .unwrap_or(Bounds { x: -100., y: -100., width: 200., height: 200. })
    }

    fn pose(&mut self, time: f64) {
        self.skeleton.pose(self.animation.map(|at| self.order[at]), time);
    }

    /// The rectangle around everything that shows a picture, nothing when that is empty.
    fn pose_bounds(&mut self) -> Option<Bounds> {
        let (mut left, mut bottom) = (f32::INFINITY, f32::INFINITY);
        let (mut right, mut top) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        for shown in self.skeleton.shown() {
            let Some(attachment) = shown.attachment else { continue };
            let own = &self.model.data.attachments[attachment];
            if own.page.is_none() {
                continue;
            }
            let corners;
            let points = if own.shape == Shape::Region {
                corners = self.skeleton.region(shown.slot, &own.corners);
                corners.as_slice()
            } else {
                self.skeleton.attachment_vertices(shown.slot, attachment, &mut self.outline);
                self.outline.as_chunks::<2>().0
            };
            for point in points {
                left = left.min(point[0]);
                right = right.max(point[0]);
                bottom = bottom.min(point[1]);
                top = top.max(point[1]);
            }
        }
        let (x, y) = (f64::from(left), f64::from(bottom));
        let bounds = Bounds { x, y, width: f64::from(right) - x, height: f64::from(top) - y };
        (x.is_finite() && (bounds.width > 0. || bounds.height > 0.)).then_some(bounds)
    }

    /// The triangles of this moment. The buffers are used again for the next frame.
    pub fn frame(&mut self) -> &Geometry {
        let moment = (self.animation, self.time);
        if self.drawn == Some(moment) {
            return &self.geometry;
        }
        self.drawn = Some(moment);
        self.pose(self.time);
        let data = self.model.data.clone();
        self.geometry.clear();
        // The slot a clip ends after, once there is a clip.
        let mut clip: Option<Option<usize>> = None;
        for shown in self.skeleton.shown() {
            if let Some(attachment) = shown.attachment {
                let own = &data.attachments[attachment];
                match (own.shape, own.page) {
                    (Shape::Clipping, _) if clip.is_none() => {
                        clip = Some(own.end);
                        self.skeleton.attachment_vertices(shown.slot, attachment, &mut self.outline);
                        let points = self.outline.chunks_exact(2);
                        let count = points.len() as u32;
                        let vertices = points.map(|point| Vertex { position: [point[0], point[1]], ..Default::default() });
                        let fan = (1..count.saturating_sub(1)).flat_map(|at| [0, at, at + 1]);
                        self.geometry.push(DrawKind::ClipStart, vertices, fan);
                    }
                    (Shape::Region | Shape::Mesh, Some(region)) => {
                        let (tint, color) = (own.color, shown.color);
                        let alpha = color[3] * tint[3];
                        if alpha > 0. {
                            let light = |at: usize| (color[at] * tint[at] * alpha) as f32;
                            let light = [light(0), light(1), light(2), alpha as f32];
                            let dark = shown.dark.unwrap_or_default().map(|channel| (channel * alpha) as f32);
                            let kind = DrawKind::Triangles { page: region.page, blend: data.slots[shown.slot].blend };
                            let vertex = |position, uv| Vertex { position, uv, light, dark, bounds: region.bounds };
                            if own.shape == Shape::Region {
                                let points = self.skeleton.region(shown.slot, &own.corners);
                                let verts = points.into_iter().enumerate().map(|(i, position)| {
                                    vertex(position, [own.uvs[2 * i], own.uvs[2 * i + 1]])
                                });
                                self.geometry.push(kind, verts, [0, 1, 2, 2, 3, 0].into_iter());
                            } else {
                                self.skeleton.attachment_vertices(shown.slot, attachment, &mut self.outline);
                                let points = self.outline.as_chunks::<2>().0.iter().zip(own.uvs.as_chunks::<2>().0);
                                let verts = points.map(|(&position, &uv)| vertex(position, uv));
                                self.geometry.push(kind, verts, own.triangles.iter().map(|at| u32::from(*at)));
                            }
                        }
                    }
                    _ => {}
                }
            }
            if clip == Some(Some(shown.slot)) {
                clip = None;
                self.geometry.push(DrawKind::ClipEnd, std::iter::empty(), std::iter::empty());
            }
        }
        if clip.is_some() {
            self.geometry.push(DrawKind::ClipEnd, std::iter::empty(), std::iter::empty());
        }
        &self.geometry
    }

    pub fn camera(&self) -> Camera {
        self.camera
    }

    /// Frames the stage from outside, as when two players show the same view.
    pub fn set_camera(&mut self, camera: Camera) {
        self.camera = Camera { zoom: camera.zoom.clamp(ZOOM.0, ZOOM.1), ..camera };
    }

    fn fit(&self) -> f64 {
        let margin = if self.model.view.is_some() { 1. } else { 0.92 };
        (self.size.0 / self.bounds.width.max(1.)).min(self.size.1 / self.bounds.height.max(1.)) * margin
    }

    /// Shows the whole framing.
    pub fn reset_camera(&mut self) {
        let Bounds { x, y, width, height } = self.bounds;
        self.fitted = self.fit();
        self.camera = Camera { x: x + width / 2., y: y + height / 2., zoom: self.fitted };
    }

    /// Takes a new size of the stage in pixels. What is in view stays: the same centre, and the
    /// same zoom relative to the one that fits.
    pub fn resize(&mut self, width: f64, height: f64) {
        self.size = (width.max(1.), height.max(1.));
        let relative = self.relative_zoom();
        self.fitted = self.fit();
        self.camera.zoom = (self.fitted * relative).clamp(ZOOM.0, ZOOM.1);
    }

    fn relative_zoom(&self) -> f64 {
        if self.fitted > 0. { self.camera.zoom / self.fitted } else { 1. }
    }

    /// Moves the picture by pixels of the stage.
    pub fn pan(&mut self, dx: f64, dy: f64) {
        self.camera.x -= dx / self.camera.zoom;
        self.camera.y += dy / self.camera.zoom;
    }

    /// Zooms around a pixel of the stage, counted from its top left.
    pub fn zoom_at(&mut self, factor: f64, x: f64, y: f64) {
        if !factor.is_finite() || !x.is_finite() || !y.is_finite() || factor <= 0. {
            return;
        }
        let (dx, dy) = (x - self.size.0 / 2., y - self.size.1 / 2.);
        let (world_x, world_y) = (self.camera.x + dx / self.camera.zoom, self.camera.y - dy / self.camera.zoom);
        self.camera.zoom = (self.camera.zoom * factor).clamp(ZOOM.0, ZOOM.1);
        self.camera.x = world_x - dx / self.camera.zoom;
        self.camera.y = world_y + dy / self.camera.zoom;
    }

    pub fn snapshot(&self) -> PlayerState {
        PlayerState {
            animation: self.animation().map(|animation| animation.name.clone()),
            time: self.time,
            playing: self.playing,
            camera: Camera { zoom: self.relative_zoom(), ..self.camera },
        }
    }

    pub fn restore(&mut self, state: &PlayerState) {
        if let Some(name) = &state.animation
            && self.animation().map(|animation| &animation.name) != Some(name)
        {
            self.set_animation(name);
        }
        self.time = state.time.clamp(0., self.duration());
        self.playing = state.playing;
        self.fitted = self.fit();
        self.camera = Camera { zoom: (self.fitted * state.camera.zoom).clamp(ZOOM.0, ZOOM.1), ..state.camera };
    }
}
