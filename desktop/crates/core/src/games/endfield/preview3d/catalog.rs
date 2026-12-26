//! Which models the scripts of a Mod draw, and with what.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    sync::{Arc, LazyLock},
};

use regex::Regex;

use super::conditions::{self, Condition, Values, identifier, is_lod, is_outfit, is_variable, local_name};
use super::{fit, scene::Surface};
use crate::{
    support::collate,
    mods::ini_files::{is_script_file, select_scripts},
    prelude::*,
    task::CancelToken,
};

const MAX_DEPTH: usize = 32;
const MAX_ENTRIES: usize = 100_000;
const MAX_SCRIPT: u64 = 12 << 20;
const MAX_SCRIPTS: u64 = 48 << 20;
const MAX_DRAWS: usize = 10_000;
const MAX_SHAPES: usize = 64;
/// The stride of positions the shapes of a loader work on: three coordinates and a weight.
const SHAPE_STRIDE: u32 = 16;

macro_rules! pattern {
    ($text:expr) => {{
        static PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).unwrap());
        &*PATTERN
    }};
}

mod bindings;
mod coverage;
mod defaults;
mod fitting;
mod reference;

pub(super) fn limit() -> Error {
    Error::msg(t!("mods.efmr3d.limit"))
}

/// How many files are read at once.
pub(super) fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |count| count.get()).clamp(1, 8)
}

/// A model with its draws by level of detail.
#[derive(Clone, Debug)]
pub(super) struct Model {
    pub name: String,
    pub levels: BTreeMap<i32, Vec<Arc<Draw>>>,
    /// Another set of a wardrobe that shares its body.
    alternate: bool,
}

/// A `[Resource…]` section.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Resource {
    name: String,
    pub file: Option<PathBuf>,
    /// Only resources from a local preview supplement can have a different root.
    preview_root: Option<Arc<PathBuf>>,
    /// 0 for one that is not a number.
    pub stride: Option<u32>,
    pub format: Option<String>,
}

impl Resource {
    /// The file, for a resource that is known to have one.
    pub fn path(&self) -> &Path {
        self.file.as_deref().unwrap_or(Path::new(""))
    }

    pub fn root<'a>(&'a self, package: &'a Path) -> &'a Path {
        self.preview_root.as_deref().map_or(package, PathBuf::as_path)
    }

    fn is_buffer(&self) -> bool {
        self.file.as_deref().is_some_and(|file| has_extension(file, BUFFERS))
    }

    fn is_texture(&self) -> bool {
        self.file.as_deref().is_some_and(|file| has_extension(file, TEXTURES))
    }

    /// What makes two buffers read the same.
    fn layout(&self) -> (Option<PathBuf>, Option<u32>, Option<String>) {
        (self.file.clone(), self.stride, self.format.clone())
    }
}

/// A stream of positions the loader blends over the base by the value of a variable.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct ShapeSource {
    pub id: String,
    pub name: String,
    pub target: Arc<Resource>,
    /// For a sparse shape: which row of the target each vertex takes.
    pub map: Option<Arc<Resource>>,
}

#[derive(Clone, Debug)]
pub(super) struct Draw {
    pub index: Arc<Resource>,
    pub position: Arc<Resource>,
    pub uv: Option<Arc<Resource>>,
    pub diffuse: Option<Arc<Resource>>,
    pub normal: Option<Arc<Resource>>,
    pub cutout: Option<Arc<Resource>>,
    pub mask: Option<Arc<Resource>>,
    pub mask_channel: u32,
    pub mask_inverted: bool,
    pub opacity: f32,
    pub shapes: Vec<ShapeSource>,
    /// Nothing for the whole buffer.
    pub count: Option<u32>,
    pub first: u32,
    pub base: i32,
    pub title: String,
    pub lod: i32,
    pub outfit: Option<i32>,
    pub guard: Arc<Condition>,
}

impl Draw {
    pub(super) fn surface(&self) -> Surface {
        let Some(map) = &self.diffuse else { return Surface::Standard };
        let name = format!("{} {}", map.name, label(map.path()));
        if pattern!(r"(?i)face(?:default|texture|diffuse)|\b(?:face|iris|eyes?)\b").is_match(&name) {
            Surface::Face
        } else if pattern!(r"(?i)skin|basebody").is_match(&name) {
            Surface::Skin
        } else if pattern!(r"(?i)hair|(?:^|\s)h[0-9]+$").is_match(&name) {
            Surface::Hair
        } else {
            Surface::Standard
        }
    }
}

const BUFFERS: &[&str] = &["buf", "ib", "vb", "bin", "vb0", "vb1"];
const TEXTURES: &[&str] = &["dds", "png", "jpg", "jpeg"];

fn has_extension(file: &Path, extensions: &[&str]) -> bool {
    file.extension().is_some_and(|found| extensions.iter().any(|extension| found.eq_ignore_ascii_case(extension)))
}

fn key(file: &Path) -> String {
    file.to_string_lossy().to_lowercase()
}

fn label(file: &Path) -> String {
    file.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// `Some(2)` for `Body_LOD2.ib`.
fn lod_of(text: &str) -> Option<i32> {
    pattern!(r"(?i)lod[_ -]?([0-9]+)").captures(text)?[1].parse().ok()
}

/// The path with links resolved, in the plain form.
pub(super) fn real_path(path: &Path) -> std::io::Result<PathBuf> {
    let real = fs::canonicalize(path)?;
    let text = real.to_string_lossy();
    Ok(match text.strip_prefix(r"\\?\UNC\") {
        Some(share) => PathBuf::from(format!(r"\\{share}")),
        None => text.strip_prefix(r"\\?\").map(PathBuf::from).unwrap_or(real),
    })
}

/// Refuses a file that became a link since the folder was listed.
pub(super) fn safe_file<'a>(root: &Path, file: &'a Path) -> Result<&'a Path> {
    let real = real_path(file)?;
    ensure!(paths::is_inside(&real, root) && paths::same(&real, file), t!("mods.efmr3d.unreadable"));
    Ok(file)
}

