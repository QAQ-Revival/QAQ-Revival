//! A decoded model, what can be switched on it, and the arithmetic a renderer needs.

use super::conditions::{Condition, Values};
use crate::prelude::*;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// One draw: a range of its mesh's indices with a material.
#[derive(Clone, Debug)]
pub struct Part {
    pub name: String,
    /// First index of the range.
    pub offset: u32,
    /// Number of indices, three a triangle.
    pub count: u32,
    pub bounds: Bounds,
    pub lod: u32,
    pub outfit: Option<i32>,
    pub(super) guard: Arc<Condition>,
    /// Indices into [`Scene::textures`].
    pub diffuse: Option<usize>,
    pub normal: Option<usize>,
    /// Pixels whose alpha is below 1 are cut out.
    pub cutout: Option<usize>,
    /// Scales the opacity by one of its channels.
    pub mask: Option<usize>,
    /// 0 to 3 for red to alpha.
    pub mask_channel: u32,
    pub mask_inverted: bool,
    /// Below 1 the part is drawn after the opaque ones, back to front.
    pub opacity: f32,
}

/// A morph target. `delta` has one entry per vertex, relative to the bind pose.
#[derive(Clone, Debug)]
pub struct Shape {
    pub id: String,
    pub name: String,
    pub delta: Vec<[f32; 3]>,
}

/// Coordinates are Z-up.
#[derive(Clone, Debug)]
pub struct Mesh {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    /// Not normalized: every vertex holds the sum of its triangles' normals weighted by area.
    pub normals: Vec<[f32; 3]>,
    pub uvs: Option<Vec<[f32; 2]>>,
    pub indices: Vec<u32>,
    pub parts: Vec<Part>,
    pub shapes: Vec<Shape>,
}

/// One mip level ready to upload.
#[derive(Clone)]
pub struct Texture {
    /// The file's name.
    pub name: String,
    /// The format of the file as people know it, `BC7_UNORM_SRGB` or `png`.
    pub label: String,
    /// A `DXGI_FORMAT` that takes `data` as it is. It is never an sRGB one: the preview's colours are
    /// the stored values.
    pub format: u32,
    pub width: u32,
    pub height: u32,
    /// Bytes from one row, or one row of blocks, to the next.
    pub row_pitch: u32,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub meshes: Vec<Mesh>,
    pub textures: Vec<Texture>,
    /// What could not be read, for the user.
    pub warnings: Vec<String>,
    /// Values the scripts declare for their variables.
    pub(super) declared: Values,
}

/// A variable of the scripts that shows or hides parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switch {
    pub id: String,
    pub name: String,
    /// In rising order. Exactly 0 and 1 for an on-off switch.
    pub options: Vec<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShapeControl {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub struct Controls {
    pub switches: Vec<Switch>,
    pub shapes: Vec<ShapeControl>,
    /// The combination to start with, a value for every switch.
    pub defaults: Values,
}

/// Where an orthographic camera starts to show some parts whole.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub center: [f32; 3],
    pub radius: f32,
    pub width: f32,
    pub height: f32,
    pub yaw: f32,
    pub pitch: f32,
}

impl std::fmt::Debug for Texture {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} {} {}x{}", self.name, self.label, self.width, self.height)
    }
}
