//! Static preview of modular garment deformation. Read data tables only. Keep the original
//! positions so scrubbing a shape does not accumulate offsets or reapply clearance to a fitted mesh.

mod contour;
mod dense;
mod solve;

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    sync::Arc,
};

use super::{
    catalog::safe_file,
    scene::{Mesh, Scene, ShapeControl, add_normals},
};
use crate::{prelude::*, task::CancelToken};
use contour::Contour;
use dense::Dense;

type Point = [f32; 3];
type Edits = BTreeMap<String, f32>;
pub(super) const KEYS: [&str; 5] = ["BreastLarge", "BreastSmall", "Thigh", "Waist", "Pregnant"];

#[derive(Default)]
pub(super) struct BodyDefaults {
    values: [Option<f32>; 4],
}

impl BodyDefaults {
    pub fn declare(&mut self, name: &str, value: &str) {
        if let Some(i) = ["breast", "thigh", "waist", "pregnant"].iter().position(|s| *s == name) {
            self.values[i] = value.parse::<f32>().ok().filter(|n| n.abs() <= 4.);
        }
    }

    fn weights(&self) -> Option<[f32; 5]> {
        let [breast, thigh, waist, pregnant] = self.values;
        let b = breast?;
        Some([(b - 1.).max(0.), (1. - b).clamp(0., 1.), thigh?, waist?, pregnant.unwrap_or_default()])
    }
}

#[derive(Default)]
pub(super) struct Sources {
    pub files: HashMap<String, PathBuf>,
    pub coverage: HashMap<PathBuf, (PathBuf, BTreeMap<usize, Arc<super::conditions::Condition>>)>,
    pub contour: Option<PathBuf>,
    pub unfold: Option<PathBuf>,
    pub weights: BTreeMap<String, BodyDefaults>,
    pub morphs: HashMap<PathBuf, (PathBuf, [f32; 5])>,
}

fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().to_ascii_lowercase()
}

/// Only read files that were declared, resolved and listed in the package. The tables
/// are independent of the index, UV and material budgets and shared across visibility variants.
struct Reader<'a> {
    root: &'a Path,
    files: &'a HashMap<String, PathBuf>,
    remaining: u64,
}

impl Reader<'_> {
    fn bytes(&mut self, path: &Path) -> Option<Vec<u8>> {
        let file = self.files.get(&key(path))?;
        let file = safe_file(self.root, file).ok()?;
        let size = file.metadata().ok()?.len();
        self.remaining = self.remaining.checked_sub(size)?;
        fs::read(file).ok().filter(|b| !b.is_empty() && b.len() as u64 == size)
    }

    fn points(&mut self, path: &Path) -> Option<Vec<Point>> {
        let bytes = self.bytes(path)?;
        if bytes.len() % 16 != 0 {
            return None;
        }
        let mut result = Vec::with_capacity(bytes.len() / 16);
        for row in bytes.chunks_exact(16) {
            let mut p = [0.; 3];
            for (n, data) in p.iter_mut().zip(row.chunks_exact(4)) {
                *n = f32::from_le_bytes(data.try_into().ok()?);
                if n.abs() > 1e6 || !n.is_finite() {
                    return None;
                }
            }
            result.push(p);
        }
        Some(result)
    }

    /// A node table has exactly one u32 per garment vertex, including unbound vertices.
    /// Require a unique table in the same folder to avoid borrowing another garment's fit.
    fn matching(&self, base: &Path, n: usize, stride: usize, accept: impl Fn(&str) -> bool) -> Option<PathBuf> {
        let mut hits = self.files.values().filter(|file| {
            file.parent() == base.parent()
                && accept(&stem(file))
                && file.metadata().is_ok_and(|m| m.len() == (n * stride) as u64)
        });
        let first = hits.next()?.clone();
        hits.next().is_none().then_some(first)
    }

    fn clearance(&mut self, base: &Path, count: usize) -> Option<Clearance> {
        let nodes = self.matching(base, count, 4, |s| s.ends_with("unfoldnodeofvertex"))?;
        let name = stem(&nodes);
        let prefix = name.strip_suffix("unfoldnodeofvertex")?;
        let (before, after) = match prefix.strip_prefix("clearance") {
            Some(n) if n.bytes().all(|b| b.is_ascii_digit()) => ("clearance", n),
            _ => (prefix, ""),
        };
        let mut load = |role: &str| self.bytes(&nodes.with_file_name(format!("{before}{role}{after}.buf")));
        let controls = load("Controls")?;
        let candidates = load("Candidates")?;
        let unfold = ["Nodes", "Incidence", "Triangles", "NodeOfVertex", "Members"]
            .map(|role| self.bytes(&nodes.with_file_name(format!("{prefix}Unfold{role}.buf"))).unwrap_or_default());
        Some(Clearance { controls, candidates, unfold })
    }
}