struct ScriptFiles {
    file: PathBuf,
    parts: Vec<PathBuf>,
}

/// Only files listed below the Mod can be referenced. A script may point to a parent folder, which is
/// useful within a Mod but must not open the rest of the library.
struct Listing {
    files: HashMap<String, PathBuf>,
    scripts: Vec<ScriptFiles>,
}

#[derive(Default)]
struct Walk {
    files: HashMap<String, PathBuf>,
    scripts: Vec<PathBuf>,
    /// Scripts of older EFMR packages by the INI file they stand in for.
    legacy: BTreeMap<String, PathBuf>,
    entries: usize,
    bytes: u64,
}

impl Walk {
    fn folder(&mut self, root: &Path, folder: &Path, depth: usize, cancel: &CancelToken) -> Result<()> {
        cancel.check()?;
        if depth > MAX_DEPTH {
            return Err(limit());
        }
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            self.entries += 1;
            if self.entries > MAX_ENTRIES {
                return Err(limit());
            }
            let (name, kind) = (entry.file_name(), entry.file_type()?);
            let name = name.to_string_lossy().to_lowercase();
            if name.starts_with("disabled") || name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            let file = entry.path();
            if kind.is_dir() {
                self.folder(root, &file, depth + 1, cancel)?;
                continue;
            }
            if has_extension(&file, BUFFERS) || has_extension(&file, TEXTURES) {
                self.files.insert(key(&file), file.clone());
            }
            let legacy = has_extension(&file, &["vkini"]);
            if !legacy && !is_script_file(&file) {
                continue;
            }
            let size = entry.metadata()?.len();
            self.bytes += size;
            if self.bytes > MAX_SCRIPTS || size > MAX_SCRIPT {
                return Err(limit());
            }
            if legacy {
                self.legacy.insert(key(&file.with_extension("ini")), file);
            } else {
                self.scripts.push(file);
            }
        }
        Ok(())
    }
}

fn discover(root: &Path, cancel: &CancelToken) -> Result<Listing> {
    let mut walk = Walk::default();
    walk.folder(root, root, 0, cancel)?;
    let Walk { files, scripts, mut legacy, .. } = walk;
    let mut selected: Vec<_> = select_scripts(&scripts)
        .into_iter()
        .map(|script| {
            let replacement = legacy.remove(&key(&script.logical));
            match replacement.filter(|_| script.parts.is_empty() && script.file == script.logical) {
                Some(file) => ScriptFiles { file, parts: Vec::new() },
                None => ScriptFiles { file: script.file, parts: script.parts },
            }
        })
        .collect();
    selected.extend(legacy.into_values().map(|file| ScriptFiles { file, parts: Vec::new() }));
    Ok(Listing { files, scripts: selected })
}

/// The resources of a script in the order they appear, by their name in lower case.
#[derive(Default)]
struct Resources {
    order: Vec<String>,
    by_name: HashMap<String, Arc<Resource>>,
}

impl Resources {
    fn get(&self, name: &str) -> Option<&Arc<Resource>> {
        self.by_name.get(name)
    }

    fn insert(&mut self, name: String, resource: Resource) {
        if self.by_name.insert(name.clone(), Arc::new(resource)).is_none() {
            self.order.push(name);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Field {
    Condition,
    Index,
    Position,
    Uv,
    Diffuse,
    /// Another way to bind the diffuse map.
    PixelTexture,
    Normal,
    Cutout,
    /// `material = clear`, `textures`, `effects`.
    Material,
    Draw,
    DrawTranslucent,
    Shape,
    ShapeSparse,
    Quantized,
    Run,
    Assignment,
    Fit,
    Coverage,
    Hash,
    IndexCount,
    Native,
}

impl Field {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "ib" => Self::Index,
            "vb0" => Self::Position,
            "vb1" => Self::Uv,
            "ps-t0" => Self::PixelTexture,
            "material" => Self::Material,
            "material.diffuse" => Self::Diffuse,
            "material.normal" => Self::Normal,
            "material.cutout" => Self::Cutout,
            "drawindexed" => Self::Draw,
            "drawindexed.translucent" => Self::DrawTranslucent,
            "shape" => Self::Shape,
            "shape.sparse" => Self::ShapeSparse,
            "shape.quantized" => Self::Quantized,
            "run" => Self::Run,
            "hash" => Self::Hash,
            "match_index_count" => Self::IndexCount,
            "$original_mesh" => Self::Native,
            _ => {
                let bound = pattern!(r"^resource\\.+\\materials\\current(diffuse|normal)$").captures(name)?;
                if &bound[1] == "diffuse" { Self::Diffuse } else { Self::Normal }
            }
        })
    }

    fn is_draw(self) -> bool {
        matches!(self, Self::Draw | Self::DrawTranslucent)
    }
}

#[derive(Clone, Debug)]
struct Command {
    field: Field,
    value: String,
}

struct Section {
    name: String,
    commands: Vec<Command>,
}

struct Script {
    file: PathBuf,
    /// Lower case, empty without one.
    namespace: String,
    /// What the script's own variables are named after.
    scope: String,
    resources: Resources,
    sections: Vec<Section>,
    declared: Values,
}

