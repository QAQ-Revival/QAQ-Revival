//! Reads and decodes the vertex, index and texture files of a model.

use std::{
    collections::HashMap,
    fs,
    io::{Read, Seek, SeekFrom},
    sync::Arc,
};

use super::{
    catalog::{Draw, Resource, ShapeSource, limit, safe_file, threads},
    fit,
    scene::{Mesh, Part, Scene, Shape, Texture, add_normals},
};
use crate::{prelude::*, task, task::CancelToken, textures::formats::{self, Format}};

const GEOMETRY_BUDGET: u64 = 128 << 20;
const TEXTURE_BUDGET: u64 = 128 << 20;
const MAX_TEXTURE: u64 = 64 << 20;
const MAX_INDICES: u64 = 9_000_000;
/// Larger textures are shown from a smaller mip level.
const SHOWN_SIZE: u32 = 2048;
const MAX_SIZE: u32 = 8192;
const MAX_COORDINATE: f32 = 1e6;
/// A row of a shape's map that leaves the vertex where it is.
const UNMAPPED: u32 = u32::MAX;

fn name_of(file: &Path) -> String {
    file.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn invalid(file: &Path) -> Error {
    Error::msg(t!("mods.efmr3d.invalid", file = name_of(file)))
}

/// What the user reads about a failure. The system's own messages say nothing about the Mod.
pub(super) fn describe(error: &Error) -> String {
    if error.downcast_ref::<std::io::Error>().is_some() { t!("mods.efmr3d.unreadable") } else { error.to_string() }
}

/// Each text once.
#[derive(Default)]
struct Warnings(Vec<String>);

impl Warnings {
    fn add(&mut self, warning: String) {
        if !self.0.contains(&warning) {
            self.0.push(warning);
        }
    }
}

/// Bytes a preview may still read. Reserving happens in the order of the draws, before anything is
/// read, so a model over the limit always loses the same pieces.
struct Budget(u64);

impl Budget {
    fn reserve(&mut self, bytes: u64) -> Result<()> {
        self.0 = self.0.checked_sub(bytes).ok_or_else(limit)?;
        Ok(())
    }
}

/// How the rows of a vertex attribute lie in its buffer.
struct Rows {
    stride: usize,
    half: bool,
    count: usize,
}

impl Rows {
    /// Nothing when the buffer cannot hold `size` numbers a row.
    fn of(resource: &Resource, size: usize, bytes: usize) -> Option<Self> {
        let half = size == 2
            && (resource.format.as_deref().is_some_and(|format| format.starts_with("R16G16_FLOAT"))
                || resource.stride == Some(4));
        let fallback = match (size, half) {
            (3, _) => 16,
            (_, true) => 4,
            _ => 8,
        };
        let stride = resource.stride.unwrap_or(fallback) as usize;
        let width = size * if half { 2 } else { 4 };
        ((width..=256).contains(&stride) && bytes > 0 && bytes % stride == 0)
            .then(|| Self { stride, half, count: bytes / stride })
    }
}

fn half_to_f32(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1. } else { 1. };
    let (exponent, fraction) = (i32::from(bits >> 10 & 0x1f), f32::from(bits & 0x3ff));
    sign * match exponent {
        0 => fraction * 2f32.powi(-24),
        0x1f if fraction == 0. => f32::INFINITY,
        0x1f => f32::NAN,
        _ => (1. + fraction / 1024.) * 2f32.powi(exponent - 15),
    }
}

/// The first `N` numbers of every row.
fn attributes<const N: usize>(bytes: &[u8], resource: &Resource, expected: Option<usize>) -> Result<Vec<[f32; N]>> {
    let rows = Rows::of(resource, N, bytes.len())
        .filter(|rows| expected.is_none_or(|count| count == rows.count))
        .ok_or_else(|| invalid(resource.path()))?;
    let mut values = Vec::with_capacity(rows.count);
    for row in bytes.chunks_exact(rows.stride) {
        let mut numbers = [0.; N];
        for (column, number) in numbers.iter_mut().enumerate() {
            *number = if rows.half {
                half_to_f32(u16::from_le_bytes([row[column * 2], row[column * 2 + 1]]))
            } else {
                let at = column * 4;
                f32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]])
            };
        }
        // NaN is not in the range either.
        if !numbers.iter().all(|number| number.abs() <= MAX_COORDINATE) {
            return Err(invalid(resource.path()));
        }
        values.push(numbers);
    }
    Ok(values)
}