#[derive(Debug)]
struct Clearance {
    controls: Vec<u8>,
    candidates: Vec<u8>,
    unfold: [Vec<u8>; 5],
}

#[derive(Debug)]
struct Stream {
    meshes: Vec<usize>,
    base: Vec<Point>,
    dense: Option<Dense>,
    surface: Vec<u8>,
    follow: Vec<u8>,
    chest: Vec<u8>,
    clearance: Option<Clearance>,
    contour: bool,
}

#[derive(Debug)]
pub(super) struct Fit {
    streams: Vec<Stream>,
    body: usize,
    defaults: [f32; 5],
    ids: [String; 5],
    contour: Contour,
    rest: Vec<Point>,
    reference: Vec<Point>,
    indexed: Vec<u8>,
    attached: Vec<u8>,
    flatten: Vec<u8>,
    lift: bool,
    faces: Vec<u8>,
    controls: Vec<u8>,
    corners: Vec<u8>,
}

/// A covered body uses the nearly flat profile before the garment follows its surface.
/// Only the labelled control vertices move. The surrounding seam is blended by the table.
fn flatten_covered(out: &mut [Point], w: [f32; 5], controls: &[u8]) {
    for row in controls.chunks_exact(112) {
        let read = |i: usize| f32::from_le_bytes(row[4 * i..4 * i + 4].try_into().expect("one float"));
        let Some(point) = out.get_mut(read(0).to_bits() as usize) else { continue };
        for axis in 0..3 {
            let local = read(4 + axis) + w[0] * read(8 + axis) + w[1] * read(12 + axis) + w[3] * read(16 + axis);
            let shift = read(1) * (0.1 * read(20 + axis) - local);
            if shift.abs() < 0.1 {
                point[axis] += shift;
            }
        }
    }
}

fn column(name: &str) -> Option<usize> {
    KEYS.iter().position(|s| s.eq_ignore_ascii_case(name))
}

impl Sources {
    pub fn enabled(&self) -> bool {
        self.contour.is_some()
    }

    pub fn prepare(
        &self,
        root: &Path,
        paths: &[PathBuf],
        scene: &mut Scene,
        interactive: bool,
        cancel: &CancelToken,
    ) -> Result<()> {
        if !self.enabled() {
            return Ok(());
        }
        cancel.check()?;
        let Some(fit) = self.load(root, paths, &scene.meshes) else { return Ok(()) };
        cancel.check()?;
        let positions = fit.pose(&scene.meshes, &Edits::new());
        for (mesh, points) in scene.meshes.iter_mut().zip(positions) {
            let Some(points) = points else { continue };
            mesh.positions.clone_from(&points);
            mesh.normals.fill([0.; 3]);
            for part in &mut mesh.parts {
                let range = part.offset as usize..(part.offset + part.count) as usize;
                if let Some(bounds) = add_normals(&mesh.positions, &mesh.indices[range], &mut mesh.normals) {
                    part.bounds = bounds;
                }
            }
        }
        if interactive {
            scene.fit = Some(Arc::new(fit));
        }
        cancel.check()
    }