fn read_text(root: &Path, file: &Path) -> Result<String> {
    if !has_extension(file, &["ini", "vkini", "efvk", "efpart"]) {
        return Ok(String::new());
    }
    let bytes = fs::read(safe_file(root, file)?)?;
    let encoding = if bytes.starts_with(&[0xff, 0xfe]) { encoding_rs::UTF_16LE } else { encoding_rs::UTF_8 };
    Ok(encoding.decode_with_bom_removal(&bytes).0.into_owned())
}

/// Nothing for a script that is switched off.
fn parse(root: &Path, script: &ScriptFiles, files: &HashMap<String, PathBuf>) -> Result<Option<Script>> {
    enum At {
        Start,
        Resource(String, Resource),
        Section(Section),
    }
    let relative = script.file.strip_prefix(root).unwrap_or(&script.file).to_string_lossy().into_owned();
    let folder = script.file.parent().unwrap_or(root);
    let (mut namespace, mut resources, mut sections, mut declared) =
        (String::new(), Resources::default(), Vec::new(), Values::new());
    let mut at = At::Start;
    let mut finish = |at: At, resources: &mut Resources| match at {
        At::Start => {}
        At::Resource(name, resource) => resources.insert(name, resource),
        At::Section(section) => sections.push(section),
    };
    let texts =
        std::iter::once(&script.file).chain(&script.parts).map(|file| read_text(root, file)).collect::<Result<Vec<_>>>()?;
    for line in texts.iter().flat_map(|text| text.lines()) {
        let line = line.split(';').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')).filter(|name| !name.is_empty()) {
            let name = name.trim();
            let lower = name.to_lowercase();
            let next = if lower.starts_with("resource") {
                At::Resource(lower, Resource { name: name.to_owned(), ..Default::default() })
            } else {
                At::Section(Section { name: name.to_owned(), commands: Vec::new() })
            };
            finish(std::mem::replace(&mut at, next), &mut resources);
            continue;
        }
        let (field, value) = line.split_once('=').map(|(field, value)| (field.trim(), value.trim())).unwrap_or((line, "0"));
        let field = field.to_lowercase();
        match &mut at {
            At::Start => match field.as_str() {
                "namespace" => namespace = value.to_lowercase(),
                "condition" if value == "0" || value.eq_ignore_ascii_case("false") => return Ok(None),
                _ => {}
            },
            At::Resource(_, resource) => match field.as_str() {
                "filename" => {
                    let name = value.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')).unwrap_or(value);
                    if is_relative(name) {
                        resource.file = files.get(&key(&paths::resolve(folder.join(name)))).cloned();
                    }
                }
                "stride" => resource.stride = Some(value.parse().unwrap_or_default()),
                "format" => {
                    let format = value.to_uppercase();
                    resource.format = Some(format.strip_prefix("DXGI_FORMAT_").unwrap_or(&format).to_owned());
                }
                _ => {}
            },
            At::Section(section) => {
                let constant = section.name.eq_ignore_ascii_case("constants")
                    && pattern!(r"^global\s+(?:persist\s+)?\$[A-Za-z0-9_]+$").is_match(&field);
                if field == "cs" && {
                    let name = value.to_ascii_lowercase();
                    name.ends_with("legcontour.hlsl") || name.ends_with("clearanceunfoldapply.hlsl")
                }
                    || matches!(field.as_str(), "x78" | "y78" | "z78" | "w78" | "x79") && value.contains(" - ")
                    || matches!(field.as_str(), "x88" | "y88") && value.to_ascii_lowercase().ends_with("\\thigh")
                    || constant && matches!(field.split_whitespace().last(), Some("$thigh" | "$waist" | "$breast" | "$pregnant"))
                {
                    section.commands.push(Command { field: Field::Fit, value: line.to_owned() });
                }
                if value == "1" && pattern!(r"^[xyzw]1[45][0-9]$").is_match(&field) {
                    section.commands.push(Command { field: Field::Coverage, value: field.clone() });
                }
                if constant && let Some(value) = default_number(value) {
                    let scope = if namespace.is_empty() { &relative } else { &namespace };
                    let variable = field.split_whitespace().last().unwrap_or_default();
                    declared.entry(identifier(variable, scope)).or_insert(value);
                } else if pattern!(r"(?i)^(?:if|elif|else|endif)\b").is_match(line) {
                    section.commands.push(Command { field: Field::Condition, value: line.to_owned() });
                } else if let Some(field) = Field::parse(&field) {
                    section.commands.push(Command { field, value: value.to_owned() });
                } else if field.starts_with('$') && field.ends_with("_module_active") {
                    // A computed gate starts at zero until the outfit's CheckActive list runs.
                    let scope = if namespace.is_empty() { &relative } else { &namespace };
                    declared.remove(&identifier(&field, scope));
                } else if field.starts_with('$') && (field.ends_with("loaded") || field == "$connected" || field == "$body_draw")
                    || field.starts_with("resource") && value.to_ascii_lowercase().starts_with("ref resource")
                    || field.starts_with("commandlist\\")
                    || section.name.eq_ignore_ascii_case("CommandListSelectNativeSkin")
                    || section.name.eq_ignore_ascii_case("CommandListSelectNativeCoverage")
                    || field.ends_with("maskactive") && value.contains('+')
                {
                    section.commands.push(Command { field: Field::Assignment, value: line.to_owned() });
                }
            }
        }
    }
    finish(at, &mut resources);
    let scope = if namespace.is_empty() { relative } else { namespace.clone() };
    let mut script = Script { file: script.file.clone(), namespace, scope, resources, sections, declared };
    coverage::expand(&mut script);
    Ok(Some(script))
}