fn index_width(resource: &Resource) -> Result<usize> {
    match resource.format.as_deref().filter(|format| !format.is_empty()) {
        Some("R16_UINT") => Some(2),
        Some("R32_UINT") => Some(4),
        Some(_) => None,
        None => Some(resource.stride.unwrap_or(4) as usize).filter(|width| matches!(width, 2 | 4)),
    }
    .ok_or_else(|| invalid(resource.path()))
}

/// Draws that share their buffers. They become one mesh.
struct Group {
    draws: Vec<Arc<Draw>>,
    uv: Option<Arc<Resource>>,
    shapes: Vec<ShapeSource>,
}

/// The files that decide which mesh a draw belongs to.
fn buffers(draw: &Draw) -> impl Eq + std::hash::Hash + use<> {
    (
        (draw.position.path().to_owned(), draw.position.stride),
        (draw.index.path().to_owned(), draw.index.stride, draw.index.format.clone()),
        draw.uv.as_ref().map(|uv| (uv.path().to_owned(), uv.stride, uv.format.clone())),
        draw.shapes.clone(),
    )
}

/// What a model may still take.
struct Limits {
    bytes: Budget,
    indices: Budget,
}

/// Reserves what reading a group takes. Fails when that is over the limit; texture coordinates and
/// shapes that do not fit are only left out.
fn plan(root: &Path, draws: Vec<Arc<Draw>>, with_shapes: bool, limits: &mut Limits, warnings: &mut Warnings) -> Result<Group> {
    let first = draws[0].clone();
    let size = |resource: &Resource| -> Result<u64> { Ok(fs::metadata(safe_file(resource.root(root), resource.path())?)?.len()) };
    let (positions, index) = (size(&first.position)?, size(&first.index)?);
    limits.bytes.reserve(positions + index)?;
    let uv = first.uv.clone().filter(|uv| {
        let fits = size(uv).and_then(|bytes| limits.bytes.reserve(bytes)).is_ok();
        if !fits {
            warnings.add(invalid(uv.path()).to_string());
        }
        fits
    });
    let available = index / index_width(&first.index)? as u64;
    limits.indices.reserve(draws.iter().map(|draw| draw.count.map_or(available, u64::from)).sum())?;
    let mut shapes = Vec::new();
    for shape in first.shapes.iter().filter(|_| with_shapes) {
        let bytes = size(&shape.target).and_then(|target| {
            let map = shape.map.as_deref().map(size).transpose()?.unwrap_or_default();
            // The difference to the base is as large as the base.
            Ok(target + map + positions)
        });
        match bytes.and_then(|bytes| limits.bytes.reserve(bytes)) {
            Ok(()) => shapes.push(shape.clone()),
            Err(_) => warnings.add(t!("mods.efmr3d.shapeFailed", name = shape.name)),
        }
    }
    Ok(Group { draws, uv, shapes })
}

/// A decoded mesh with the draw behind every part.
struct Decoded {
    mesh: Mesh,
    draws: Vec<Arc<Draw>>,
    warnings: Warnings,
}