    fn load(&self, root: &Path, paths: &[PathBuf], meshes: &[Mesh]) -> Option<Fit> {
        let source = safe_file(root, self.contour.as_deref()?).ok()?;
        if source.metadata().ok()?.len() > 128 << 10 {
            return None;
        }
        let contour = Contour::parse(&fs::read_to_string(source).ok()?)?;
        let mut reader = Reader { root, files: &self.files, remaining: 128 << 20 };
        let lift = self
            .unfold
            .as_deref()
            .and_then(|path| safe_file(root, path).ok())
            .filter(|p| p.metadata().is_ok_and(|m| m.len() < 128 << 10))
            .and_then(|p| fs::read_to_string(p).ok())
            .is_some_and(|s| s.contains("garmentLift(") && s.contains("edgeLift("));
        let normal = self.files.values().find(|p| stem(p).ends_with("clearancenormalcontrols"))?;
        let controls = reader.bytes(normal)?;
        let corners =
            reader.bytes(&normal.with_file_name(stem(normal).replace("normalcontrols", "normalcorners.buf")))?;
        let combined = stem(normal).starts_with("wardrobe");
        let faces = [
            "ClearanceBodyFaces.buf",
            "ClearanceFaces.buf",
            "WardrobeClearanceBodyFaces.buf",
            "RossiFitBodyTriangles.buf",
        ]
        .into_iter()
        .find_map(|name| reader.bytes(&normal.with_file_name(name)))?;
        let n = controls
            .chunks_exact(16)
            .filter_map(|row| <[u8; 4]>::try_from(&row[..4]).ok())
            .map(u32::from_le_bytes)
            .max()? as usize
            + 1;
        // Some combined exports put a 48-byte surface binding after the original body
        // for every garment vertex. Other streams of that Mod can also be larger than the body.
        let attached = self
            .files
            .values()
            .find(|p| stem(p) == "clothingbindings")
            .and_then(|p| reader.bytes(p))
            .unwrap_or_default();
        let skin = paths
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                let count = meshes[*i].positions.len();
                count >= n && (attached.is_empty() || (count - n) * 48 == attached.len())
            })
            .min_by_key(|(i, _)| meshes[*i].positions.len())?
            .0;
        let count = meshes[skin].positions.len();
        if !combined && attached.is_empty() && count - n > 512 {
            return None;
        }
        let shape_ids = &meshes[skin].shapes;
        let scope = shape_ids
            .iter()
            .find(|s| column(&s.name).is_some())
            .and_then(|s| s.id.rsplit_once('\\'))
            .map(|(scope, _)| scope);
        let defaults = scope
            .and_then(|s| self.weights.get(s))
            .and_then(BodyDefaults::weights)
            .or_else(|| self.weights.values().find_map(BodyDefaults::weights))?;
        let ids = KEYS.map(|name| {
            meshes
                .iter()
                .flat_map(|m| &m.shapes)
                .find(|s| s.name.eq_ignore_ascii_case(name))
                .map(|s| s.id.clone())
                .unwrap_or_else(|| format!("$\\preview\\{name}"))
        });
        let named = |name: &str| self.files.values().find(|p| stem(p) == name);
        let rest = named(if combined { "followmbodyrestm" } else { "bodyrestm" })
            .and_then(|p| reader.points(p))
            .filter(|v| v.len() == count || combined && v.len() <= count)
            .unwrap_or_default();
        let reference =
            named("bodyreferencem").and_then(|p| reader.points(p)).filter(|v| v.len() == count).unwrap_or_default();
        let flatten = named("nipplecontrol").and_then(|p| reader.bytes(p)).unwrap_or_default();
        let indexed = named("followmwardrobe").and_then(|p| reader.bytes(p)).unwrap_or_default();
        let mut streams: Vec<Stream> = Vec::new();
        let mut by_path: HashMap<&Path, usize> = HashMap::new();
        for (i, path) in paths.iter().enumerate() {
            if !self.files.contains_key(&key(path)) {
                continue;
            }
            if let Some(&j) = by_path.get(path.as_path()) {
                streams[j].meshes.push(i);
                continue;
            }
            let mesh = &meshes[i];
            let size = mesh.positions.len();
            let (morph, bias) = self.morphs.get(path).map_or((None, [0.; 5]), |(p, b)| (Some(p.as_path()), *b));
            let dense = Dense::new(path, size, &mut |p| reader.bytes(p), bias, morph);
            let mut table = |kind: &str| {
                reader
                    .matching(path, size, 64, |s| match kind {
                        "surface" => s.ends_with("_surface"),
                        "chest" => s.ends_with("followmchest"),
                        _ => s.contains("followm") && !s.ends_with("chest") && !s.contains("frame"),
                    })
                    .and_then(|p| reader.bytes(&p))
                    .unwrap_or_default()
            };
            let mut surface = table("surface");
            if let Some(dense) = &dense {
                dense.filter_surface(&mut surface);
            }
            let follow = table("follow");
            let chest = table("chest");
            let clearance = reader.clearance(path, size);
            let contour = dense.is_some()
                || mesh.shapes.iter().any(|s| column(&s.name).is_some())
                || clearance.is_some()
                || !follow.is_empty();
            if !contour && surface.is_empty() && i != skin {
                continue;
            }
            by_path.insert(path, streams.len());
            streams.push(Stream {
                meshes: vec![i],
                base: mesh.positions.clone(),
                dense,
                surface,
                follow,
                chest,
                clearance,
                contour,
            });
        }
        let body = *by_path.get(paths[skin].as_path())?;
        if !streams[body].contour {
            return None;
        }
        Some(Fit {
            streams,
            body,
            defaults,
            ids,
            contour,
            rest,
            reference,
            indexed,
            attached,
            flatten,
            lift,
            faces,
            controls,
            corners,
        })
    }
}