fn default_number(value: &str) -> Option<i32> {
    let number: f64 = value.parse().ok()?;
    (number.fract() == 0. && number.abs() <= 64.).then_some(number as i32)
}

/// Refuses drives, addresses, rooted paths, patterns and names built from variables.
fn is_relative(name: &str) -> bool {
    !name.is_empty() && !name.starts_with(['/', '\\']) && !name.contains([':', '$', '*', '?', '\0'])
}

/// Some authors write one draw after a complete if/else that picks the material. It counts as a draw in
/// each arm when all arms bind the same fields and hold nothing else. This matches the structure only,
/// it does not interpret command lists.
fn material_branches(commands: &[Command], scope: &str, defaults: &Values) -> Vec<Command> {
    let is = |command: Option<&Command>, text: &str| {
        command.is_some_and(|command| command.field == Field::Condition && command.value.eq_ignore_ascii_case(text))
    };
    let mut result = Vec::with_capacity(commands.len());
    let mut at = 0;
    while let Some(command) = commands.get(at) {
        let opens = command.field == Field::Condition
            && pattern!(r"(?i)^if\b").is_match(&command.value)
            && !pattern!(r"(?i)lod(?:_level)?\b").is_match(&command.value);
        if opens {
            let mut arms = vec![vec![command]];
            let mut end = at + 1;
            while let Some(command) = commands.get(end) {
                let binds = matches!(
                    command.field,
                    Field::Diffuse | Field::Normal | Field::Cutout | Field::PixelTexture | Field::Uv
                ) || command.field == Field::Material
                    && pattern!(r"(?i)^(textures|effects)$").is_match(&command.value);
                if command.field == Field::Condition && pattern!(r"(?i)^(elif|else)\b").is_match(&command.value) {
                    arms.push(vec![command]);
                } else if binds {
                    if let Some(arm) = arms.last_mut() {
                        arm.push(command);
                    }
                } else {
                    break;
                }
                end += 1;
            }
            let fields = |arm: &[&Command]| {
                let mut fields: Vec<_> = arm.iter().skip(1).map(|command| command.field).collect();
                fields.sort_unstable();
                fields
            };
            let first = fields(&arms[0]);
            // Some lists choose a palette once and then draw many parts using it. Keep the
            // declared colour instead of letting the last elif overwrite every earlier one.
            if arms.len() > 1 && is(commands.get(end), "endif") && first == [Field::Diffuse]
                && arms.iter().all(|arm| fields(arm) == first)
                && !commands.get(end + 1).is_some_and(|c| c.field.is_draw())
            {
                let selected = arms.iter().find(|arm| {
                    let Some((_, test)) = arm[0].value.split_once(char::is_whitespace) else { return false };
                    let Condition::Compare { operator: conditions::Operator::Equal, id, value, .. } =
                        conditions::parse(test.trim(), scope) else { return false };
                    defaults.get(id.as_ref()).copied().unwrap_or(0) == value
                });
                if let Some(arm) = selected {
                    result.push(arm[1].clone());
                    at = end + 1;
                    continue;
                }
            }
            let complete = arms.len() > 1 && is(arms.last().map(|arm| arm[0]), "else") && is(commands.get(end), "endif");
            if let Some(draw) = commands.get(end + 1).filter(|command| command.field.is_draw())
                && complete
                && !first.is_empty()
                && arms.iter().all(|arm| fields(arm) == first)
            {
                for arm in arms {
                    result.extend(arm.into_iter().cloned());
                    result.push(draw.clone());
                }
                result.push(commands[end].clone());
                at = end + 2;
                continue;
            }
        }
        result.push(command.clone());
        at += 1;
    }
    result
}

/// What `vb0` was bound to: the buffer, and the shapes when a recipe names them.
#[derive(Clone)]
struct Position {
    resource: Arc<Resource>,
    shapes: Option<Vec<ShapeSource>>,
}

struct UvBinding {
    uv: Option<Arc<Resource>>,
    /// The conditions around it that only ask for the level of detail.
    gates: Vec<Arc<Condition>>,
}

impl UvBinding {
    fn applies(&self, level: i32) -> bool {
        self.gates.iter().all(|gate| gate.by_lod(level) == Some(true))
    }
}

/// A draw as a script states it, before its level of detail is settled.
struct Found {
    draw: Draw,
    lod: Option<i32>,
    uvs: Option<Vec<UvBinding>>,
}

struct Collector<'a> {
    script: &'a Script,
    bindings: &'a bindings::Bindings<'a>,
    defaults: &'a Values,
    /// Results of shape recipes by the resource they write.
    outputs: HashMap<String, Position>,
    /// The recipe of a base file, nothing when there are several.
    by_base: HashMap<PathBuf, Option<Vec<ShapeSource>>>,
    bound: HashSet<PathBuf>,
}

impl<'a> Collector<'a> {
    fn resource(&self, value: &str) -> Option<Arc<Resource>> {
        let (owner, name) = self.bindings.reference(self.script, value)?;
        if name == "resourceindex" && owner.namespace.ends_with("\\visibility") &&
            owner.resources.get("resourcecoverage").is_some() {
            return find_file(&owner.resources, "resourceoriginal");
        }
        let mut resource = self.bindings.resolve(owner, &name)?;
        // The file behind a face recolour may only have a numeric component name.
        if name.starts_with("resourcevirtualface") && resource.name.to_lowercase() != name {
            Arc::make_mut(&mut resource).name = name;
        }
        Some(resource)
    }

