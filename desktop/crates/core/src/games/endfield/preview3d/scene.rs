//! A decoded model, what can be switched on it, and the arithmetic a renderer needs.

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, LazyLock},
};

use regex::Regex;

use super::conditions::{Condition, Operator, Values, is_lod, is_outfit};
use crate::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// Lighting hint inferred from the material and its unmodified texture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surface {
    #[default]
    Standard,
    Face,
    Hair,
    Skin,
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
    pub lod: i32,
    pub outfit: Option<i32>,
    pub(super) guard: Arc<Condition>,
    /// Indices into [`Scene::textures`].
    pub diffuse: Option<usize>,
    pub surface: Surface,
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
    /// A separately opened layer can be switched off in the default combination.
    pub(super) isolated: bool,
    pub(super) fit: Option<Arc<super::fit::Fit>>,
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

impl Part {
    /// Whether the scripts show this part under `values`, or nothing when that depends on a test the
    /// preview does not understand. Such a part stays hidden until someone asks for it.
    pub fn enabled(&self, values: &Values) -> Option<bool> {
        self.guard.evaluate(&|id, name| self.fixed(name).or_else(|| values.get(id).copied()))
    }

    /// The level of detail and the outfit are chosen with the model, not switched.
    fn fixed(&self, name: &str) -> Option<i32> {
        if is_lod(name) {
            Some(self.lod)
        } else if is_outfit(name) {
            self.outfit
        } else {
            None
        }
    }

    pub fn is_transparent(&self) -> bool {
        self.opacity < 1. || self.mask.is_some()
    }

    pub fn triangles(&self) -> u32 {
        self.count / 3
    }
}

impl Mesh {
    /// The positions with every shape applied by its weight, -1 to 1. Always built from the bind pose,
    /// so repeated edits do not drift.
    pub fn deformed(&self, weights: &BTreeMap<String, f32>) -> Cow<'_, [[f32; 3]]> {
        let mut positions = Cow::Borrowed(self.positions.as_slice());
        for shape in &self.shapes {
            let weight = weights.get(&shape.id).copied().unwrap_or_default();
            if weight == 0. || !weight.is_finite() {
                continue;
            }
            for (position, delta) in positions.to_mut().iter_mut().zip(&shape.delta) {
                for axis in 0..3 {
                    position[axis] += delta[axis] * weight;
                }
            }
        }
        positions
    }

    /// Normals of the parts `is_shown` names, for positions from [`deformed`](Self::deformed). Parts
    /// share vertices, so a hidden one must not shade the others.
    pub fn surface_normals(&self, positions: &[[f32; 3]], is_shown: impl Fn(usize) -> bool) -> Vec<[f32; 3]> {
        let mut normals = vec![[0.; 3]; positions.len()];
        for (_, part) in self.parts.iter().enumerate().filter(|(index, _)| is_shown(*index)) {
            let range = part.offset as usize..(part.offset + part.count) as usize;
            add_normals(positions, &self.indices[range], &mut normals);
        }
        normals
    }
}

/// Adds the triangles' normals weighted by area to their vertices. The packed tangent frame of a
/// vertex buffer varies by exporter, so it is not used. Returns the bounds of what has an area.
pub(super) fn add_normals(positions: &[[f32; 3]], indices: &[u32], normals: &mut [[f32; 3]]) -> Option<Bounds> {
    let mut bounds: Option<Bounds> = None;
    for triangle in indices.chunks_exact(3) {
        let corners = [0, 1, 2].map(|corner| positions[triangle[corner] as usize].map(f64::from));
        let edge = |to: usize| [0, 1, 2].map(|axis| corners[to][axis] - corners[0][axis]);
        let ([x, y, z], [u, v, w]) = (edge(1), edge(2));
        let normal = [y * w - z * v, z * u - x * w, x * v - y * u];
        if normal == [0.; 3] {
            continue;
        }
        for vertex in triangle {
            let position = positions[*vertex as usize];
            let bounds = bounds.get_or_insert(Bounds { min: position, max: position });
            for axis in 0..3 {
                let sum = &mut normals[*vertex as usize][axis];
                *sum = (f64::from(*sum) + normal[axis]) as f32;
                bounds.min[axis] = bounds.min[axis].min(position[axis]);
                bounds.max[axis] = bounds.max[axis].max(position[axis]);
            }
        }
    }
    bounds
}

/// Use a declaration where possible. Drawing flags are set by the host before it asks for the mesh.
pub(super) fn initial_value(declared: &Values, id: &str, name: &str) -> i32 {
    static GATE: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)^drawing_").unwrap());
    static OFF: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("(?i)^SubGroup.*Active$|maskactive$|^RouteBodyToSkin$|^breast(?:small|large)$").unwrap()
    });
    if GATE.is_match(name) { 1 } else { declared.get(id).copied().unwrap_or(i32::from(!OFF.is_match(name))) }
}