fn decode(root: &Path, group: Group, cancel: &CancelToken) -> Result<Decoded> {
    cancel.check()?;
    let read = |resource: &Resource| -> Result<Vec<u8>> { Ok(fs::read(safe_file(resource.root(root), resource.path())?)?) };
    let mut warnings = Warnings::default();
    let first = &group.draws[0];
    let positions: Vec<[f32; 3]> = attributes(&read(&first.position)?, &first.position, None)?;
    let uvs = group.uv.as_ref().and_then(|uv| {
        let uvs = read(uv).and_then(|bytes| attributes::<2>(&bytes, uv, None));
        uvs.map_err(|_| warnings.add(invalid(uv.path()).to_string())).ok()
    });
    let (bytes, width) = (read(&first.index)?, index_width(&first.index)?);
    if bytes.len() % width != 0 {
        return Err(invalid(first.index.path()));
    }
    let mut mesh = Mesh {
        name: first.index.path().file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        normals: vec![[0.; 3]; positions.len()],
        positions,
        uvs,
        indices: Vec::new(),
        parts: Vec::new(),
        shapes: Vec::new(),
    };
    let mut draws = Vec::new();
    for draw in &group.draws {
        cancel.check()?;
        let offset = mesh.indices.len();
        if !push_indices(&mut mesh, draw, &bytes, width) {
            mesh.indices.truncate(offset);
            warnings.add(invalid(first.index.path()).to_string());
            continue;
        }
        // A range without a surface has nothing to show.
        let Some(bounds) = add_normals(&mesh.positions, &mesh.indices[offset..], &mut mesh.normals) else {
            mesh.indices.truncate(offset);
            continue;
        };
        mesh.parts.push(Part {
            name: if draw.title.is_empty() { mesh.name.clone() } else { draw.title.clone() },
            offset: offset as u32,
            count: (mesh.indices.len() - offset) as u32,
            bounds,
            lod: draw.lod,
            outfit: draw.outfit,
            guard: draw.guard.clone(),
            surface: draw.surface(),
            diffuse: None,
            normal: None,
            cutout: None,
            mask: None,
            mask_channel: draw.mask_channel,
            mask_inverted: draw.mask_inverted,
            opacity: draw.opacity,
        });
        draws.push(draw.clone());
    }
    // A patch may share a position stream whose last vertices belong exclusively to other draws.
    if let Some(uvs) = &mut mesh.uvs {
        if uvs.len() < mesh.positions.len() && mesh.indices.iter().any(|&i| i as usize >= uvs.len()) {
            if let Some(uv) = &group.uv {
                warnings.add(invalid(uv.path()).to_string());
            }
            mesh.uvs = None;
        } else {
            uvs.resize(mesh.positions.len(), [0.; 2]);
        }
    }
    for source in group.shapes.iter().filter(|_| !draws.is_empty()) {
        cancel.check()?;
        match shape(source, &mesh.positions, read) {
            Ok(shape) => mesh.shapes.extend(shape),
            Err(_) => warnings.add(t!("mods.efmr3d.shapeFailed", name = source.name)),
        }
    }
    Ok(Decoded { mesh, draws, warnings })
}

/// Visibility masks assign a bitset of covering garments to each skin triangle.
/// Group equal bitsets so changing a switch works without reading or rebuilding the buffers.
fn split_coverage(group: &mut Decoded, bytes: &[u8], tests: &std::collections::BTreeMap<usize, Arc<super::conditions::Condition>>) {
    use super::conditions::Condition;
    let masks = bytes.as_chunks::<8>().0;
    let mesh = &mut group.mesh;
    let mut parts = Vec::new();
    let mut draws = Vec::new();
    let mut indices = Vec::with_capacity(mesh.indices.len());
    for (part, draw) in mesh.parts.iter().zip(&group.draws) {
        let start = draw.first as usize / 3;
        let Some(bits) = masks.get(start..start + part.count as usize/3) else { return };
        let mut groups = std::collections::BTreeMap::<u64, Vec<u32>>::new();
        let range = part.offset as usize..(part.offset + part.count) as usize;
        for (mask, triangle) in bits.iter().zip(mesh.indices[range].chunks_exact(3)) {
            groups.entry(u64::from_le_bytes(*mask)).or_default().extend_from_slice(triangle);
            if groups.len() > 1024 { return; }
        }
        for (bits, tris) in groups {
            let mut sub = part.clone();
            sub.offset = indices.len() as u32;
            sub.count = tris.len() as u32;
            let hidden: Vec<_> = tests.iter().filter(|(bit, _)| bits & (1u64 << **bit) != 0)
                .map(|(_, test)| test.clone()).collect();
            if !hidden.is_empty() {
                let visible = Condition::Not(Arc::new(Condition::Any(hidden)));
                sub.guard = Arc::new(Condition::All(vec![sub.guard, Arc::new(visible)]));
            }
            parts.push(sub);
            draws.push(draw.clone());
            indices.extend(tris);
        }
    }
    mesh.parts = parts;
    mesh.indices = indices;
    group.draws = draws;
}