    fn position(&self, value: &str) -> Option<Position> {
        let (owner, name) = self.bindings.reference(self.script, value)?;
        let table = &owner.resources;
        if std::ptr::eq(owner, self.script) && let Some(output) = self.outputs.get(&name) {
            return Some(output.clone());
        }
        // The immutable input of a generated ResourcePositionN or ResourceResultN is ResourceBaseN.
        let resource = find_file(table, &name).or_else(|| {
            let plain = plain_name(&name).replace("clothedposition", "position");
            let base = pattern!(r"(?:position|result)(_?[a-z]?[0-9]*)$").captures(&plain)?;
            let start = base.get(0)?.start();
            table.get(&format!("{}base{}", &plain[..start], &base[1])).cloned()
        })?;
        Some(Position { resource, shapes: None })
    }

    fn collect_shapes(&mut self) {
        for command in self.script.sections.iter().flat_map(|section| &section.commands) {
            if command.field == Field::Quantized {
                // Quantized deltas start at zero. The second argument is the untouched vertex buffer.
                let mut args = command.value.split(',').map(str::trim);
                if let (Some(output), Some(source)) = (args.next(), args.next())
                    && let Some(resource) = self.resource(source).filter(|r| r.is_buffer())
                {
                    self.outputs.insert(output.to_lowercase(), Position { resource, shapes: None });
                }
                continue;
            }
            let sparse = command.field == Field::ShapeSparse;
            if !sparse && command.field != Field::Shape {
                continue;
            }
            let words: Vec<_> = command.value.split(',').map(str::trim).collect();
            let step = if sparse { 3 } else { 2 };
            let [output, source, arguments @ ..] = words.as_slice() else { continue };
            if arguments.is_empty() || arguments.len() % step != 0 || arguments.len() > step * MAX_SHAPES {
                continue;
            }
            let Some(base) = self.resource(source).filter(|base| base.is_buffer() && base.stride == Some(SHAPE_STRIDE))
            else {
                continue;
            };
            let shapes: Vec<_> = arguments.chunks(step).filter_map(|item| self.shape(item)).collect();
            self.outputs
                .insert(output.to_lowercase(), Position { resource: base.clone(), shapes: Some(shapes.clone()) });
            // Some packs copy the result through a compute slot into a virtual buffer that shares the base's
            // file name. That link is only assumed when there is one recipe for the base.
            self.by_base.entry(base.path().to_owned()).and_modify(|known| *known = None).or_insert(Some(shapes));
        }
    }

    /// `[target, weight]`, or `[target, map, weight]` for a sparse shape.
    fn shape(&self, item: &[&str]) -> Option<ShapeSource> {
        let weight = item.last()?;
        let weight = pattern!(r"(?i)^proportion\(\s*(\$[^\s)]+)\s*\)$").captures(weight).map_or(*weight, |found| {
            found.get(1).map_or(*weight, |name| name.as_str())
        });
        let buffer = |value: &str| self.resource(value).filter(|resource| resource.is_buffer());
        let target = buffer(item[0]).filter(|target| target.stride == Some(SHAPE_STRIDE))?;
        let map = if item.len() == 3 {
            Some(buffer(item[1]).filter(|map| map.format.as_deref().is_none_or(|format| format.is_empty() || format == "R32_UINT"))?)
        } else {
            None
        };
        is_variable(weight).then(|| ShapeSource {
            id: identifier(weight, &self.script.scope),
            name: local_name(weight).to_owned(),
            target,
            map,
        })
    }

    fn collect_draws(&mut self, add: &mut impl FnMut(Found) -> Result<()>) -> Result<()> {
        for section in &self.script.sections {
            if section.commands.iter().any(|command| command.field.is_draw() || command.field == Field::Index) {
                let commands = self.bindings.commands(self.script, section)?;
                if commands.iter().any(|command| command.field.is_draw()) {
                    self.section(section, &commands, add)?;
                }
            }
        }
        self.named_sets(add)
    }