impl Fit {
    pub(super) fn extend_controls(&self, shapes: &mut Vec<ShapeControl>) {
        for (name, id) in KEYS.iter().zip(&self.ids) {
            if !shapes.iter().any(|s| s.id == *id) {
                shapes.push(ShapeControl { id: id.clone(), name: name.to_string() });
            }
        }
    }

    pub(super) fn range(&self, id: &str) -> Option<(f32, f32)> {
        let i = self.ids.iter().position(|s| s == id)?;
        let (lo, hi) = [(0., 1.5), (0., 1.), (-0.2, 1.), (-0.3, 1.), (0., 1.)][i];
        Some(((lo - self.defaults[i]).min(0.), (hi - self.defaults[i]).max(0.)))
    }

    /// Sliders represent displacement from the package's default, in its own units.
    /// Zero must reproduce exactly the same fit as a newly opened preview or a cover.
    fn weights(&self, edits: &Edits) -> [f32; 5] {
        let mut weights = self.defaults;
        for (i, id) in self.ids.iter().enumerate() {
            if let Some(&change) = edits.get(id).filter(|v| v.is_finite()) {
                if let Some((lo, hi)) = self.range(id) {
                    weights[i] += change.clamp(lo, hi);
                }
            }
        }
        weights
    }

    fn shape(&self, stream: &Stream, meshes: &[Mesh], edits: &Edits, w: [f32; 5], skin: &[Point]) -> Vec<Point> {
        let mut out = stream.base.clone();
        if !stream.surface.is_empty() && !self.reference.is_empty() {
            solve::follow(&mut out, skin, &self.reference, &stream.surface, 1.);
        }
        if let Some(dense) = &stream.dense {
            dense.apply(&mut out, w);
        }
        for shape in &meshes[stream.meshes[0]].shapes {
            let value = match column(&shape.name) {
                Some(_) if stream.dense.is_some() => continue,
                Some(i) => w[i],
                None => edits.get(&shape.id).copied().unwrap_or_default(),
            };
            if value == 0. || !value.is_finite() {
                continue;
            }
            for (point, delta) in out.iter_mut().zip(&shape.delta) {
                for j in 0..3 {
                    point[j] += delta[j] * value;
                }
            }
        }
        if std::ptr::eq(stream, &self.streams[self.body]) && self.streams.len() > 1 {
            flatten_covered(&mut out, w, &self.flatten);
        }
        if stream.contour {
            self.contour.apply(&mut out, w[2], w[3]);
        }
        if !skin.is_empty() && !self.rest.is_empty() {
            solve::follow(&mut out, skin, &self.rest, &stream.follow, 1.);
            solve::follow(&mut out, skin, &self.rest, &stream.chest, w[0] - self.defaults[0]);
        }
        out
    }

    pub(super) fn pose(&self, meshes: &[Mesh], edits: &Edits) -> Vec<Option<Arc<Vec<Point>>>> {
        let w = self.weights(edits);
        let body = &self.streams[self.body];
        let mut skin = self.shape(body, meshes, edits, w, &[]);
        if !self.attached.is_empty() {
            solve::attach(&mut skin, &self.attached);
        }
        if !self.indexed.is_empty() && !self.rest.is_empty() {
            solve::follow_indexed(&mut skin, &self.rest, &self.indexed);
        }
        let normals = if self.streams.iter().any(|s| s.clearance.is_some()) {
            solve::normals(&skin, &self.faces, &self.controls, &self.corners)
        } else {
            Vec::new()
        };
        let mut result = vec![None; meshes.len()];
        for (i, stream) in self.streams.iter().enumerate() {
            let mut out = if i == self.body { skin.clone() } else { self.shape(stream, meshes, edits, w, &skin) };
            if let Some(table) = &stream.clearance {
                let [nodes, incidence, triangles, node_of_vertex, members] = &table.unfold;
                let unfold = solve::Unfold { nodes, incidence, triangles, node_of_vertex, members, lift: self.lift };
                solve::clearance(
                    &mut out,
                    &skin,
                    &normals,
                    &self.faces,
                    &table.controls,
                    &table.candidates,
                    Some(unfold),
                );
            }
            if out.iter().flatten().all(|p| p.abs() <= 1e6) {
                let positions = Arc::new(out);
                for &index in &stream.meshes {
                    result[index] = Some(positions.clone());
                }
            }
        }
        result
    }
}