/// Appends the indices of a draw. False when its range or one of its vertices does not exist.
fn push_indices(mesh: &mut Mesh, draw: &Draw, bytes: &[u8], width: usize) -> bool {
    let count = draw.count.map_or(bytes.len() / width, |count| count as usize);
    let start = draw.first as usize;
    let vertices = mesh.positions.len() as i64;
    let Some(range) = bytes.get(start * width..(start + count) * width).filter(|_| count > 0 && count % 3 == 0) else {
        return false;
    };
    mesh.indices.reserve(count);
    for index in range.chunks_exact(width) {
        let index = match *index {
            [a, b] => u32::from(u16::from_le_bytes([a, b])),
            [a, b, c, d] => u32::from_le_bytes([a, b, c, d]),
            _ => return false,
        };
        let index = i64::from(index) + i64::from(draw.base);
        if !(0..vertices).contains(&index) {
            return false;
        }
        mesh.indices.push(index as u32);
    }
    true
}

/// A shape's file holds absolute positions. Nothing for one that moves no vertex.
fn shape(source: &ShapeSource, positions: &[[f32; 3]], read: impl Fn(&Resource) -> Result<Vec<u8>>) -> Result<Option<Shape>> {
    let expected = source.map.is_none().then_some(positions.len());
    let targets: Vec<[f32; 3]> = attributes(&read(&source.target)?, &source.target, expected)?;
    let difference = |vertex: usize, row: usize| -> Option<[f32; 3]> {
        let target = targets.get(row)?;
        Some([0, 1, 2].map(|axis| target[axis] - positions[vertex][axis]))
    };
    let delta: Option<Vec<_>> = match &source.map {
        None => (0..positions.len()).map(|vertex| difference(vertex, vertex)).collect(),
        Some(map) => {
            let rows = read(map)?;
            if rows.len() != positions.len() * 4 {
                return Err(invalid(map.path()));
            }
            rows.chunks_exact(4)
                .enumerate()
                .map(|(vertex, row)| match u32::from_le_bytes([row[0], row[1], row[2], row[3]]) {
                    UNMAPPED => Some([0.; 3]),
                    row => difference(vertex, row as usize),
                })
                .collect()
        }
    };
    let delta = delta.ok_or_else(|| invalid(source.map.as_ref().unwrap_or(&source.target).path()))?;
    let moves = delta.iter().any(|delta| *delta != [0.; 3]);
    Ok(moves.then(|| Shape { id: source.id.clone(), name: source.name.clone(), delta }))
}

/// What to read of a texture file.
enum Image {
    /// One mip level of a DDS file, taken as it is.
    Level { format: u32, width: u32, height: u32, offset: u64, bytes: u64, row_pitch: u32 },
    /// A DDS level without a small enough mip. One output pixel per 4 × 4 block.
    Blocks { source_format: u32, width: u32, height: u32, offset: u64, channels: u32 },
    /// A PNG or JPEG.
    Picture,
}

struct TexturePlan {
    file: PathBuf,
    label: String,
    image: Image,
}

const R8G8B8A8_UNORM: u32 = 28;
const R8G8_UNORM: u32 = 49;
const BC5_UNORM: u32 = 83;
const BC6H_UF16: u32 = 95;
const BC7_UNORM: u32 = 98;

/// The `DXGI_FORMAT` a level is uploaded as. Formats the materials of the game do not use are left out.
fn upload_format(format: &Format) -> Option<u32> {
    let plain = format.name.strip_suffix("_SRGB").unwrap_or(format.name);
    const USED: [&str; 11] = [
        "BC1_UNORM", "BC2_UNORM", "BC3_UNORM", "BC4_UNORM", "BC5_UNORM", "BC6H_UF16", "BC7_UNORM",
        "R8_UNORM", "R8G8B8A8_UNORM", "B8G8R8A8_UNORM", "B8G8R8X8_UNORM",
    ];
    if USED.contains(&plain) { Format::from_name(plain).map(|format| format.id) } else { None }
}

fn plan_texture(root: &Path, file: &Path, budget: &mut Budget) -> Result<TexturePlan> {
    let source = fs::File::open(safe_file(root, file)?)?;
    let size = source.metadata()?.len();
    if file.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("dds")) {
        return plan_level(file, source, size, budget);
    }
    let reader = image::ImageReader::new(std::io::BufReader::new(source)).with_guessed_format()?;
    let label = if reader.format() == Some(image::ImageFormat::Png) { "png" } else { "jpg" };
    let (width, height) = reader.into_dimensions().map_err(|_| invalid(file))?;
    if width.max(height) > MAX_SIZE || size > MAX_TEXTURE {
        return Err(limit());
    }
    let decoded = u64::from(width.min(SHOWN_SIZE)) * u64::from(height.min(SHOWN_SIZE)) * 4;
    budget.reserve(decoded.max(size))?;
    Ok(TexturePlan { file: file.to_owned(), label: label.to_owned(), image: Image::Picture })
}