    fn section(&mut self, section: &Section, commands: &[Command], add: &mut impl FnMut(Found) -> Result<()>) -> Result<()> {
        let (mut position, mut index) = (None::<Position>, None::<Arc<Resource>>);
        let (mut diffuse, mut normal, mut cutout) = (None, None, None);
        let component = self.bindings.component(self.script, section);
        let mut face = None;
        let mut arms = Vec::new();
        let mut uvs: Vec<(Option<Arc<Resource>>, Vec<Arc<Condition>>)> = Vec::new();
        for Command { field, value } in material_branches(commands, &self.script.scope, self.defaults) {
            match field {
                Field::Condition => {
                    let line = self.bindings.pass_condition(self.script, &value);
                    conditions::branch(&mut arms, line, &self.script.scope);
                }
                Field::Index => {
                    index = self.resource(&value);
                    self.bound.extend(index.iter().filter_map(|index| index.file.clone()));
                }
                Field::Position => position = self.position(&value),
                Field::Uv => {
                    // SurfaceUV addresses the compute shader's tile. With the unmodified atlas
                    // the corresponding vertices keep their original UVs.
                    if value.eq_ignore_ascii_case("ResourceSurfaceUV") && !uvs.is_empty()
                        && commands.iter().any(|c| c.field == Field::Run && c.value.to_ascii_lowercase().ends_with("\\materials\\surface"))
                    {
                        continue;
                    }
                    let gates = arms.iter().map(|arm| arm.guard.clone()).filter(|guard| guard.by_lod(0).is_some());
                    uvs.push((self.resource(&value), gates.collect()));
                }
                Field::Diffuse | Field::PixelTexture => diffuse = self.resource(&value),
                Field::Normal => normal = self.resource(&value),
                Field::Cutout => cutout = self.resource(&value),
                Field::Material => {
                    let value = value.to_lowercase();
                    if matches!(value.as_str(), "clear" | "clear-textures") {
                        (diffuse, normal) = (None, None);
                    }
                    if matches!(value.as_str(), "clear" | "clear-effects") {
                        cutout = None;
                    }
                }
                Field::Shape | Field::ShapeSparse | Field::Run | Field::Fit | Field::Coverage | Field::Assignment | Field::Hash | Field::IndexCount | Field::Native | Field::Quantized => {}
                Field::Draw | Field::DrawTranslucent => {
                    let Some(position) = position.as_ref().filter(|position| position.resource.file.is_some()) else {
                        continue;
                    };
                    let (Some(index), Some(range)) = (&index, Range::parse(&value)) else { continue };
                    let Some(blend) = self.blend(field, &value) else { continue };
                    // A face tint can be optional. The untinted arm uses the game's original on
                    // exactly the same range. The package also has its unmodified colour map.
                    let geometry = (index.clone(), position.resource.clone(), range.count, range.first, range.base);
                    if let Some(map) = diffuse.as_ref().filter(|r| {
                        r.path().file_stem().is_some_and(|stem| stem.eq_ignore_ascii_case("FaceTextureDiffuse"))
                    }) {
                        face = Some((geometry.clone(), map.clone()));
                    }
                    let colour = diffuse.clone()
                        .or_else(|| face.as_ref().filter(|(key, _)| *key == geometry).map(|(_, map)| map.clone()))
                        .or_else(|| component.clone());
                    let guard = Arc::new(Condition::All(arms.iter().map(|arm| arm.guard.clone()).collect()));
                    let part = arms.last().and_then(|arm| match &*arm.test {
                        Condition::Compare { name, .. } if !name.to_lowercase().contains("lod") => Some(name.to_string()),
                        _ => None,
                    });
                    let title = part.unwrap_or_else(|| {
                        pattern!(r"(?i)^(commandlist|textureoverride|draw)+").replace(&section.name, "").into_owned()
                    });
                    let recipe = || self.by_base.get(position.resource.path()).cloned().flatten();
                    let shapes = position.shapes.clone().or_else(recipe).unwrap_or_default();
                    add(Found {
                        lod: guard.fixed_value(is_lod),
                        uvs: Some(uvs.iter().map(|(uv, gates)| UvBinding { uv: uv.clone(), gates: gates.clone() }).collect()),
                        draw: Draw {
                            index: index.clone(),
                            position: position.resource.clone(),
                            uv: None,
                            diffuse: colour,
                            normal: normal.clone(),
                            cutout: cutout.clone(),
                            mask: blend.mask,
                            mask_channel: blend.channel,
                            mask_inverted: blend.inverted,
                            opacity: blend.opacity,
                            shapes,
                            count: range.count,
                            first: range.first,
                            base: range.base,
                            title,
                            lod: 0,
                            outfit: guard.fixed_value(is_outfit),
                            guard,
                        },
                    })?;
                }
            }
        }
        Ok(())
    }

    /// How a draw is blended, nothing for arguments the preview cannot follow.
    fn blend(&self, field: Field, value: &str) -> Option<Blend> {
        let mut blend = Blend { opacity: 1., mask: None, channel: 3, inverted: false };
        if field == Field::Draw {
            return Some(blend);
        }
        let words: Vec<_> = value.split(',').map(str::trim).collect();
        if !matches!(words.len(), 4 | 7) || !pattern!(r"^(?:[0-9]+\.?[0-9]*|\.[0-9]+)$").is_match(words[3]) {
            return None;
        }
        blend.opacity = words[3].parse::<f32>().ok()?.min(1.);
        if blend.opacity == 0. {
            return None;
        }
        if let [mask, channel, inverted] = words[4..] {
            blend.mask = self.resource(mask);
            blend.channel = channel.parse().ok().filter(|channel| *channel <= 3)?;
            blend.inverted = match inverted {
                "0" => false,
                "1" => true,
                _ => return None,
            };
        }
        Some(blend)
    }

    /// A common split layout draws from a different file than the named buffers. Only buffers whose names
    /// match are put together, never an arbitrary position buffer of another component.
    fn named_sets(&self, add: &mut impl FnMut(Found) -> Result<()>) -> Result<()> {
        let resources = &self.script.resources;
        for name in &resources.order {
            let Some(index) = resources.get(name).filter(|index| index.file.is_some()) else { continue };
            let Some(found) = pattern!(r"(?:index|ib)([0-9]*)$").captures(name) else { continue };
            if self.bound.contains(index.path()) {
                continue;
            }
            let stem = &name[..found.get(0).map_or(0, |part| part.start())];
            let sibling = |role: &str| resources.get(&format!("{stem}{role}{}", &found[1])).cloned();
            let position = sibling("position").filter(|position| position.file.is_some()).or_else(|| sibling("base"));
            let Some(position) = position.filter(|position| position.file.is_some()) else { continue };
            add(Found {
                lod: None,
                uvs: None,
                draw: Draw {
                    title: label(index.path()),
                    index: index.clone(),
                    position,
                    uv: sibling("texcoord").or_else(|| sibling("uv")),
                    diffuse: sibling("diffuse"),
                    normal: None,
                    cutout: None,
                    mask: None,
                    mask_channel: 3,
                    mask_inverted: false,
                    opacity: 1.,
                    shapes: Vec::new(),
                    count: None,
                    first: 0,
                    base: 0,
                    lod: 0,
                    outfit: None,
                    guard: Arc::new(Condition::Known(true)),
                },
            })?;
        }
        Ok(())
    }
}

