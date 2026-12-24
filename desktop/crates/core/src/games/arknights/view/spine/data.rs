//! Spine 3.8 skeletons as the tools export them: Spine JSON and a described atlas.
//!
//! Numbers are kept as the JSON has them and rounded to single precision where Spine's own
//! runtime works in it. A difference of one unit in the last place on a mirrored axis can turn
//! a limb the other way round.

use std::{
    collections::{HashMap, HashSet},
    fmt,
    sync::Arc,
};

use indexmap::IndexMap;
use serde::de::{self, Deserializer, MapAccess, SeqAccess, Visitor};

use crate::{games::arknights::preview::Role, prelude::*};

/// Rounds to single precision.
pub(super) fn single(value: f64) -> f64 {
    value as f32 as f64
}

pub(super) const PI: f64 = std::f32::consts::PI as f64;
/// One degree in single precision.
pub(super) const DEGREE: f64 = (std::f64::consts::PI / 180.) as f32 as f64;

pub(super) fn cos_degrees(degrees: f64) -> f64 {
    single(single(single(degrees) * DEGREE).cos())
}

pub(super) fn sin_degrees(degrees: f64) -> f64 {
    single(single(single(degrees) * DEGREE).sin())
}

/// `model.json`.
#[derive(Deserialize)]
pub(super) struct ModelFile {
    pub skeleton: SkeletonFile,
    #[serde(default)]
    pub role: Option<Role>,
    pub atlas: AtlasFile,
    /// What the game's camera shows of a moving illustration: left, bottom, right, top.
    #[serde(default)]
    pub view: Option<Vec<f64>>,
}

#[derive(Deserialize)]
pub(super) struct AtlasFile {
    pub pages: Vec<PageFile>,
    #[serde(default)]
    pub regions: Vec<RegionFile>,
}

#[derive(Deserialize)]
pub(super) struct PageFile {
    pub image: String,
    /// The size regions are measured in. The picture itself may be larger.
    #[serde(default)]
    pub width: f64,
    #[serde(default)]
    pub height: f64,
    /// The colours are not multiplied with their coverage yet.
    #[serde(default)]
    pub straight: bool,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RegionFile {
    pub name: String,
    pub page: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub original_width: f64,
    pub original_height: f64,
    pub offset_x: f64,
    pub offset_y: f64,
    #[serde(default)]
    pub rotate: Turn,
}

/// How a packer turned a region, counter-clockwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Turn {
    #[default]
    None,
    Quarter,
    Half,
    ThreeQuarters,
}

impl Turn {
    fn is_sideways(self) -> bool {
        matches!(self, Self::Quarter | Self::ThreeQuarters)
    }
}

impl<'de> Deserialize<'de> for Turn {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        Ok(match Value::deserialize(deserializer)?.as_f64() {
            Some(90.) => Self::Quarter,
            Some(180.) => Self::Half,
            Some(270.) => Self::ThreeQuarters,
            _ => Self::None,
        })
    }
}

/// A region with the size of its page.
#[derive(Clone)]
struct Region {
    file: RegionFile,
    page_width: f64,
    page_height: f64,
    /// Where samples may be taken, for figures whose sheets are packed tightly.
    bounds: [f32; 4],
}

/// No limit: every coordinate of the page is inside.
const UNBOUNDED: [f32; 4] = [-1., -1., 2., 2.];

struct Atlas {
    regions: HashMap<String, Region>,
}

impl Atlas {
    /// `sizes` are those of the pictures.
    fn new(file: AtlasFile, sizes: &[(u32, u32)], role: Option<Role>) -> Self {
        let mut regions = HashMap::new();
        for region in file.regions {
            let Some(page) = file.pages.get(region.page) else { continue };
            let (image_width, image_height) = sizes.get(region.page).map_or((0., 0.), |size| (size.0.into(), size.1.into()));
            let page_width = if page.width > 0. { page.width } else { image_width };
            let page_height = if page.height > 0. { page.height } else { image_height };
            let mut bounds = UNBOUNDED;
            if role.is_some_and(Role::is_chibi) && region.width > 0. && region.height > 0. && image_width > 0. {
                let turned = region.rotate.is_sideways();
                let width = if turned { region.height } else { region.width } / page_width;
                let height = if turned { region.width } else { region.height } / page_height;
                let (x, y) = (region.x / page_width, region.y / page_height);
                let (dx, dy) = (width.min(1. / image_width) / 2., height.min(1. / image_height) / 2.);
                bounds = [x + dx, y + dy, x + width - dx, y + height - dy].map(|value| value as f32);
            }
            regions.insert(region.name.clone(), Region { file: region, page_width, page_height, bounds });
        }
        Self { regions }
    }