/// Picks the level of a DDS file to show. It seeks to a useful one instead of reading the whole chain
/// of a 4K or 8K texture.
fn plan_level(file: &Path, mut source: fs::File, size: u64, budget: &mut Budget) -> Result<TexturePlan> {
    let mut head = Vec::with_capacity(formats::DDS_HEAD);
    source.by_ref().take(formats::DDS_HEAD as u64).read_to_end(&mut head)?;
    let header = formats::parse_dds(&head, size).ok().filter(|header| !header.truncated && header.faces == 1 && !header.is_layered());
    let header = header.ok_or_else(|| invalid(file))?;
    let format = header.format.ok_or_else(|| invalid(file))?;
    let upload = upload_format(format).ok_or_else(|| invalid(file))?;
    let (mut width, mut height) = (header.width, header.height);
    let mut offset = u64::from(header.header_bytes);
    for _ in 1..header.mips {
        if width.max(height) <= SHOWN_SIZE {
            break;
        }
        offset += format.level_bytes(width, height, 1);
        (width, height) = ((width / 2).max(1), (height / 2).max(1));
    }
    let bytes = format.level_bytes(width, height, 1);
    if width.max(height) > MAX_SIZE || bytes > MAX_TEXTURE {
        return Err(limit());
    }
    // The first level of a Direct3D texture has to end with a whole block.
    if format.is_blocks() && (width % 4 != 0 || height % 4 != 0) {
        return Err(invalid(file));
    }
    // At 4K, keeping BC7 costs the same as expanding a half-size mip to RGBA8. At 8K, a
    // missing mip would take 64 MiB for just one map, leaving little room for the outfit.
    let reduce = matches!(upload, BC5_UNORM | BC6H_UF16 | BC7_UNORM)
        && (width.max(height) > SHOWN_SIZE * 2 || (width.max(height) > SHOWN_SIZE && bytes > budget.0));
    let image = if reduce {
        let (width, height) = (width / 4, height / 4);
        let channels = if upload == BC5_UNORM { 2 } else { 4 };
        budget.reserve(u64::from(width * height * channels))?;
        Image::Blocks { source_format: upload, width, height, offset, channels }
    } else {
        budget.reserve(bytes)?;
        let rows = if format.is_blocks() { height.div_ceil(4) } else { height };
        let row_pitch = (bytes / u64::from(rows)) as u32;
        Image::Level { format: upload, width, height, offset, bytes, row_pitch }
    };
    Ok(TexturePlan { file: file.to_owned(), label: format.name.to_owned(), image })
}

/// A box filter over one compressed block. Work on stored channel values, including
/// alpha, just like the preview shader. Its unsigned float normal maps use 0 to 1.
fn block_pixel(format: u32, block: &[u8], pixel: &mut [u8]) {
    if format == BC6H_UF16 {
        let mut rgb = [0f32; 16 * 3];
        bcdec_rs::bc6h_float(block, &mut rgb, 12, false);
        for channel in 0..3 {
            let sum = rgb.chunks_exact(3).map(|sample| sample[channel]).sum::<f32>();
            pixel[channel] = (sum * (255. / 16.) + 0.5) as u8;
        }
        pixel[3] = 255;
        return;
    }
    let mut samples = [0; 16 * 4];
    if format == BC5_UNORM {
        bcdec_rs::bc5(block, &mut samples, 8, false);
    } else {
        bcdec_rs::bc7(block, &mut samples, 16);
    }
    let channels = pixel.len();
    for (channel, value) in pixel.iter_mut().enumerate() {
        let sum = (0..16).map(|i| u16::from(samples[i * channels + channel])).sum::<u16>();
        *value = ((sum + 8) / 16) as u8;
    }
}