fn plain_name(name: &str) -> String {
    match name.strip_prefix("resourcevirtual") {
        Some(rest) => format!("resource{rest}"),
        None => name.to_owned(),
    }
}

fn find_file(table: &Resources, name: &str) -> Option<Arc<Resource>> {
    let with_file = |name: &str| table.get(name).filter(|resource| resource.file.is_some()).cloned();
    with_file(name).or_else(|| with_file(&plain_name(name)))
}

struct Blend {
    opacity: f32,
    mask: Option<Arc<Resource>>,
    channel: u32,
    inverted: bool,
}

struct Range {
    count: Option<u32>,
    first: u32,
    base: i32,
}

impl Range {
    /// `count, first, base` or `auto`. A draw whose numbers are computed is not shown.
    fn parse(value: &str) -> Option<Self> {
        if value.eq_ignore_ascii_case("auto") {
            return Some(Self { count: None, first: 0, base: 0 });
        }
        let range = pattern!(r"^([0-9]+)\s*,\s*([0-9]+)\s*,\s*(-?[0-9]+)\s*(?:,.*)?$").captures(value)?;
        Some(Self { count: Some(range[1].parse().ok()?), first: range[2].parse().ok()?, base: range[3].parse().ok()? })
    }
}

type Layout = (Option<PathBuf>, Option<u32>, Option<String>);

/// Another outfit can reuse the same range with another material or UV layout. Only draws that are the
/// same in all of this share one part.
#[derive(PartialEq, Eq, Hash)]
struct Identity {
    model: String,
    lod: i32,
    position: Layout,
    index: Layout,
    range: (Option<u32>, u32, i32),
    guard: Arc<Condition>,
    uv: Option<Layout>,
    maps: [Option<PathBuf>; 4],
    blend: (u32, u32, bool),
    shapes: Vec<(String, Option<PathBuf>, Option<PathBuf>)>,
}

impl Identity {
    fn of(model: &str, draw: &Draw) -> Self {
        let file = |resource: &Option<Arc<Resource>>| resource.as_ref().and_then(|resource| resource.file.clone());
        Self {
            model: model.to_owned(),
            lod: draw.lod,
            position: draw.position.layout(),
            index: draw.index.layout(),
            range: (draw.count, draw.first, draw.base),
            guard: draw.guard.clone(),
            uv: draw.uv.as_ref().map(|uv| uv.layout()),
            maps: [file(&draw.diffuse), file(&draw.normal), file(&draw.cutout), file(&draw.mask)],
            blend: (draw.opacity.to_bits(), draw.mask_channel, draw.mask_inverted),
            shapes: (draw.shapes.iter())
                .map(|shape| (shape.id.clone(), shape.target.file.clone(), file(&shape.map)))
                .collect(),
        }
    }
}

/// Reads the scripts of a Mod and lists the models they draw, the most likely one first.
/// `root` is a path from [`real_path`].
pub(super) fn catalog(root: &Path, loader: Option<&Path>, cancel: &CancelToken) -> Result<(Vec<Model>, Values, fit::Sources)> {
    let Listing { files, scripts } = discover(root, cancel)?;
    let read = scripts.iter().map(|script| {
        let files = &files;
        move || cancel.check().and_then(|()| parse(root, script, files))
    });
    let parsed: Vec<Option<Script>> = task::parallel(read.collect(), threads()).into_iter().collect::<Result<_>>()?;
    let parsed: Vec<Script> = parsed.into_iter().flatten().collect();
    let mut fitting = fitting::sources(root, &parsed);
    let declared = defaults::read(loader, &parsed, &mut fitting, cancel)?;
    let bindings = bindings::Bindings::new(&parsed);
    let mut models: Vec<Model> = Vec::new();
    let mut seen = HashSet::new();
    for script in &parsed {
        cancel.check()?;
        let file = script.file.strip_prefix(root).unwrap_or(&script.file).to_string_lossy().replace('\\', "/");
        let group = group_name(&file).unwrap_or_else(|| label(root));
        let mut collector =
            Collector { script, bindings: &bindings, defaults: &declared, outputs: HashMap::new(), by_base: HashMap::new(), bound: HashSet::new() };
        collector.collect_shapes();
        collector.collect_draws(&mut |Found { mut draw, lod, uvs }| {
            if !draw.position.is_buffer() || !draw.index.is_buffer() {
                return Ok(());
            }
            let index = draw.index.path().file_name().unwrap_or_default().to_string_lossy();
            draw.lod = lod
                .or_else(|| lod_of(&index))
                .or_else(|| lod_of(&draw.index.name))
                .or_else(|| lod_of(&file))
                .unwrap_or_default();
            if let Some(uvs) = uvs {
                draw.uv = uvs.into_iter().rev().find(|binding| binding.applies(draw.lod)).and_then(|binding| binding.uv);
            }
            draw.uv = draw.uv.filter(|uv| uv.is_buffer());
            for map in [&mut draw.diffuse, &mut draw.normal, &mut draw.cutout, &mut draw.mask] {
                *map = map.take().filter(|map| map.is_texture());
            }
            let name = match draw.outfit {
                Some(outfit) => format!("{group} · Outfit {outfit}"),
                None => group.clone(),
            };
            if !seen.insert(Identity::of(&name, &draw)) {
                return Ok(());
            }
            if seen.len() > MAX_DRAWS {
                return Err(limit());
            }
            let known = models.iter().position(|model| model.name == name).unwrap_or_else(|| {
                models.push(Model { name, levels: BTreeMap::new(), alternate: false });
                models.len() - 1
            });
            models[known].levels.entry(draw.lod).or_default().push(Arc::new(draw));
            Ok(())
        })?;
    }
    ensure!(!models.is_empty(), t!("mods.efmr3d.noMesh"));
    let mut models: Vec<_> = models.into_iter().flat_map(wardrobe).collect();
    models.sort_by(|a, b| rank(b).cmp(&rank(a)).then_with(|| collate::compare(&a.name, &b.name)));
    defaults::compose(&mut models, &declared, &parsed);
    reference::supplement(&parsed, &mut models);
    Ok((models, declared, fitting))
}