impl Scene {
    /// A model made in code, one part that is always shown.
    pub fn solid(name: &str, positions: Vec<[f32; 3]>, uvs: Option<Vec<[f32; 2]>>, indices: Vec<u32>) -> Self {
        let mut normals = vec![[0.; 3]; positions.len()];
        let part = Part {
            name: name.into(),
            offset: 0,
            count: indices.len() as u32,
            bounds: add_normals(&positions, &indices, &mut normals).unwrap_or_default(),
            lod: 0,
            outfit: None,
            guard: Arc::new(Condition::Known(true)),
            diffuse: None,
            surface: Surface::Standard,
            normal: None,
            cutout: None,
            mask: None,
            mask_channel: 3,
            mask_inverted: false,
            opacity: 1.,
        };
        let mesh = Mesh { name: name.into(), positions, normals, uvs, indices, parts: vec![part], shapes: Vec::new() };
        Self { meshes: vec![mesh], ..Default::default() }
    }

    pub fn shape_range(&self, id: &str) -> (f32, f32) {
        self.fit.as_ref().and_then(|f| f.range(id)).unwrap_or((-1., 1.))
    }

    pub fn has_fitting(&self) -> bool {
        self.fit.is_some()
    }

    /// One fit per position stream, shared by all of its material and visibility variants.
    /// At rest the default fit is already in the vertex buffers.
    pub fn fitted_positions(&self, weights: &BTreeMap<String, f32>) -> Vec<Option<Arc<Vec<[f32; 3]>>>> {
        match &self.fit {
            Some(fit) if weights.values().any(|v| *v != 0. && v.is_finite()) => fit.pose(&self.meshes, weights),
            _ => Vec::new(),
        }
    }

    pub fn parts(&self) -> impl Iterator<Item = &Part> {
        self.meshes.iter().flat_map(|mesh| &mesh.parts)
    }

    /// The variables and shapes the model depends on, and a combination that shows something.
    pub fn controls(&self) -> Controls {
        let mut order: Vec<(&Arc<str>, &Arc<str>)> = Vec::new();
        let mut options: BTreeMap<&str, BTreeSet<i32>> = BTreeMap::new();
        let mut seen = std::collections::HashSet::new();
        for part in self.parts().filter(|part| seen.insert((Arc::as_ptr(&part.guard), part.lod, part.outfit))) {
            part.guard.comparisons(&mut |id, name, operator, value| {
                if part.fixed(name).is_some() {
                    return;
                }
                let options = options.entry(id).or_insert_with(|| {
                    order.push((id, name));
                    BTreeSet::from([0, 1])
                });
                options.insert(value);
                match operator {
                    Operator::Greater | Operator::LessEqual => options.insert(value + 1),
                    Operator::Less | Operator::GreaterEqual if value != 0 => options.insert(value - 1),
                    _ => false,
                };
            });
        }
        let mut defaults = Values::new();
        let mut switches = Vec::new();
        for (id, name) in order {
            let initial = initial_value(&self.declared, id, name);
            let mut options = options.remove(&**id).unwrap_or_default();
            options.insert(initial);
            defaults.insert(id.to_string(), initial);
            switches.push(Switch { id: id.to_string(), name: name.to_string(), options: options.into_iter().collect() });
        }
        self.show_something(&switches, &mut defaults);
        let mut shapes: Vec<ShapeControl> = Vec::new();
        for shape in self.meshes.iter().flat_map(|mesh| &mesh.shapes) {
            if !shapes.iter().any(|known| known.id == shape.id) {
                shapes.push(ShapeControl { id: shape.id.clone(), name: shape.name.clone() });
            }
        }
        if let Some(fit) = &self.fit {
            fit.extend_controls(&mut shapes);
        }
        Controls { switches, shapes, defaults }
    }

    /// Moves one switch when the starting combination hides everything.
    fn show_something(&self, switches: &[Switch], values: &mut Values) {
        let any = |values: &Values| self.parts().any(|part| part.enabled(values) == Some(true));
        if any(values) {
            return;
        }
        for switch in switches.iter().filter(|switch| self.isolated || !self.declared.contains_key(&switch.id)) {
            let before = values.get(&switch.id).copied();
            for option in &switch.options {
                values.insert(switch.id.clone(), *option);
                if any(values) {
                    return;
                }
            }
            if let Some(before) = before {
                values.insert(switch.id.clone(), before);
            }
        }
    }
}

impl View {
    /// Frames the parts. A flat accessory or decal is faced instead of shown from its edge.
    pub fn of<'a>(parts: impl IntoIterator<Item = &'a Part>) -> Option<Self> {
        let whole = parts.into_iter().map(|part| part.bounds).reduce(|a, b| Bounds {
            min: [0, 1, 2].map(|axis| a.min[axis].min(b.min[axis])),
            max: [0, 1, 2].map(|axis| a.max[axis].max(b.max[axis])),
        })?;
        let size = [0, 1, 2].map(|axis| whole.max[axis] - whole.min[axis]);
        let from_above = size[2] < size[1] * 0.05;
        let from_side = !from_above && size[0] < size[1] * 0.05;
        let quarter = std::f32::consts::FRAC_PI_2;
        Some(Self {
            center: [0, 1, 2].map(|axis| whole.min[axis] + size[axis] / 2.),
            radius: (size.iter().map(|side| side * side).sum::<f32>().sqrt() / 2.).max(1e-6),
            width: if from_side { size[1] } else { size[0] },
            height: if from_above { size[1] } else { size[2] },
            yaw: if from_side { quarter } else { 0. },
            pitch: if from_above { quarter } else { 0. },
        })
    }
}