fn load_texture(plan: &TexturePlan, cancel: &CancelToken) -> Result<Texture> {
    cancel.check()?;
    let (name, label) = (name_of(&plan.file), plan.label.clone());
    match plan.image {
        Image::Level { format, width, height, offset, bytes, row_pitch } => {
            let mut source = fs::File::open(&plan.file)?;
            source.seek(SeekFrom::Start(offset))?;
            let mut data = vec![0; bytes as usize];
            source.read_exact(&mut data)?;
            Ok(Texture { name, label, format, width, height, row_pitch, data })
        }
        Image::Blocks { source_format, width, height, offset, channels } => {
            let mut source = fs::File::open(&plan.file)?;
            source.seek(SeekFrom::Start(offset))?;
            let row_pitch = width * channels;
            let mut data = vec![0; (row_pitch * height) as usize];
            let mut blocks = vec![0; width as usize * 16];
            for row in data.chunks_exact_mut(row_pitch as usize) {
                cancel.check()?;
                source.read_exact(&mut blocks)?;
                for (block, pixel) in blocks.chunks_exact(16).zip(row.chunks_exact_mut(channels as usize)) {
                    block_pixel(source_format, block, pixel);
                }
            }
            let format = if channels == 2 { R8G8_UNORM } else { R8G8B8A8_UNORM };
            Ok(Texture { name, label, format, width, height, row_pitch, data })
        }
        Image::Picture => {
            let mut picture = image::ImageReader::open(&plan.file)?.with_guessed_format()?.decode()?;
            if picture.width().max(picture.height()) > SHOWN_SIZE {
                picture = picture.resize(SHOWN_SIZE, SHOWN_SIZE, image::imageops::FilterType::Triangle);
            }
            let picture = picture.into_rgba8();
            let (width, height) = picture.dimensions();
            let row_pitch = width * 4;
            Ok(Texture { name, label, format: R8G8B8A8_UNORM, width, height, row_pitch, data: picture.into_raw() })
        }
    }
}

fn texture_failed(file: &Path) -> String {
    t!("mods.efmr3d.textureFailed", file = name_of(file))
}

/// The textures of all parts, each file once.
struct Textures<'a> {
    root: &'a Path,
    budget: Budget,
    plans: Vec<TexturePlan>,
    by_file: HashMap<PathBuf, Option<usize>>,
}

impl Textures<'_> {
    fn add(&mut self, map: &Option<Arc<Resource>>, warnings: &mut Warnings) -> Option<usize> {
        let resource = map.as_ref()?;
        let file = resource.path();
        if let Some(known) = self.by_file.get(file) {
            return *known;
        }
        let index = match plan_texture(resource.root(self.root), file, &mut self.budget) {
            Ok(plan) => {
                self.plans.push(plan);
                Some(self.plans.len() - 1)
            }
            Err(_) => {
                warnings.add(texture_failed(file));
                None
            }
        };
        self.by_file.insert(file.to_owned(), index);
        index
    }

    /// Reads the files and tells where each plan ended up.
    fn load(self, warnings: &mut Warnings, cancel: &CancelToken) -> (Vec<Texture>, Vec<Option<usize>>) {
        let work = self.plans.iter().map(|plan| move || load_texture(plan, cancel)).collect();
        let mut textures = Vec::new();
        let places = (task::parallel(work, threads()).into_iter().zip(&self.plans))
            .map(|(result, plan)| match result {
                Ok(texture) => {
                    textures.push(texture);
                    Some(textures.len() - 1)
                }
                Err(_) => {
                    warnings.add(texture_failed(&plan.file));
                    None
                }
            })
            .collect();
        (textures, places)
    }
}