/// The script's path without its extension and without the level of detail in it.
fn group_name(file: &str) -> Option<String> {
    let name = pattern!(r"\.[^.]+$").replace(file, "");
    let name = pattern!(r"(?i)[_ -]?lod[_ -]?[0-9]+").replace_all(&name, "");
    let name = pattern!("/+").replace_all(&name, "/").trim_matches('/').to_owned();
    (!name.is_empty()).then_some(name)
}

/// The set a draw of a combined export belongs to, from the name of its diffuse map.
fn fabric(draw: &Draw) -> Option<&str> {
    let name = pattern!(r"(?i)^Resource([A-Za-z0-9_]+)Diffuse$").captures(&draw.diffuse.as_ref()?.name)?;
    name.get(1).map(|name| name.as_str())
}

/// Combined exports can pack a whole wardrobe into one index buffer. The character and each separately
/// named set must not all be shown at once. This takes the shared body, the character's own set and a
/// family of named alternatives.
fn wardrobe(model: Model) -> Vec<Model> {
    let stem = model.name.rsplit('/').next().unwrap_or_default().to_lowercase();
    let mut names: Vec<String> = Vec::new();
    for name in model.levels.values().flatten().filter_map(|draw| fabric(draw)) {
        if !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    }
    let is_own = |name: &str| name.to_lowercase().starts_with(&stem);
    if !names.iter().any(|name| name == "BaseBody") || !names.iter().any(|name| is_own(name)) {
        return vec![model];
    }
    // WinterA and WinterB are one set. The shared body and the character's own set have no name.
    let family = |name: Option<&str>| -> String {
        let Some(name) = name.filter(|name| *name != "BaseBody" && !is_own(name)) else { return String::new() };
        let pair = |own: char, other: char| {
            name.strip_suffix(own).filter(|stem| names.iter().any(|name| *name == format!("{stem}{other}")))
        };
        pair('A', 'B').or_else(|| pair('B', 'A')).unwrap_or(name).to_owned()
    };
    let mut sets: Vec<String> = Vec::new();
    for set in names.iter().map(|name| family(Some(name))).filter(|set| !set.is_empty()) {
        if !sets.contains(&set) {
            sets.push(set);
        }
    }
    if sets.len() < 3 || sets.len() > 32 {
        return vec![model];
    }
    let hair = format!("{stem}hair");
    std::iter::once(String::new())
        .chain(sets)
        .map(|set| {
            let levels = (model.levels.iter())
                .filter_map(|(lod, draws)| {
                    let belongs = |draw: &Arc<Draw>| family(fabric(draw)) == set;
                    let shared = |draw: &Arc<Draw>| {
                        fabric(draw).is_some_and(|name| name == "BaseBody" || name.to_lowercase() == hair)
                    };
                    let selected: Vec<_> =
                        draws.iter().filter(|draw| belongs(draw) || shared(draw)).cloned().collect();
                    selected.iter().any(belongs).then_some((*lod, selected))
                })
                .collect();
            let name = if set.is_empty() { model.name.clone() } else { format!("{} · {set}", model.name) };
            Model { name, levels, alternate: !set.is_empty() }
        })
        .filter(|model| !model.levels.is_empty())
        .collect()
}

/// Painted bodies first, then whatever has the most to show.
fn rank(model: &Model) -> usize {
    let Some(first) = model.levels.values().next() else { return 0 };
    let painted = first.iter().any(|draw| draw.diffuse.is_some() && draw.uv.is_some());
    // The regex crate has no look-ahead: "body" is told from the outfits named "base…" by hand.
    let words = pattern!(r"(?i)(?:^|[/_])(base[A-Za-z0-9_]*|body|skin|wardrobe|nativeoutfit)(?:[/_]|$)");
    let body = words.is_match(&model.name) && !pattern!(r"(?i)head|hair|aux|accessor|weapon").is_match(&model.name);
    let outfit = is_outfit_name(&model.name);
    usize::from(painted) * 100
        + if !body { 0 } else if outfit { 25 } else { 20 }
        + usize::from(!model.alternate) * 12
        + model.levels.len().min(8)
        + usize::from(first.len() > 1)
}

/// `wardrobe`, `nativeoutfit`, or a name that starts with `base` and does not go on with `body`.
fn is_outfit_name(name: &str) -> bool {
    static NAME: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
        fancy_regex::Regex::new(r"(?i)(?:^|[/_])(wardrobe|nativeoutfit|base(?!body)[A-Za-z0-9_]+)(?:[/_]|$)").unwrap()
    });
    NAME.is_match(name).unwrap_or_default()
}