    fn find(&self, name: &str) -> Option<&Region> {
        self.regions.get(name).or_else(|| self.regions.get(name.trim()))
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct SkeletonFile {
    bones: Vec<BoneFile>,
    slots: Vec<SlotFile>,
    ik: Vec<IkFile>,
    transform: Vec<TransformFile>,
    path: Vec<PathFile>,
    #[serde(deserialize_with = "skins")]
    skins: Vec<SkinFile>,
    animations: IndexMap<String, AnimationFile>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct BoneFile {
    name: String,
    parent: Option<String>,
    length: Option<f64>,
    x: Option<f64>,
    y: Option<f64>,
    rotation: Option<f64>,
    scale_x: Option<f64>,
    scale_y: Option<f64>,
    shear_x: Option<f64>,
    shear_y: Option<f64>,
    transform: Option<Inherit>,
    skin: Option<bool>,
}

/// What a bone takes over from its parent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Inherit {
    OnlyTranslation,
    NoRotationOrReflection,
    NoScale,
    NoScaleOrReflection,
    #[default]
    #[serde(other)]
    Normal,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct SlotFile {
    name: String,
    bone: String,
    color: Option<String>,
    dark: Option<String>,
    attachment: Option<String>,
    blend: Option<Blend>,
}

/// How a slot is laid over what is behind it. Colours are premultiplied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Blend {
    /// `source + target · (1 − source alpha)`
    #[default]
    Normal,
    /// `source + target`
    Additive,
    /// `source · target + target · (1 − source alpha)`
    Multiply,
    /// `source + target · (1 − source)`
    Screen,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct IkFile {
    name: String,
    order: Option<f64>,
    skin: Option<bool>,
    bones: Vec<String>,
    target: String,
    mix: Option<f64>,
    softness: Option<f64>,
    bend_positive: Option<bool>,
    compress: Option<bool>,
    stretch: Option<bool>,
    uniform: Option<bool>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct TransformFile {
    name: String,
    order: Option<f64>,
    skin: Option<bool>,
    bones: Vec<String>,
    target: String,
    local: Option<bool>,
    relative: Option<bool>,
    rotation: Option<f64>,
    x: Option<f64>,
    y: Option<f64>,
    scale_x: Option<f64>,
    scale_y: Option<f64>,
    shear_y: Option<f64>,
    rotate_mix: Option<f64>,
    translate_mix: Option<f64>,
    scale_mix: Option<f64>,
    shear_mix: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PathFile {
    name: String,
    order: Option<f64>,
    skin: Option<bool>,
    bones: Vec<String>,
    target: String,
    position_mode: Option<String>,
    spacing_mode: Option<String>,
    rotate_mode: Option<String>,
    rotation: Option<f64>,
    position: Option<f64>,
    spacing: Option<f64>,
    rotate_mix: Option<f64>,
    translate_mix: Option<f64>,
}

type AttachmentsFile = IndexMap<String, IndexMap<String, AttachmentFile>>;

#[derive(Default, Deserialize)]
#[serde(default)]
struct SkinFile {
    name: String,
    bones: Vec<String>,
    ik: Vec<String>,
    transform: Vec<String>,
    path: Vec<String>,
    attachments: AttachmentsFile,
}

/// Skins are a list since 3.8; earlier exports have an object of attachments by name.
fn skins<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Vec<SkinFile>, D::Error> {
    struct Skins;
    impl<'de> Visitor<'de> for Skins {
        type Value = Vec<SkinFile>;
        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("skins")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, sequence: A) -> std::result::Result<Self::Value, A::Error> {
            Vec::deserialize(de::value::SeqAccessDeserializer::new(sequence))
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Self::Value, A::Error> {
            let mut skins = Vec::new();
            while let Some((name, attachments)) = map.next_entry()? {
                skins.push(SkinFile { name, attachments, ..Default::default() });
            }
            Ok(skins)
        }
        fn visit_unit<E>(self) -> std::result::Result<Self::Value, E> {
            Ok(Vec::new())
        }
    }
    deserializer.deserialize_any(Skins)
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum AttachmentType {
    #[default]
    Region,
    Mesh,
    LinkedMesh,
    Path,
    Clipping,
    /// Bounding boxes and points do not draw.
    #[serde(other)]
    Hidden,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct AttachmentFile {
    r#type: Option<AttachmentType>,
    name: Option<String>,
    path: Option<String>,
    color: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
    rotation: Option<f64>,
    scale_x: Option<f64>,
    scale_y: Option<f64>,
    width: Option<f64>,
    height: Option<f64>,
    uvs: Vec<f32>,
    triangles: Vec<u16>,
    vertices: Vec<f64>,
    vertex_count: usize,
    parent: Option<String>,
    skin: Option<String>,
    deform: Option<bool>,
    closed: Option<bool>,
    constant_speed: Option<bool>,
    lengths: Vec<f32>,
    end: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct AnimationFile {
    slots: IndexMap<String, SlotTimelines>,
    bones: IndexMap<String, BoneTimelines>,
    ik: IndexMap<String, Vec<IkKey>>,
    transform: IndexMap<String, Vec<MixKey>>,
    #[serde(alias = "paths")]
    path: IndexMap<String, PathTimelines>,
    deform: IndexMap<String, IndexMap<String, IndexMap<String, Vec<DeformKey>>>>,
    #[serde(rename = "drawOrder", alias = "draworder")]
    draw_order: Vec<OrderKey>,
    events: Vec<EventKey>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct SlotTimelines {
    attachment: Vec<AttachmentKey>,
    color: Vec<ColorKey>,
    two_color: Vec<TwoColorKey>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BoneTimelines {
    rotate: Vec<RotateKey>,
    translate: Vec<VectorKey>,
    scale: Vec<VectorKey>,
    shear: Vec<VectorKey>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct PathTimelines {
    position: Vec<PathKey>,
    spacing: Vec<PathKey>,
    mix: Vec<MixKey>,
}

#[derive(Default)]
enum CurveFile {
    #[default]
    Linear,
    Stepped,
    /// All four values, or the first one with the others beside it.
    Bezier(Vec<f64>),
}

impl<'de> Deserialize<'de> for CurveFile {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct Curve;
        impl<'de> Visitor<'de> for Curve {
            type Value = CurveFile;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a curve")
            }
            fn visit_str<E>(self, text: &str) -> std::result::Result<Self::Value, E> {
                Ok(if text == "stepped" { CurveFile::Stepped } else { CurveFile::Linear })
            }
            fn visit_f64<E: de::Error>(self, value: f64) -> std::result::Result<Self::Value, E> {
                Ok(CurveFile::Bezier(vec![value]))
            }
            fn visit_u64<E: de::Error>(self, value: u64) -> std::result::Result<Self::Value, E> {
                self.visit_f64(value as f64)
            }
            fn visit_i64<E: de::Error>(self, value: i64) -> std::result::Result<Self::Value, E> {
                self.visit_f64(value as f64)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> std::result::Result<Self::Value, A::Error> {
                let mut values = Vec::with_capacity(4);
                while let Some(value) = sequence.next_element()? {
                    values.push(value);
                }
                Ok(CurveFile::Bezier(values))
            }
            fn visit_unit<E>(self) -> std::result::Result<Self::Value, E> {
                Ok(CurveFile::Linear)
            }
        }
        deserializer.deserialize_any(Curve)
    }
}

/// When a key is and how the values run on from it.
struct Key<'a> {
    time: Option<f64>,
    curve: &'a CurveFile,
    /// The last three values of a curve that is written as four numbers.
    rest: [Option<f64>; 3],
}

trait Keyed {
    fn key(&self) -> Key<'_>;
}

/// Keys with what is set at them. The common fields are written out in each: flattening them
/// would copy every number once more.
macro_rules! keys {
    ($($name:ident { $($field:ident: $kind:ty),* $(,)? })*) => {
        $(
            #[derive(Default, Deserialize)]
            #[serde(rename_all = "camelCase", default)]
            struct $name {
                time: Option<f64>,
                curve: CurveFile,
                c2: Option<f64>,
                c3: Option<f64>,
                c4: Option<f64>,
                $($field: $kind,)*
            }
            impl Keyed for $name {
                fn key(&self) -> Key<'_> {
                    Key { time: self.time, curve: &self.curve, rest: [self.c2, self.c3, self.c4] }
                }
            }
        )*
    };
}

keys! {
    AttachmentKey { name: Option<String> }
    ColorKey { color: Option<String> }
    TwoColorKey { light: Option<String>, dark: Option<String> }
    RotateKey { angle: Option<f64> }
    VectorKey { x: Option<f64>, y: Option<f64> }
    IkKey { mix: Option<f64>, softness: Option<f64>, bend_positive: Option<bool>, compress: Option<bool>, stretch: Option<bool> }
    MixKey { rotate_mix: Option<f64>, translate_mix: Option<f64>, scale_mix: Option<f64>, shear_mix: Option<f64> }
    PathKey { position: Option<f64>, spacing: Option<f64> }
    DeformKey { offset: Option<f64>, vertices: Vec<f32> }
    OrderKey { offsets: Option<Vec<OrderOffset>> }
}

#[derive(Deserialize)]
struct OrderOffset {
    slot: String,
    offset: i64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct EventKey {
    time: Option<f64>,
}

/// Bones, slots, looks and animations of a model. It does not change while it is played.
pub struct SkeletonData {
    pub(super) bones: Vec<BoneData>,
    pub(super) slots: Vec<SlotData>,
    pub(super) constraints: Vec<ConstraintData>,
    pub(super) attachments: Vec<Attachment>,
    pub(super) skins: Vec<Skin>,
    pub(super) default_skin: Option<usize>,
    pub(super) animations: Vec<Animation>,
    /// Names of regions the atlas does not have.
    pub(super) missing_regions: HashSet<String>,
}

pub(super) struct BoneData {
    pub name: String,
    pub parent: Option<usize>,
    pub length: f64,
    pub pose: Pose,
    pub inherit: Inherit,
    pub skin_required: bool,
}

/// A bone relative to its parent.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Pose {
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub shear_x: f64,
    pub shear_y: f64,
}

pub(super) struct SlotData {
    pub name: String,
    pub bone: usize,
    pub color: [f64; 4],
    pub dark: Option<[f64; 3]>,
    /// The attachment of the default skin the slot starts with.
    pub attachment: Option<usize>,
    pub blend: Blend,
}

pub(super) struct ConstraintData {
    pub name: String,
    pub order: f64,
    pub skin_required: bool,
    pub bones: Vec<usize>,
    /// A bone, for a path the slot that holds it.
    pub target: usize,
    pub kind: ConstraintKind,
    pub setup: Mix,
}

pub(super) enum ConstraintKind {
    Ik { uniform: bool },
    Transform(TransformData),
    Path(PathData),
}

pub(super) struct TransformData {
    pub local: bool,
    pub relative: bool,
    pub rotation: f64,
    pub x: f64,
    pub y: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub shear_y: f64,
}

pub(super) struct PathData {
    pub percent_position: bool,
    pub spacing: Spacing,
    pub rotate: PathRotate,
    pub rotation: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Spacing {
    Length,
    Fixed,
    Percent,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PathRotate {
    Tangent,
    Chain,
    ChainScale,
}

/// What animations change about constraints. Each kind uses some of the fields.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Mix {
    /// The strength of an IK constraint.
    pub mix: f64,
    pub softness: f64,
    pub bend: f64,
    pub compress: bool,
    pub stretch: bool,
    pub rotate: f64,
    pub translate: f64,
    pub scale: f64,
    pub shear: f64,
    pub position: f64,
    pub spacing: f64,
}

pub(super) struct Skin {
    pub name: String,
    /// By slot and name, in the order of the file.
    pub attachments: IndexMap<(usize, String), usize>,
    /// Names of the bones and constraints that work only in this skin.
    pub bones: HashSet<String>,
    pub constraints: HashSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shape {
    Region,
    Mesh,
    Path,
    Clipping,
}

pub(super) struct Attachment {
    pub shape: Shape,
    pub color: [f64; 4],
    pub page: Option<PageRegion>,
    /// Corners of a region around its bone: bottom left, top left, top right, bottom right.
    pub corners: [f32; 8],
    pub uvs: Vec<f32>,
    pub triangles: Arc<[u16]>,
    pub vertices: Vertices,
    /// The attachment whose deform keys also move this one.
    pub deform_of: Option<usize>,
    pub closed: bool,
    pub constant_speed: bool,
    pub lengths: Vec<f32>,
    /// The slot a clipping ends after.
    pub end: Option<usize>,
}

#[derive(Clone, Copy)]
pub(super) struct PageRegion {
    pub page: usize,
    pub bounds: [f32; 4],
}

/// Points around one bone as x and y, or around several as x, y and weight.
#[derive(Clone, Default)]
pub(super) struct Vertices {
    /// For each point the number of its bones and their indexes.
    pub bones: Option<Arc<[u32]>>,
    pub values: Arc<[f32]>,
    /// Coordinates in the world: two for each point.
    pub length: usize,
}

pub(super) struct Animation {
    pub name: String,
    pub duration: f64,
    pub timelines: Vec<Timeline>,
}

pub(super) struct Timeline {
    pub times: Vec<f64>,
    curves: Vec<Curve>,
    beziers: Vec<[f32; 18]>,
    pub keys: Keys,
}

#[derive(Clone, Copy)]
enum Curve {
    Linear,
    Stepped,
    Bezier(usize),
}

/// What a timeline sets, one entry for each time.
pub(super) enum Keys {
    Attachment { slot: usize, names: Vec<Option<usize>> },
    Color { slot: usize, colors: Vec<[f64; 4]> },
    TwoColor { slot: usize, colors: Vec<([f64; 4], [f64; 3])> },
    Rotate { bone: usize, angles: Vec<f64> },
    Translate { bone: usize, values: Vec<[f64; 2]> },
    Scale { bone: usize, values: Vec<[f64; 2]> },
    Shear { bone: usize, values: Vec<[f64; 2]> },
    Deform { slot: usize, attachment: usize, length: usize, vertices: Vec<f32> },
    Constraint { constraint: usize, field: ConstraintField, values: Vec<Mix> },
    Order(Vec<Option<Vec<usize>>>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ConstraintField {
    Ik,
    Transform,
    PathPosition,
    PathSpacing,
    PathMix,
}

/// Two keys and how far the time is from one to the other.
#[derive(Clone, Copy)]
pub(super) struct Sample {
    pub from: usize,
    pub to: usize,
    pub percent: f64,
}

impl Timeline {
    /// The last key at or before `time`. Some exports append a second run of attachment keys, so
    /// every kind of timeline uses the same search.
    pub fn key_before(&self, time: f64) -> Option<usize> {
        let last = self.times.len() - 1;
        if time < self.times[0] {
            return None;
        }
        if time >= self.times[last] {
            return Some(last);
        }
        let (mut low, mut high) = (0, last - 1);
        while low < high {
            let middle = (low + high) / 2;
            if self.times[middle + 1] <= time { low = middle + 1 } else { high = middle }
        }
        Some(low)
    }

    pub fn sample(&self, time: f64) -> Option<Sample> {
        let from = self.key_before(time)?;
        let to = from + 1;
        let Some(next) = self.times.get(to) else { return Some(Sample { from, to: from, percent: 0. }) };
        let length = single(self.times[from] - next);
        let percent = single(1. - single(single(time - next) / if length == 0. { -1. } else { length }));
        let percent = match self.curves[from] {
            Curve::Linear => percent,
            Curve::Stepped => 0.,
            Curve::Bezier(at) => bezier(&self.beziers[at], percent),
        };
        Some(Sample { from, to, percent })
    }
}

/// Spine 3.8 follows ten straight segments, even for very steep curves. The exact cubic gives
/// other poses near a key.
fn bezier_points(from: [f64; 2], to: [f64; 2]) -> [f32; 18] {
    const THIRD: f64 = (1. / 6.) as f32 as f64;
    const THREE_TENTHS: f64 = 0.3 as f32 as f64;
    let mut points = [0.; 18];
    for axis in 0..2 {
        let (start, end) = (from[axis], to[axis]);
        let second = single(single(-2. * start + end) * single(0.03));
        let third = single(single(single(single(start - end) * 3.) + 1.) * single(0.006));
        let mut acceleration = single(second * 2. + third);
        let mut velocity = single(single(single(start * THREE_TENTHS) + second) + single(third * THIRD));
        let mut value = velocity;
        for at in (axis..18).step_by(2) {
            points[at] = value as f32;
            velocity = single(velocity + acceleration);
            acceleration = single(acceleration + third);
            value = single(value + velocity);
        }
    }
    points
}

fn bezier(points: &[f32; 18], percent: f64) -> f64 {
    let (mut x, mut y) = (0., 0.);
    for point in points.chunks_exact(2) {
        let (next_x, next_y) = (f64::from(point[0]), f64::from(point[1]));
        if next_x >= percent {
            return if next_x == x { y } else { y + (next_y - y) * (percent - x) / (next_x - x) };
        }
        (x, y) = (next_x, next_y);
    }
    y + (1. - y) * (percent - x) / (1. - x)
}

/// `rrggbbaa`, opaque white when missing.
fn color(text: Option<&str>) -> [f64; 4] {
    let text = text.filter(|text| !text.is_empty()).unwrap_or("ffffffff");
    std::array::from_fn(|at| {
        let digits = [0, 1].map(|digit| text.as_bytes().get(at * 2 + digit).map_or('f', |byte| char::from(*byte)));
        let digits = digits.map(|digit| digit.to_digit(16).unwrap_or_default());
        f64::from(digits[0] * 16 + digits[1]) / 255.
    })
}

fn dark(text: Option<&str>) -> [f64; 3] {
    let [red, green, blue, _] = color(text);
    [red, green, blue]
}

/// Points as one number list: x and y each, or the number of bones and for each bone its index,
/// x, y and weight.
fn read_vertices(values: &[f64], points: usize) -> Result<Vertices> {
    if values.len() == points * 2 {
        return Ok(Vertices { bones: None, values: values.iter().map(|value| *value as f32).collect(), length: points * 2 });
    }
    let (mut bones, mut weighted) = (Vec::new(), Vec::new());
    let mut rest = values;
    while let [count, tail @ ..] = rest {
        let count = *count as usize;
        ensure!(tail.len() >= count * 4, "Vertices are cut short");
        bones.push(count as u32);
        for entry in tail[..count * 4].chunks_exact(4) {
            bones.push(entry[0] as u32);
            weighted.extend(entry[1..].iter().map(|value| *value as f32));
        }
        rest = &tail[count * 4..];
    }
    Ok(Vertices { bones: Some(bones.into()), values: weighted.into(), length: points * 2 })
}

impl Region {
    fn page(&self) -> PageRegion {
        PageRegion { page: self.file.page, bounds: self.bounds }
    }

    /// The corners of a region attachment around its bone.
    fn corners(region: Option<&Self>, file: &AttachmentFile) -> [f32; 8] {
        let (width, height) = (file.width.unwrap_or(32.), file.height.unwrap_or(32.));
        let (scale_x, scale_y) = (file.scale_x.unwrap_or(1.), file.scale_y.unwrap_or(1.));
        let own = region.map(|region| &region.file);
        let (region_width, region_height) = own.map_or((width, height), |own| (own.width, own.height));
        let (original_width, original_height) = own.map_or((width, height), |own| (own.original_width, own.original_height));
        let (offset_x, offset_y) = own.map_or((0., 0.), |own| (own.offset_x, own.offset_y));
        let region_scale_x = width / original_width * scale_x;
        let region_scale_y = height / original_height * scale_y;
        let left = -width / 2. * scale_x + offset_x * region_scale_x;
        let bottom = -height / 2. * scale_y + offset_y * region_scale_y;
        let (right, top) = (left + region_width * region_scale_x, bottom + region_height * region_scale_y);
        let rotation = file.rotation.unwrap_or(0.);
        let (cos, sin) = (cos_degrees(rotation), sin_degrees(rotation));
        let (x, y) = (file.x.unwrap_or(0.), file.y.unwrap_or(0.));
        let mut corners = [0.; 8];
        for (corner, (px, py)) in corners.chunks_exact_mut(2).zip([(left, bottom), (left, top), (right, top), (right, bottom)]) {
            corner[0] = (px * cos - py * sin + x) as f32;
            corner[1] = (px * sin + py * cos + y) as f32;
        }
        corners
    }

    /// Texture coordinates of [`Region::corners`]. A packer may lay a region on its side.
    fn corner_uvs(&self) -> [f32; 8] {
        let own = &self.file;
        let (across, down) = if own.rotate.is_sideways() { (own.height, own.width) } else { (own.width, own.height) };
        let (u, v) = (own.x / self.page_width, own.y / self.page_height);
        let (u2, v2) = ((own.x + across) / self.page_width, (own.y + down) / self.page_height);
        match own.rotate {
            Turn::None => [u, v2, u, v, u2, v, u2, v2],
            Turn::Quarter => [u2, v2, u, v2, u, v, u2, v],
            Turn::Half => [u2, v, u2, v2, u, v2, u, v],
            Turn::ThreeQuarters => [u, v, u2, v, u2, v2, u, v2],
        }
        .map(|value| value as f32)
    }

    /// Coordinates within the region before it was trimmed and packed, as coordinates of the page.
    fn mesh_uvs(&self, own: &[f32]) -> Vec<f32> {
        let file = &self.file;
        let (width, height) = (file.original_width, file.original_height);
        let trim_right = width - file.offset_x - file.width;
        let trim_top = height - file.offset_y - file.height;
        let across = |value: f64| value / self.page_width;
        let down = |value: f64| value / self.page_height;
        own.chunks_exact(2)
            .flat_map(|point| {
                let (x, y) = (f64::from(point[0]), f64::from(point[1]));
                match file.rotate {
                    Turn::None => [
                        across(file.x - file.offset_x) + x * across(width),
                        down(file.y - trim_top) + y * down(height),
                    ],
                    Turn::Quarter => [
                        across(file.x - trim_top) + y * across(height),
                        down(file.y - trim_right) + (1. - x) * down(width),
                    ],
                    Turn::Half => [
                        across(file.x - trim_right) + (1. - x) * across(width),
                        down(file.y - file.offset_y) + (1. - y) * down(height),
                    ],
                    Turn::ThreeQuarters => [
                        across(file.x - file.offset_y) + (1. - y) * across(height),
                        down(file.y - file.offset_x) + x * down(width),
                    ],
                }
            })
            .map(|value| value as f32)
            .collect()
    }
}

/// A mesh drawn with the points of another one.
struct Linked {
    attachment: usize,
    slot: usize,
    texture: String,
    parent: String,
    parent_skin: Option<String>,
    inherit_deform: bool,
}

/// Turns names into indexes.
struct Reader {
    atlas: Atlas,
    bones: HashMap<String, usize>,
    slots: HashMap<String, usize>,
    attachments: Vec<Attachment>,
    /// Texture coordinates of meshes as the file has them, by attachment.
    mesh_uvs: HashMap<usize, Vec<f32>>,
    linked: Vec<Linked>,
    missing_regions: HashSet<String>,
}

const BROKEN: &str = "Invalid skeleton references";

impl Reader {
    fn bone(&self, name: &str) -> Result<usize> {
        self.bones.get(name).copied().context(BROKEN)
    }

    fn skin(&mut self, file: &SkinFile) -> Result<Skin> {
        let mut attachments = IndexMap::new();
        for (slot, entries) in &file.attachments {
            let slot = *self.slots.get(slot).context("Skin names a missing slot")?;
            for (key, value) in entries {
                if let Some(attachment) = self.attachment(slot, key, value)? {
                    attachments.insert((slot, key.clone()), attachment);
                }
            }
        }
        let constraints = [&file.ik, &file.transform, &file.path].into_iter().flatten().cloned().collect();
        Ok(Skin { name: file.name.clone(), attachments, bones: file.bones.iter().cloned().collect(), constraints })
    }

    fn attachment(&mut self, slot: usize, key: &str, file: &AttachmentFile) -> Result<Option<usize>> {
        let id = self.attachments.len();
        let kind = file.r#type.unwrap_or_default();
        let shape = match kind {
            AttachmentType::Region => Shape::Region,
            AttachmentType::Mesh | AttachmentType::LinkedMesh => Shape::Mesh,
            AttachmentType::Path => Shape::Path,
            AttachmentType::Clipping => Shape::Clipping,
            AttachmentType::Hidden => return Ok(None),
        };
        let mut attachment = Attachment {
            shape,
            color: color(file.color.as_deref()),
            page: None,
            corners: [0.; 8],
            uvs: Vec::new(),
            triangles: file.triangles.as_slice().into(),
            vertices: Vertices::default(),
            deform_of: (shape != Shape::Region).then_some(id),
            closed: file.closed.unwrap_or(false),
            constant_speed: file.constant_speed.unwrap_or(true),
            lengths: file.lengths.clone(),
            end: file.end.as_ref().and_then(|end| self.slots.get(end).copied()),
        };
        let texture =
            [&file.path, &file.name].into_iter().flatten().find(|name| !name.is_empty()).map_or(key, String::as_str);
        if matches!(shape, Shape::Region | Shape::Mesh) {
            attachment.page = self.atlas.find(texture).map(Region::page);
            if attachment.page.is_none() {
                self.missing_regions.insert(texture.to_owned());
            }
        }
        match kind {
            AttachmentType::Region => {
                let region = self.atlas.find(texture);
                attachment.corners = Region::corners(region, file);
                attachment.uvs = region.map_or([0.; 8], Region::corner_uvs).into();
            }
            AttachmentType::LinkedMesh => self.linked.push(Linked {
                attachment: id,
                slot,
                texture: texture.to_owned(),
                parent: file.parent.clone().unwrap_or_default(),
                parent_skin: file.skin.clone().filter(|skin| !skin.is_empty()),
                inherit_deform: file.deform.unwrap_or(true),
            }),
            AttachmentType::Mesh => {
                attachment.vertices = read_vertices(&file.vertices, file.uvs.len() / 2)?;
                attachment.uvs = self.page_uvs(texture, &file.uvs);
                self.mesh_uvs.insert(id, file.uvs.clone());
            }
            _ => attachment.vertices = read_vertices(&file.vertices, file.vertex_count)?,
        }
        self.attachments.push(attachment);
        Ok(Some(id))
    }

    fn page_uvs(&self, texture: &str, own: &[f32]) -> Vec<f32> {
        self.atlas.find(texture).map_or_else(|| vec![0.; own.len()], |region| region.mesh_uvs(own))
    }

    /// Gives linked meshes the points of their parents, which may be linked themselves.
    fn link(&mut self, skins: &[Skin], default_skin: Option<usize>) -> Result<()> {
        const ORPHAN: &str = "Linked mesh without parent";
        let mut waiting = std::mem::take(&mut self.linked);
        while !waiting.is_empty() {
            let open: HashSet<usize> = waiting.iter().map(|mesh| mesh.attachment).collect();
            let count = waiting.len();
            let mut left = Vec::new();
            for mesh in waiting {
                let owner = match &mesh.parent_skin {
                    Some(name) => skins.iter().find(|skin| skin.name == *name),
                    None => default_skin.map(|at| &skins[at]),
                };
                let own = owner.context(ORPHAN)?.attachments.get(&(mesh.slot, mesh.parent.clone())).copied();
                let parent = own.context(ORPHAN)?;
                if open.contains(&parent) {
                    left.push(mesh);
                    continue;
                }
                let uvs = self.mesh_uvs.get(&parent).context(ORPHAN)?.clone();
                let page_uvs = self.page_uvs(&mesh.texture, &uvs);
                let source = &self.attachments[parent];
                let (vertices, triangles) = (source.vertices.clone(), source.triangles.clone());
                let deform_of = if mesh.inherit_deform { source.deform_of } else { Some(mesh.attachment) };
                let attachment = &mut self.attachments[mesh.attachment];
                attachment.vertices = vertices;
                attachment.triangles = triangles;
                attachment.uvs = page_uvs;
                attachment.deform_of = deform_of;
                self.mesh_uvs.insert(mesh.attachment, uvs);
            }
            ensure!(left.len() < count, ORPHAN);
            waiting = left;
        }
        Ok(())
    }

    fn constraints(&self, file: &SkeletonFile) -> Result<Vec<ConstraintData>> {
        let bones = |names: &[String]| names.iter().map(|name| self.bone(name)).collect::<Result<Vec<_>>>();
        let mut constraints = Vec::with_capacity(file.ik.len() + file.transform.len() + file.path.len());
        for item in &file.ik {
            constraints.push(ConstraintData {
                name: item.name.clone(),
                order: item.order.unwrap_or(0.),
                skin_required: item.skin.unwrap_or(false),
                bones: bones(&item.bones)?,
                target: self.bone(&item.target)?,
                kind: ConstraintKind::Ik { uniform: item.uniform.unwrap_or(false) },
                setup: ik_mix(item.mix, item.softness, item.bend_positive, item.compress, item.stretch),
            });
        }
        for item in &file.transform {
            constraints.push(ConstraintData {
                name: item.name.clone(),
                order: item.order.unwrap_or(0.),
                skin_required: item.skin.unwrap_or(false),
                bones: bones(&item.bones)?,
                target: self.bone(&item.target)?,
                kind: ConstraintKind::Transform(TransformData {
                    local: item.local.unwrap_or(false),
                    relative: item.relative.unwrap_or(false),
                    rotation: item.rotation.unwrap_or(0.),
                    x: item.x.unwrap_or(0.),
                    y: item.y.unwrap_or(0.),
                    scale_x: item.scale_x.unwrap_or(0.),
                    scale_y: item.scale_y.unwrap_or(0.),
                    shear_y: item.shear_y.unwrap_or(0.),
                }),
                setup: Mix {
                    rotate: item.rotate_mix.unwrap_or(1.),
                    translate: item.translate_mix.unwrap_or(1.),
                    scale: item.scale_mix.unwrap_or(1.),
                    shear: item.shear_mix.unwrap_or(1.),
                    ..Mix::default()
                },
            });
        }
        for item in &file.path {
            constraints.push(ConstraintData {
                name: item.name.clone(),
                order: item.order.unwrap_or(0.),
                skin_required: item.skin.unwrap_or(false),
                bones: bones(&item.bones)?,
                target: self.slots.get(&item.target).copied().context(BROKEN)?,
                kind: ConstraintKind::Path(PathData {
                    percent_position: matches!(item.position_mode.as_deref(), None | Some("percent" | "")),
                    spacing: match item.spacing_mode.as_deref() {
                        None | Some("length" | "") => Spacing::Length,
                        Some("percent") => Spacing::Percent,
                        Some(_) => Spacing::Fixed,
                    },
                    rotate: match item.rotate_mode.as_deref() {
                        None | Some("tangent" | "") => PathRotate::Tangent,
                        Some("chainScale") => PathRotate::ChainScale,
                        Some(_) => PathRotate::Chain,
                    },
                    rotation: item.rotation.unwrap_or(0.),
                }),
                setup: Mix {
                    position: item.position.unwrap_or(0.),
                    spacing: item.spacing.unwrap_or(0.),
                    rotate: item.rotate_mix.unwrap_or(1.),
                    translate: item.translate_mix.unwrap_or(1.),
                    ..Mix::default()
                },
            });
        }
        Ok(constraints)
    }

    fn animation(&self, name: String, file: AnimationFile, skeleton: &SkeletonData) -> Result<Animation> {
        let mut animation = Animation { name, duration: 0., timelines: Vec::new() };
        for (slot, entries) in &file.slots {
            let Some(&slot) = self.slots.get(slot) else { continue };
            animation.add(&entries.attachment, |keys| {
                let names = keys.iter().map(|key| skeleton.default_attachment(slot, key.name.as_deref()));
                Keys::Attachment { slot, names: names.collect() }
            });
            animation.add(&entries.color, |keys| Keys::Color {
                slot,
                colors: keys.iter().map(|key| color(key.color.as_deref())).collect(),
            });
            animation.add(&entries.two_color, |keys| Keys::TwoColor {
                slot,
                colors: keys.iter().map(|key| (color(key.light.as_deref()), dark(key.dark.as_deref()))).collect(),
            });
        }
        for (bone, entries) in &file.bones {
            let Some(&bone) = self.bones.get(bone) else { continue };
            let vectors = |keys: &[VectorKey], rest: f64| -> Vec<[f64; 2]> {
                keys.iter().map(|key| [key.x.unwrap_or(rest), key.y.unwrap_or(rest)]).collect()
            };
            animation.add(&entries.rotate, |keys| Keys::Rotate {
                bone,
                angles: keys.iter().map(|key| key.angle.unwrap_or(0.)).collect(),
            });
            animation.add(&entries.translate, |keys| Keys::Translate { bone, values: vectors(keys, 0.) });
            animation.add(&entries.scale, |keys| Keys::Scale { bone, values: vectors(keys, 1.) });
            animation.add(&entries.shear, |keys| Keys::Shear { bone, values: vectors(keys, 0.) });
        }
        self.constraint_timelines(&mut animation, &file, skeleton);
        self.deform_timelines(&mut animation, &file, skeleton);
        let orders = file.draw_order.iter().map(|key| self.draw_order(key)).collect::<Result<Vec<_>>>()?;
        animation.add(&file.draw_order, |_| Keys::Order(orders));
        for event in &file.events {
            animation.duration = animation.duration.max(event.time.unwrap_or(0.));
        }
        Ok(animation)
    }

    fn constraint_timelines(&self, animation: &mut Animation, file: &AnimationFile, skeleton: &SkeletonData) {
        let find = |name: &str, wanted: fn(&ConstraintKind) -> bool| {
            skeleton.constraints.iter().position(|constraint| constraint.name == name && wanted(&constraint.kind))
        };
        let mixes = |keys: &[MixKey]| -> Vec<Mix> {
            keys.iter()
                .map(|key| Mix {
                    rotate: key.rotate_mix.unwrap_or(1.),
                    translate: key.translate_mix.unwrap_or(1.),
                    scale: key.scale_mix.unwrap_or(1.),
                    shear: key.shear_mix.unwrap_or(1.),
                    ..Mix::default()
                })
                .collect()
        };
        for (name, keys) in &file.ik {
            let Some(constraint) = find(name, |kind| matches!(kind, ConstraintKind::Ik { .. })) else { continue };
            animation.add(keys, |keys| {
                let values = keys
                    .iter()
                    .map(|key| ik_mix(key.mix, key.softness, key.bend_positive, key.compress, key.stretch));
                Keys::Constraint { constraint, field: ConstraintField::Ik, values: values.collect() }
            });
        }
        for (name, keys) in &file.transform {
            let Some(constraint) = find(name, |kind| matches!(kind, ConstraintKind::Transform(_))) else { continue };
            animation.add(keys, |keys| Keys::Constraint {
                constraint,
                field: ConstraintField::Transform,
                values: mixes(keys),
            });
        }
        for (name, entries) in &file.path {
            let Some(constraint) = find(name, |kind| matches!(kind, ConstraintKind::Path(_))) else { continue };
            animation.add(&entries.position, |keys| {
                let values = keys.iter().map(|key| Mix { position: key.position.unwrap_or(0.), ..Mix::default() });
                Keys::Constraint { constraint, field: ConstraintField::PathPosition, values: values.collect() }
            });
            animation.add(&entries.spacing, |keys| {
                let values = keys.iter().map(|key| Mix { spacing: key.spacing.unwrap_or(0.), ..Mix::default() });
                Keys::Constraint { constraint, field: ConstraintField::PathSpacing, values: values.collect() }
            });
            animation.add(&entries.mix, |keys| Keys::Constraint {
                constraint,
                field: ConstraintField::PathMix,
                values: mixes(keys),
            });
        }
    }

    fn deform_timelines(&self, animation: &mut Animation, file: &AnimationFile, skeleton: &SkeletonData) {
        for (skin, slots) in &file.deform {
            let Some(skin) = skeleton.skins.iter().find(|own| own.name == *skin) else { continue };
            for (slot, entries) in slots {
                let Some(&slot) = self.slots.get(slot) else { continue };
                for (key, keys) in entries {
                    let Some(&attachment) = skin.attachments.get(&(slot, key.clone())) else { continue };
                    if skeleton.attachments[attachment].shape == Shape::Region {
                        continue;
                    }
                    let own = &skeleton.attachments[attachment].vertices;
                    let length = own.deform_length();
                    animation.add(keys, |keys| {
                        let mut vertices = vec![0f32; length * keys.len()];
                        for (key, points) in keys.iter().zip(vertices.chunks_exact_mut(length.max(1))) {
                            let from = (key.offset.unwrap_or(0.) as usize).min(length);
                            for (point, value) in points[from..].iter_mut().zip(&key.vertices) {
                                *point = *value;
                            }
                            // Around one bone a key holds the points themselves, around several
                            // how far each is moved.
                            if own.bones.is_none() {
                                for (point, setup) in points.iter_mut().zip(own.values.iter()) {
                                    *point += *setup;
                                }
                            }
                        }
                        Keys::Deform { slot, attachment, length, vertices }
                    });
                }
            }
        }
    }

    /// The slots from back to front at a key, nothing for the order of the skeleton.
    fn draw_order(&self, key: &OrderKey) -> Result<Option<Vec<usize>>> {
        let Some(offsets) = &key.offsets else { return Ok(None) };
        let count = self.slots.len();
        let mut order = vec![None; count];
        let mut unchanged = Vec::new();
        let mut original = 0;
        for change in offsets {
            let slot = *self.slots.get(&change.slot).context("Draw order names a missing slot")?;
            ensure!(original <= slot, "Draw order is not sorted");
            unchanged.extend(original..slot);
            let place = usize::try_from(slot as i64 + change.offset).ok().and_then(|place| order.get_mut(place));
            *place.context("Draw order is out of range")? = Some(slot);
            original = slot + 1;
        }
        unchanged.extend(original..count);
        let mut unchanged = unchanged.into_iter();
        Ok(Some(order.into_iter().map(|slot| slot.or_else(|| unchanged.next()).unwrap_or_default()).collect()))
    }
}

fn ik_mix(
    mix: Option<f64>,
    softness: Option<f64>,
    bend_positive: Option<bool>,
    compress: Option<bool>,
    stretch: Option<bool>,
) -> Mix {
    Mix {
        mix: mix.unwrap_or(1.),
        softness: softness.unwrap_or(0.),
        bend: if bend_positive == Some(false) { -1. } else { 1. },
        compress: compress.unwrap_or(false),
        stretch: stretch.unwrap_or(false),
        ..Mix::default()
    }
}

impl Vertices {
    /// The numbers a deform key holds: x and y for each point and bone.
    pub fn deform_length(&self) -> usize {
        if self.bones.is_some() { self.values.len() / 3 * 2 } else { self.values.len() }
    }
}

impl Animation {
    fn add<K: Keyed>(&mut self, keys: &[K], build: impl FnOnce(&[K]) -> Keys) {
        let Some(last) = keys.last() else { return };
        self.duration = self.duration.max(last.key().time.unwrap_or(0.));
        let mut beziers = Vec::new();
        let curves = keys
            .iter()
            .map(|key| {
                let key = key.key();
                match key.curve {
                    CurveFile::Linear => Curve::Linear,
                    CurveFile::Stepped => Curve::Stepped,
                    CurveFile::Bezier(values) => {
                        let first = values.first().copied().unwrap_or(0.);
                        let [y1, x2, y2] = match values[..] {
                            [_, y1, x2, y2, ..] => [y1, x2, y2],
                            _ => [key.rest[0].unwrap_or(0.), key.rest[1].unwrap_or(1.), key.rest[2].unwrap_or(1.)],
                        };
                        beziers.push(bezier_points([first, y1], [x2, y2]));
                        Curve::Bezier(beziers.len() - 1)
                    }
                }
            })
            .collect();
        let times = keys.iter().map(|key| key.key().time.unwrap_or(0.)).collect();
        self.timelines.push(Timeline { times, curves, beziers, keys: build(keys) });
    }
}

/// JavaScript lists keys that are whole numbers first, and animations are shown in the order it
/// lists them.
fn listed_order<T>(entries: IndexMap<String, T>) -> Vec<(String, T)> {
    let number = |key: &str| key.parse::<u32>().ok().filter(|number| number.to_string() == key);
    let mut entries: Vec<_> = entries.into_iter().collect();
    entries.sort_by_key(|(key, _)| number(key).map_or(u64::MAX, u64::from));
    entries
}

impl SkeletonData {
    /// `sizes` are those of the pictures of the pages.
    pub(super) fn new(
        mut file: SkeletonFile,
        atlas: AtlasFile,
        sizes: &[(u32, u32)],
        role: Option<Role>,
    ) -> Result<Self> {
        let mut reader = Reader {
            atlas: Atlas::new(atlas, sizes, role),
            bones: file.bones.iter().enumerate().map(|(at, bone)| (bone.name.clone(), at)).collect(),
            slots: file.slots.iter().enumerate().map(|(at, slot)| (slot.name.clone(), at)).collect(),
            attachments: Vec::new(),
            mesh_uvs: HashMap::new(),
            linked: Vec::new(),
            missing_regions: HashSet::new(),
        };
        let bones = file.bones.iter().enumerate().map(|(at, bone)| {
            let parent = bone.parent.as_deref().filter(|name| !name.is_empty());
            let parent = parent.map(|name| reader.bone(name)).transpose()?;
            // Bones are built and posed in this order.
            ensure!(parent.is_none_or(|parent| parent < at), BROKEN);
            Ok(BoneData {
                name: bone.name.clone(),
                parent,
                length: bone.length.unwrap_or(0.),
                pose: Pose {
                    x: bone.x.unwrap_or(0.),
                    y: bone.y.unwrap_or(0.),
                    rotation: bone.rotation.unwrap_or(0.),
                    scale_x: bone.scale_x.unwrap_or(1.),
                    scale_y: bone.scale_y.unwrap_or(1.),
                    shear_x: bone.shear_x.unwrap_or(0.),
                    shear_y: bone.shear_y.unwrap_or(0.),
                },
                inherit: bone.transform.unwrap_or_default(),
                skin_required: bone.skin.unwrap_or(false),
            })
        });
        let bones = bones.collect::<Result<Vec<_>>>()?;
        let constraints = reader.constraints(&file)?;
        let skins = file.skins.iter().map(|skin| reader.skin(skin)).collect::<Result<Vec<_>>>()?;
        let default_skin = skins.iter().position(|skin| skin.name == "default");
        reader.link(&skins, default_skin)?;
        let mut data = Self {
            bones,
            slots: Vec::with_capacity(file.slots.len()),
            constraints,
            attachments: std::mem::take(&mut reader.attachments),
            skins,
            default_skin,
            animations: Vec::with_capacity(file.animations.len()),
            missing_regions: std::mem::take(&mut reader.missing_regions),
        };
        for (at, slot) in file.slots.iter().enumerate() {
            data.slots.push(SlotData {
                name: slot.name.clone(),
                bone: reader.bone(&slot.bone)?,
                color: color(slot.color.as_deref()),
                dark: slot.dark.as_deref().filter(|text| !text.is_empty()).map(|text| dark(Some(text))),
                attachment: data.default_attachment(at, slot.attachment.as_deref()),
                blend: slot.blend.unwrap_or_default(),
            });
        }
        for (name, animation) in listed_order(std::mem::take(&mut file.animations)) {
            data.animations.push(reader.animation(name, animation, &data)?);
        }
        Ok(data)
    }

    /// Models are shown in their default skin.
    fn default_attachment(&self, slot: usize, name: Option<&str>) -> Option<usize> {
        self.skins[self.default_skin?].attachments.get(&(slot, name?.to_owned())).copied()
    }
}