/// Reads one level of a model. A piece that cannot be read is left out with a warning; the call fails
/// when nothing is left.
pub(super) fn load(root: &Path, draws: &[Arc<Draw>], fitting: &fit::Sources, with_shapes: bool, cancel: &CancelToken) -> Result<Scene> {
    let mut warnings = Warnings::default();
    let mut groups: Vec<Vec<Arc<Draw>>> = Vec::new();
    let mut known = HashMap::new();
    for draw in draws {
        let group = *known.entry(buffers(draw)).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[group].push(draw.clone());
    }
    let mut limits = Limits { bytes: Budget(GEOMETRY_BUDGET), indices: Budget(MAX_INDICES) };
    let mut work = Vec::new();
    for draws in groups {
        match plan(root, draws, with_shapes || fitting.enabled(), &mut limits, &mut warnings) {
            Ok(group) => work.push(move || decode(root, group, cancel)),
            Err(error) => warnings.add(describe(&error)),
        }
    }
    let mut decoded = Vec::new();
    for result in task::parallel(work, threads()) {
        match result {
            Ok(result) => {
                result.warnings.0.iter().for_each(|warning| warnings.add(warning.clone()));
                if !result.draws.is_empty() {
                    decoded.push(result);
                }
            }
            Err(error) if is_canceled(&error) => return Err(error),
            Err(error) => warnings.add(describe(&error)),
        }
    }
    if decoded.is_empty() {
        bail!(warnings.0.into_iter().next().unwrap_or_else(|| t!("mods.efmr3d.noMesh")));
    }
    for group in &mut decoded {
        if let Some((path, tests)) = fitting.coverage.get(group.draws[0].index.path())
            && let Ok(file) = safe_file(root, path)
            && file.metadata().is_ok_and(|m| m.len() <= 32 << 20)
            && let Ok(bytes) = fs::read(file)
        {
            split_coverage(group, &bytes, tests);
        }
    }
    let mut textures = Textures { root, budget: Budget(TEXTURE_BUDGET), plans: Vec::new(), by_file: HashMap::new() };
    // Colour and coverage maps come before the optional normal maps, in case not everything fits.
    for normals in [false, true] {
        for Decoded { mesh, draws, .. } in decoded.iter_mut().filter(|item| item.mesh.uvs.is_some()) {
            for (part, draw) in mesh.parts.iter_mut().zip(&*draws) {
                if normals {
                    part.normal = textures.add(&draw.normal, &mut warnings);
                } else {
                    part.diffuse = textures.add(&draw.diffuse, &mut warnings);
                    part.cutout = textures.add(&draw.cutout, &mut warnings);
                    part.mask = textures.add(&draw.mask, &mut warnings);
                }
            }
        }
    }
    cancel.check()?;
    let (textures, places) = textures.load(&mut warnings, cancel);
    cancel.check()?;
    let paths: Vec<_> = decoded.iter().map(|item| item.draws[0].position.path().to_owned()).collect();
    let mut meshes: Vec<_> = decoded.into_iter().map(|item| item.mesh).collect();
    for part in meshes.iter_mut().flat_map(|mesh| &mut mesh.parts) {
        for map in [&mut part.diffuse, &mut part.normal, &mut part.cutout, &mut part.mask] {
            *map = map.and_then(|index| places[index]);
        }
    }
    let mut scene = Scene { meshes, textures, warnings: warnings.0, ..Default::default() };
    fitting.prepare(root, &paths, &mut scene, with_shapes, cancel)?;
    if !with_shapes {
        for mesh in &mut scene.meshes {
            mesh.shapes.clear();
        }
    }
    Ok(scene)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_dds_without_mips_costs_one_pixel_per_block() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("coat.dds");
        // Two rows of blocks. The first block on the second row is solid white (BC7 mode 6).
        let mut dds = vec![0u8; formats::DDS_HEAD + 8192 * 8];
        dds[..4].copy_from_slice(b"DDS ");
        dds[84..88].copy_from_slice(b"DX10");
        for (at, value) in [(4, 124u32), (12, 8), (16, 8192), (76, 32), (80, 4), (128, 99), (132, 3), (140, 1)] {
            dds[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        let second = formats::DDS_HEAD + 8192 * 4;
        dds[second..second + 16].fill(255);
        dds[second] = 0xc0;
        fs::write(&file, &dds).unwrap();
        let mut budget = Budget(2048 * 2 * 4);
        let plan = plan_level(&file, fs::File::open(&file).unwrap(), dds.len() as u64, &mut budget).unwrap();
        let map = load_texture(&plan, &CancelToken::new()).unwrap();
        assert_eq!(budget.0, 0);
        assert_eq!((map.width, map.height, map.format, map.row_pitch), (2048, 2, R8G8B8A8_UNORM, 8192));
        assert_eq!(&map.data[8192..8200], &[255, 255, 255, 255, 0, 0, 0, 0]);

        let mut rg = [0; 2];
        block_pixel(BC5_UNORM, &[0, 255, 0x49, 0x92, 0x24, 0, 0, 0, 33, 0, 0, 0, 0, 0, 0, 0], &mut rg);
        assert_eq!(rg, [128, 33]);
        let mut rgba = [0; 4];
        block_pixel(BC6H_UF16, &[0; 16], &mut rgba);
        assert_eq!(rgba, [0, 0, 0, 255]);
    }
}
