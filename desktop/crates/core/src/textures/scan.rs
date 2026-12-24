//! Reads the texture headers of a game's Mods and estimates what the referenced ones take on the
//! graphics card. Nothing here writes.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs, io,
    sync::{Arc, LazyLock, Mutex, PoisonError},
    time::{Instant, SystemTime},
};

use regex::Regex;

pub use super::formats::TextureKind;
use super::{
    entries::{MANIFEST, parse_file, scripts_for},
    formats::{Format, FormatKind, Header, HeaderError, full_chain, read_header, texture_bytes},
    references::{LoadedScript, Script, judge},
};
use crate::{install::mi_forks::RuntimeBackend, prelude::*};

const LARGE_EDGE: u32 = 8192;
/// Normal maps and the like are marked from this size.
const ROLE_LIMIT: u32 = 4096;
const UNCOMPRESSED_BYTES: u64 = 4 << 20;
const MIN_MIP_EDGE: u32 = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    /// The Mods that load at the next launch.
    #[default]
    Enabled,
    All,
}

/// The kinds of change the user can switch off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Steps {
    pub compress: bool,
    pub downscale: bool,
    pub mips: bool,
}

impl Default for Steps {
    fn default() -> Self {
        Self { compress: true, downscale: true, mips: true }
    }
}

/// Why a texture is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flag {
    Huge,
    NoMips,
    Uncompressed,
    Oversized,
}

impl Flag {
    pub const ALL: [Self; 4] = [Self::Huge, Self::NoMips, Self::Uncompressed, Self::Oversized];

    pub fn label(self) -> String {
        t!(match self {
            Self::Huge => "settings.textures.flags.huge",
            Self::NoMips => "settings.textures.flags.noMips",
            Self::Uncompressed => "settings.textures.flags.uncompressed",
            Self::Oversized => "settings.textures.flags.oversized",
        })
    }
}

/// Why a texture is not converted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    NothingToDo,
    NotDds,
    Layered,
    Precision,
    BlockSize,
    UnsupportedFormat,
    Truncated,
    Uncertain,
    Unreferenced,
    Pinned,
    DataUse,
    DataName,
    Unused,
    ReplacementPackage,
}

impl Reason {
    pub fn label(self) -> String {
        t!(match self {
            Self::NothingToDo => "settings.textures.reasons.nothingToDo",
            Self::NotDds => "settings.textures.reasons.notDds",
            Self::Layered => "settings.textures.reasons.layered",
            Self::Precision => "settings.textures.reasons.precision",
            Self::BlockSize => "settings.textures.reasons.blockSize",
            Self::UnsupportedFormat => "settings.textures.reasons.unsupportedFormat",
            Self::Truncated => "settings.textures.reasons.truncated",
            Self::Uncertain => "settings.textures.reasons.uncertain",
            Self::Unreferenced => "settings.textures.reasons.unreferenced",
            Self::Pinned => "settings.textures.reasons.pinned",
            Self::DataUse => "settings.textures.reasons.dataUse",
            Self::DataName => "settings.textures.reasons.dataName",
            Self::Unused => "settings.textures.reasons.unused",
            Self::ReplacementPackage => "settings.textures.reasons.replacementPackage",
        })
    }
}

/// What a conversion produces. `format` is the DXGI name without its prefix.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub mips: u32,
}

/// What becomes of a texture with a choice of steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Nothing when it stays as it is.
    pub plan: Option<Plan>,
    /// Bytes less on the graphics card, negative when added mip levels cost more than is saved.
    pub saving: i64,
    pub reason: Option<Reason>,
}

/// What a file name says a texture is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Color,
    Normal,
    Material,
}

impl Role {
    /// `name` has no extension.
    fn of(name: &str) -> Self {
        static NORMAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)normal|(?:^|[_\-. ])n(?:rm)?(?:[_\-. ]|$)").unwrap());
        static MATERIAL: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)lightmap|material|(?:^|[_\-. ])(?:m|lm|orm|rma|spec|metal|rough|ao)(?:[_\-. ]|$)").unwrap()
        });
        if NORMAL.is_match(name) {
            Self::Normal
        } else if MATERIAL.is_match(name) {
            Self::Material
        } else {
            Self::Color
        }
    }
}

#[derive(Clone, Debug)]
pub struct Texture {
    pub path: PathBuf,
    /// The path inside the Mod.
    pub relative: String,
    pub loader: String,
    pub loader_label: String,
    pub character: String,
    /// The folder of the Mod.
    pub mod_name: String,
    pub mod_enabled: bool,
    pub kind: TextureKind,
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    /// Nothing for a DDS format we do not know, and for pictures of other kinds.
    pub format: Option<&'static Format>,
    /// A cube, an array or a volume.
    pub layered: bool,
    pub size: u64,
    pub modified: SystemTime,
    /// Counted in the estimate: something that loads uses it.
    pub counted: bool,
    pub role: Role,
    /// Bytes once loaded.
    pub vram: u64,
    pub flags: Vec<Flag>,
    /// The file itself cannot be converted.
    defect: Option<Reason>,
    /// Its use forbids a change.
    blocked: Option<Reason>,
}

impl Texture {
    /// The format as pages show it.
    pub fn format_name(&self) -> &'static str {
        match (self.kind, self.format) {
            (_, Some(format)) => format.name,
            (TextureKind::Dds, None) => "",
            _ => "RGBA8",
        }
    }

    fn plan(&self, steps: Steps) -> Result<Plan, Reason> {
        if self.kind != TextureKind::Dds {
            return Err(Reason::NotDds);
        }
        if self.layered {
            return Err(Reason::Layered);
        }
        let format = self.format.filter(|format| matches!(format.kind, FormatKind::Color | FormatKind::Compressed)).ok_or(Reason::Precision)?;
        let mut target = format.name;
        if steps.compress && format.kind == FormatKind::Color {
            target = match format.channels {
                3.. if format.is_srgb() => "BC7_UNORM_SRGB",
                3.. => "BC7_UNORM",
                2 => "BC5_UNORM",
                _ if format.name == "R8_UNORM" => "BC4_UNORM",
                _ => target,
            };
        }
        let long_edge = self.width.max(self.height);
        let downscale = steps.downscale && (long_edge >= LARGE_EDGE || self.role != Role::Color && long_edge >= ROLE_LIMIT);
        let (width, height) = if downscale { ((self.width / 2).max(1), (self.height / 2).max(1)) } else { (self.width, self.height) };
        if Format::from_name(target).is_some_and(Format::is_blocks) && (width % 4 != 0 || height % 4 != 0) {
            if format.kind == FormatKind::Compressed {
                return Err(Reason::BlockSize);
            }
            target = format.name;
        }
        let chain = full_chain(width, height, 1);
        let mips = if steps.mips && self.mips <= 1 && width.max(height) >= MIN_MIP_EDGE { chain } else { self.mips.min(chain) };
        if (target, width, height, mips) == (format.name, self.width, self.height, self.mips) {
            return Err(Reason::NothingToDo);
        }
        Ok(Plan { format: target.to_owned(), width, height, mips })
    }

    /// Only marked textures get a plan, and only those every script uses as a plain texture.
    pub fn outcome(&self, steps: Steps) -> Outcome {
        let none = |reason| Outcome { plan: None, saving: 0, reason: Some(reason) };
        if self.flags.is_empty() {
            return none(self.defect.unwrap_or(Reason::NothingToDo));
        }
        let plan = match self.plan(steps) {
            Ok(plan) => plan,
            Err(reason) => return none(reason),
        };
        let bytes = Format::from_name(&plan.format).map_or(0, |format| texture_bytes(format, plan.width, plan.height, 1, plan.mips));
        Outcome { plan: self.blocked.is_none().then_some(plan), saving: self.vram as i64 - bytes as i64, reason: self.blocked }
    }

    /// Marks a texture worth a look.
    fn mark(&mut self) {
        let long_edge = self.width.max(self.height);
        let compressed = self.format.is_some_and(|format| format.kind == FormatKind::Compressed);
        let marks = [
            (Flag::Huge, long_edge >= LARGE_EDGE),
            (Flag::NoMips, self.kind == TextureKind::Dds && self.mips <= 1 && long_edge >= MIN_MIP_EDGE),
            (Flag::Uncompressed, !compressed && self.vram >= UNCOMPRESSED_BYTES),
            (Flag::Oversized, self.role != Role::Color && (ROLE_LIMIT..LARGE_EDGE).contains(&long_edge)),
        ];
        self.flags = marks.into_iter().filter(|mark| mark.1).map(|mark| mark.0).collect();
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub files: usize,
    pub counted: usize,
    pub vram: u64,
    pub disk: u64,
    pub uncounted: usize,
    pub uncounted_disk: u64,
    pub flagged: usize,
    /// What converting every convertible texture would free.
    pub saving: i64,
    pub optimizable: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Problems {
    pub unreadable: usize,
    pub malformed: usize,
    pub unsupported: usize,
}

impl Problems {
    pub fn total(&self) -> usize {
        self.unreadable + self.malformed + self.unsupported
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterUse {
    pub character: String,
    pub vram: u64,
    pub files: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModUse {
    pub loader: String,
    pub loader_label: String,
    pub character: String,
    pub mod_name: String,
    pub vram: u64,
    pub files: usize,
}

/// A Mod to scan. Every Mod of the game is given, whatever the scope, so that a texture shared
/// with one that is off is still judged by all of its uses.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModFolder {
    pub loader: String,
    pub loader_label: String,
    pub character: String,
    /// The name of the folder.
    pub name: String,
    pub path: PathBuf,
    /// It loads at the next launch.
    pub enabled: bool,
}

/// A file below a Mod.
#[derive(Clone, Debug)]
pub struct ListedFile {
    pub path: PathBuf,
    /// It or a folder above it starts with `DISABLED`, so loaders skip it.
    pub disabled: bool,
    /// The closest EFMR manifest above it.
    pub owner: Option<Arc<Path>>,
}

fn starts_with(name: &str, prefix: &str) -> bool {
    name.get(..prefix.len()).is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

/// Lists every file below a Mod with one read per folder. Names that start with a dot are left out.
fn list_files(folder: &Path, disabled: bool, owner: Option<Arc<Path>>, files: &mut Vec<ListedFile>) {
    let entries: Vec<_> = fs::read_dir(folder).into_iter().flatten().flatten().collect();
    let is_file = |entry: &fs::DirEntry| entry.file_type().is_ok_and(|kind| kind.is_file());
    let manifest = entries.iter().find(|entry| is_file(entry) && entry.file_name().eq_ignore_ascii_case(MANIFEST));
    let owner = manifest.map(|entry| Arc::from(entry.path())).or(owner);
    for entry in &entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let disabled = disabled || starts_with(&name, "disabled");
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            list_files(&entry.path(), disabled, owner.clone(), files);
        } else if is_file(entry) {
            files.push(ListedFile { path: entry.path(), disabled, owner: owner.clone() });
        }
    }
}

type Stamp = (u64, SystemTime);

/// What the last scan read, by file. A file is read again only when its size or time changed.
#[derive(Default)]
pub struct Cache {
    headers: Mutex<HashMap<PathBuf, (Stamp, Result<Header, HeaderError>)>>,
    scripts: Mutex<HashMap<PathBuf, (Stamp, Option<Arc<Script>>)>>,
}

fn stamp(file: &Path) -> io::Result<Stamp> {
    let data = fs::metadata(file)?;
    Ok((data.len(), data.modified()?))
}

/// Takes an entry from the last scan or reads it, and keeps it for the next one.
fn remembered<T: Clone>(
    file: &Path,
    stamp: Stamp,
    last: &Mutex<HashMap<PathBuf, (Stamp, T)>>,
    next: &Mutex<HashMap<PathBuf, (Stamp, T)>>,
    read: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    let known = last.lock().unwrap_or_else(PoisonError::into_inner).get(file).filter(|entry| entry.0 == stamp).map(|entry| entry.1.clone());
    let value = match known {
        Some(value) => value,
        None => read()?,
    };
    next.lock().unwrap_or_else(PoisonError::into_inner).insert(file.to_path_buf(), (stamp, value.clone()));
    Ok(value)
}

#[derive(Clone, Debug, Default)]
pub struct Library {
    pub duration_ms: u64,
    pub totals: Totals,
    pub problems: Problems,
    /// Largest first, as the other lists.
    pub textures: Vec<Texture>,
    pub by_character: Vec<CharacterUse>,
    pub by_mod: Vec<ModUse>,
}

struct Picture {
    file: ListedFile,
    owner: usize,
    has_config: bool,
    uncertain: bool,
}

/// Runs `work` for every item, a few at a time, and returns the results in order.
fn each<T: Sync, R: Send>(items: &[T], limit: usize, work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let work = &work;
    task::parallel(items.iter().map(|item| move || work(item)).collect(), limit)
}

pub fn scan(mods: &[ModFolder], scope: Scope, cache: &mut Cache, backend: &(dyn Fn() -> Option<RuntimeBackend> + Sync)) -> Library {
    static PREVIEW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:preview|cover|thumb|icon|screenshot)").unwrap());
    let started = Instant::now();
    let in_scope = |item: &ModFolder| scope == Scope::All || item.enabled;
    let loaders: HashSet<&str> = mods.iter().filter(|item| in_scope(item)).map(|item| item.loader.as_str()).collect();
    let (last, next) = (std::mem::take(cache), Cache::default());
    let read_script = |file: &Path, native: bool| {
        // A loader's Mods are in its own folder, so one file is only ever read for one loader.
        let stamp = stamp(file).ok()?;
        remembered(file, stamp, &last.scripts, &next.scripts, || Ok(parse_file(file, native).map(Arc::new))).ok()?
    };

    let indices: Vec<usize> = (0..mods.len()).filter(|index| loaders.contains(mods[*index].loader.as_str())).collect();
    let found = each(&indices, 8, |index| {
        let item = &mods[*index];
        let mut files = Vec::new();
        list_files(&item.path, false, None, &mut files);
        let scripts = scripts_for(&item.loader, &files, backend, &read_script);
        if in_scope(item) { files.retain(|file| TextureKind::of(&file.path).is_some()) } else { files.clear() }
        (*index, scripts, files)
    });
    let mut scripts: HashMap<&str, Vec<LoadedScript>> = HashMap::new();
    let mut pictures = Vec::new();
    for (owner, found, files) in found {
        let item = &mods[owner];
        scripts.entry(&item.loader).or_default().extend(found.scripts.into_iter().map(|script| LoadedScript {
            script,
            active: in_scope(item),
            enabled: item.enabled,
            uncertain: found.uncertain,
        }));
        pictures.extend(
            files.into_iter().map(|file| Picture { file, owner, has_config: found.has_config, uncertain: found.uncertain }),
        );
    }
    // Equal namespaces in different loaders never meet.
    let verdicts: HashMap<&str, _> = scripts.iter().map(|(loader, scripts)| (*loader, judge(scripts))).collect();

    let read = each(&pictures, 16, |picture| -> io::Result<(Stamp, Result<Header, HeaderError>)> {
        let path = &picture.file.path;
        let stamp = stamp(path)?;
        Ok((stamp, remembered(path, stamp, &last.headers, &next.headers, || read_header(path, stamp.0))?))
    });
    let (mut textures, mut problems) = (Vec::new(), Problems::default());
    for (picture, read) in pictures.into_iter().zip(read) {
        let ((size, modified), header) = match read {
            Ok((stamp, Ok(header))) => (stamp, header),
            Ok((_, Err(HeaderError::Malformed))) => {
                problems.malformed += 1;
                continue;
            }
            Ok((_, Err(HeaderError::Unsupported))) => {
                problems.unsupported += 1;
                continue;
            }
            Err(_) => {
                problems.unreadable += 1;
                continue;
            }
        };
        let item = &mods[picture.owner];
        let path = picture.file.path;
        let verdict = verdicts.get(item.loader.as_str()).and_then(|verdicts| verdicts.get(&paths::comparable(&path)));
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // A Mod without any script is counted whole, its preview pictures aside.
        let counted = !picture.file.disabled
            && verdict.map_or(!picture.has_config && !PREVIEW.is_match(&name), |verdict| verdict.active);
        let role = Role::of(&path.file_stem().unwrap_or_default().to_string_lossy());
        let mut texture = Texture {
            relative: path.strip_prefix(&item.path).unwrap_or(&path).to_string_lossy().into_owned(),
            loader: item.loader.clone(),
            loader_label: item.loader_label.clone(),
            character: item.character.clone(),
            mod_name: item.name.clone(),
            mod_enabled: item.enabled,
            kind: TextureKind::Dds,
            width: 0,
            height: 0,
            mips: 1,
            format: None,
            layered: false,
            size,
            modified,
            counted,
            role,
            vram: 0,
            flags: Vec::new(),
            defect: None,
            blocked: if picture.uncertain {
                Some(Reason::Uncertain)
            } else {
                verdict.filter(|_| counted).map_or(Some(Reason::Unreferenced), |verdict| verdict.reason)
            },
            path,
        };
        match header {
            Header::Dds(header) => {
                (texture.width, texture.height, texture.mips) = (header.width, header.height, header.mips);
                (texture.format, texture.layered) = (header.format, header.is_layered());
                texture.defect = match header.format {
                    None => Some(Reason::UnsupportedFormat),
                    Some(_) => header.truncated.then_some(Reason::Truncated),
                };
                texture.vram = header.data_bytes();
            }
            // Decoded to four bytes per pixel without further levels.
            Header::Png { width, height } | Header::Jpg { width, height } => {
                texture.kind = if matches!(header, Header::Png { .. }) { TextureKind::Png } else { TextureKind::Jpg };
                (texture.width, texture.height) = (width, height);
                texture.vram = u64::from(width) * u64::from(height) * 4;
            }
        }
        match texture.defect {
            None => texture.mark(),
            Some(defect) => {
                texture.vram = 0;
                if defect == Reason::Truncated { problems.malformed += 1 } else { problems.unsupported += 1 }
            }
        }
        textures.push(texture);
    }
    textures.sort_by(|left, right| right.vram.cmp(&left.vram).then_with(|| left.path.cmp(&right.path)));
    *cache = next;
    summarize(textures, problems, started)
}

fn summarize(textures: Vec<Texture>, problems: Problems, started: Instant) -> Library {
    let mut totals = Totals { files: textures.len(), ..Totals::default() };
    let mut characters: BTreeMap<&str, CharacterUse> = BTreeMap::new();
    let mut mods: BTreeMap<(&str, &str, &str), ModUse> = BTreeMap::new();
    for texture in &textures {
        totals.disk += texture.size;
        if texture.counted {
            totals.counted += 1;
            totals.vram += texture.vram;
            let character = characters
                .entry(&texture.character)
                .or_insert_with(|| CharacterUse { character: texture.character.clone(), vram: 0, files: 0 });
            character.vram += texture.vram;
            character.files += 1;
            let item = mods.entry((&texture.loader, &texture.character, &texture.mod_name)).or_insert_with(|| ModUse {
                loader: texture.loader.clone(),
                loader_label: texture.loader_label.clone(),
                character: texture.character.clone(),
                mod_name: texture.mod_name.clone(),
                vram: 0,
                files: 0,
            });
            item.vram += texture.vram;
            item.files += 1;
        } else {
            totals.uncounted += 1;
            totals.uncounted_disk += texture.size;
        }
        totals.flagged += usize::from(!texture.flags.is_empty());
        let outcome = texture.outcome(Steps::default());
        if outcome.plan.is_some() {
            totals.optimizable += 1;
            totals.saving += outcome.saving;
        }
    }
    let mut by_character: Vec<_> = characters.into_values().collect();
    by_character.sort_by_key(|item| std::cmp::Reverse(item.vram));
    let mut by_mod: Vec<_> = mods.into_values().collect();
    by_mod.sort_by_key(|item| std::cmp::Reverse(item.vram));
    Library { duration_ms: started.elapsed().as_millis() as u64, totals, problems, textures, by_character, by_mod }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::textures::formats::tests::Dds;

    struct Files(tempfile::TempDir);

    impl Files {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }
        fn put(&self, name: &str, bytes: impl AsRef<[u8]>) {
            let path = self.0.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        fn item(&self, loader: &str, name: &str, enabled: bool) -> ModFolder {
            ModFolder {
                loader: loader.into(),
                loader_label: loader.to_uppercase(),
                character: name.split('/').next().unwrap_or_default().into(),
                name: name.rsplit('/').next().unwrap_or_default().into(),
                path: self.0.path().join(name),
                enabled,
            }
        }
    }

    fn scan_with(mods: &[ModFolder], backend: Option<RuntimeBackend>) -> Library {
        scan(mods, Scope::Enabled, &mut Cache::default(), &move || backend)
    }

    fn counted(library: &Library) -> Vec<String> {
        let mut names: Vec<_> =
            library.textures.iter().filter(|texture| texture.counted).map(|texture| texture.relative.replace('\\', "/")).collect();
        names.sort();
        names
    }

    fn named<'a>(library: &'a Library, name: &str) -> &'a Texture {
        library.textures.iter().find(|texture| texture.path.file_name().unwrap() == name).unwrap()
    }

    const FLAT: &str = "R8G8B8A8_UNORM";

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend(width.to_be_bytes().into_iter().chain(height.to_be_bytes()));
        bytes
    }

    #[test]
    fn referenced_textures_are_counted_marked_and_planned() {
        let files = Files::new();
        files.put(
            "Alice/Dress/mod.ini",
            "[TextureOverrideA]\nthis = ResourceHuge\nps-t1 = ResourceFlat\nps-t2 = ResourceNormal\nps-t3 = ResourceSmall\nps-t4 = ResourcePng\nps-t5 = ResourceWide\n[CommandListC]\ncs-t0 = ResourceData\n[ResourceHuge]\nfilename = huge_d.dds\n[ResourceFlat]\nfilename = flat_d.dds\n[ResourceNormal]\nfilename = body_n.dds\n[ResourceSmall]\nfilename = small.dds\n[ResourcePng]\nfilename = big.png\n[ResourceWide]\nfilename = wide.dds\n[ResourceData]\nfilename = data_d.dds",
        );
        for (name, dds) in [
            ("huge_d", Dds::new("BC7_UNORM_SRGB", 8192, 8192, 14)),
            ("flat_d", Dds::new("R8G8B8A8_UNORM_SRGB", 2048, 2048, 1)),
            ("body_n", Dds::new("BC5_UNORM", 4096, 4096, 13)),
            ("small", Dds::new("BC7_UNORM", 256, 256, 9)),
            ("wide", Dds::new("R16G16B16A16_FLOAT", 2048, 2048, 12)),
            ("data_d", Dds::new(FLAT, 2048, 2048, 1)),
            ("unused", Dds::new("BC7_UNORM", 64, 64, 1)),
        ] {
            files.put(&format!("Alice/Dress/{name}.dds"), dds.file());
        }
        files.put("Alice/Dress/big.png", png(2048, 2048));
        files.put("Alice/Dress/broken.dds", "not a texture");
        files.put("Bob/Skins/preview.png", png(2048, 2048));
        files.put("Bob/Skins/skin.png", png(2048, 2048));
        files.put("Alice/DISABLED_Old/mod.ini", "[TextureOverrideX]\nthis = ResourceOld\n[ResourceOld]\nfilename = old.dds\n");
        files.put("Alice/DISABLED_Old/old.dds", Dds::new("BC7_UNORM", 1024, 1024, 11).file());
        let mods = [files.item("xx", "Alice/Dress", true), files.item("xx", "Bob/Skins", true), files.item("xx", "Alice/DISABLED_Old", false)];
        let library = scan_with(&mods, None);
        let plan = |name: &str| named(&library, name).outcome(Steps::default());
        let planned = |format: &str, edge, mips| Some(Plan { format: format.into(), width: edge, height: edge, mips });
        assert!(library.textures.iter().all(|texture| !texture.path.ends_with("old.dds")));
        assert_eq!(library.problems, Problems { malformed: 1, ..Default::default() });
        assert_eq!(named(&library, "huge_d.dds").flags, [Flag::Huge]);
        assert_eq!(plan("huge_d.dds").plan, planned("BC7_UNORM_SRGB", 4096, 13));
        assert!(plan("huge_d.dds").saving > 60 << 20);
        assert_eq!(named(&library, "flat_d.dds").flags, [Flag::NoMips, Flag::Uncompressed]);
        assert_eq!(plan("flat_d.dds").plan, planned("BC7_UNORM_SRGB", 2048, 12));
        assert_eq!(named(&library, "body_n.dds").flags, [Flag::Oversized]);
        assert_eq!(plan("body_n.dds").plan, planned("BC5_UNORM", 2048, 12));
        assert!(named(&library, "small.dds").flags.is_empty());
        assert_eq!(plan("wide.dds").reason, Some(Reason::Precision));
        assert_eq!(plan("data_d.dds").reason, Some(Reason::DataUse));
        assert_eq!(plan("big.png").reason, Some(Reason::NotDds));
        assert_eq!(named(&library, "big.png").vram, 16 << 20);
        assert!(!named(&library, "unused.dds").counted && !named(&library, "preview.png").counted);
        assert!(named(&library, "skin.png").counted, "a Mod without scripts counts its pictures");
        assert_eq!(library.by_character[0].character, "Alice");
        let all = scan(&mods, Scope::All, &mut Cache::default(), &|| None);
        assert!(named(&all, "old.dds").counted);
    }

    #[test]
    fn each_switch_takes_its_own_step_out_of_the_plan() {
        let files = Files::new();
        files.put("A/B/mod.ini", "[TextureOverrideA]\nthis = ResourceA\n[ResourceA]\nfilename = a.dds");
        files.put("A/B/a.dds", Dds::new("R8G8B8A8_UNORM_SRGB", 8192, 8192, 1).file());
        let library = scan_with(&[files.item("xx", "A/B", true)], None);
        let texture = named(&library, "a.dds");
        for (compress, downscale, mips, format, edge, levels) in [
            (true, true, true, "BC7_UNORM_SRGB", 4096, 13),
            (true, true, false, "BC7_UNORM_SRGB", 4096, 1),
            (true, false, true, "BC7_UNORM_SRGB", 8192, 14),
            (false, true, true, "R8G8B8A8_UNORM_SRGB", 4096, 13),
            (false, false, true, "R8G8B8A8_UNORM_SRGB", 8192, 14),
        ] {
            let outcome = texture.outcome(Steps { compress, downscale, mips });
            assert_eq!(outcome.plan, Some(Plan { format: format.into(), width: edge, height: edge, mips: levels }));
            assert_eq!(outcome.saving < 0, !compress && !downscale, "a mip chain alone costs memory");
        }
        let none = texture.outcome(Steps { compress: false, downscale: false, mips: false });
        assert_eq!((none.plan, none.reason), (None, Some(Reason::NothingToDo)));
    }

    #[test]
    fn efmr_takes_a_whole_manifest_or_falls_back_per_package() {
        let files = Files::new();
        let script = |name: &str| format!("[ResourceA]\nfilename={name}.dds\n[TextureOverrideA]\nps-t1=ResourceA");
        for name in ["entry/native", "pieces/native", "entry/ini", "entry/vk", "stray", "off", "child/vk", "child/native"] {
            files.put(&format!("Mod/{name}.dds"), Dds::new(FLAT, 64, 64, 1).file());
        }
        let manifest =
            "version=1\nrequires=base-textures,entry-parts\nentry=entry/main.ini\npart=pieces/body.efpart\npart=pieces/use.efpart";
        for (name, text) in [
            ("ef-vulkan.mod", manifest.to_owned()),
            ("entry/main.ini", script("ini")),
            ("entry/MAIN.vkini", script("vk")),
            ("entry/main.efvk", "namespace=Shared\n[ResourceA]".into()),
            ("pieces/body.efpart", "\u{feff}filename=\"native.dds\" ; path relative to main.efvk".into()),
            ("pieces/use.efpart", "[CommandListUse]\nmaterial.diffuse=ref ResourceA".into()),
            ("stray.efpart", script("stray")),
            ("loose.efvk", script("stray")),
            ("disabled-old.ini", "[CommandListUnsafe]\ncs-t0=Resource\\Shared\\A".into()),
            ("off.ini", format!("condition=0\n{}", script("off"))),
            ("DISABLED_saved/script.ini", "[CommandListUnsafe]\ncs-t0=Resource\\Shared\\A".into()),
            ("child/ef-vulkan.mod", "version=1\nrequires=base-textures\nentry=c.ini\nentry=missing.ini".into()),
            ("child/c.efvk", script("native")),
            ("child/c.vkini", script("vk")),
        ] {
            files.put(&format!("Mod/{name}"), text);
        }
        let mods = [files.item("efmr", "Mod", true)];
        let library = scan_with(&mods, None);
        assert_eq!(counted(&library), ["child/vk.dds", "entry/native.dds"]);
        for texture in &library.textures {
            assert_eq!(texture.outcome(Steps::default()).plan.is_some(), texture.counted);
        }
        files.put("Mod/ef-vulkan.mod", format!("{manifest}\nentry=child/c.ini"));
        assert_eq!(counted(&scan_with(&mods, None)), ["child/vk.dds", "entry/vk.dds"], "the nearer package owns c.efvk");
        files.put("Mod/ef-vulkan.mod", format!("{manifest}\npart=missing.efpart"));
        assert_eq!(counted(&scan_with(&mods, None)), ["child/vk.dds", "entry/vk.dds"]);
    }

    #[test]
    fn efmi_reads_the_script_of_its_runtime() {
        let files = Files::new();
        let script = |name: &str| format!("[ResourceTex]\nfilename={name}.dds\n[TextureOverrideDraw]\nthis=ResourceTex");
        for name in ["legacy", "bridge", "idle"] {
            files.put(&format!("Mod/{name}.dds"), Dds::new(FLAT, 64, 64, 1).file());
        }
        files.put("Mod/a.ini", script("legacy"));
        let wide: Vec<u8> = format!("\u{feff}{}", script("bridge")).encode_utf16().flat_map(u16::to_le_bytes).collect();
        files.put("Mod/a.vkini", wide);
        files.put("Mod/idle.ini", "namespace=Store\n[ResourceIdle]\nfilename=idle.dds");
        files.put("Mod/DISABLED_old.ini", "[TextureOverrideX]\nthis=Resource\\Store\\Idle");
        let mods = [files.item("efmi", "Mod", true)];
        for (backend, expected) in [(RuntimeBackend::Dx11, "legacy.dds"), (RuntimeBackend::Vulkan, "bridge.dds")] {
            let library = scan_with(&mods, Some(backend));
            let planned: Vec<_> = library.textures.iter().filter(|texture| texture.outcome(Steps::default()).plan.is_some()).collect();
            assert_eq!(planned.iter().map(|texture| texture.relative.as_str()).collect::<Vec<_>>(), [expected]);
            assert_eq!(named(&library, "idle.dds").outcome(Steps::default()).reason, Some(Reason::Unused));
        }
        assert_eq!(scan_with(&mods, None).totals.optimizable, 0);
    }

    #[test]
    fn a_shared_resource_is_safe_only_when_every_consumer_is_known() {
        let files = Files::new();
        files.put("library/color.dds", Dds::new(FLAT, 64, 64, 1).file());
        files.put("library/res.ini", "namespace=Store\n[ResourceTex]\nfilename=color.dds");
        files.put("draw/use.ini", "[TextureOverrideA]\nps-t0=Resource\\Store\\Tex");
        files.put("extra/script.ini", "[CommandListX]\ncs-t1=Resource\\Store\\Tex");
        let mut mods = ["library", "draw", "extra"].map(|name| files.item("efmr", name, true));
        let reason = |mods: &[ModFolder]| scan_with(mods, None).textures[0].outcome(Steps::default()).reason;
        assert_eq!(reason(&mods), Some(Reason::DataUse));
        mods[2].loader = "efmi".into();
        assert_eq!(reason(&mods), None, "another loader cannot use it");
        for (text, expected) in [
            ("[TextureOverrideA]\nps-t0=Resource\\Unknown\\Tex", Reason::Uncertain),
            (
                "[TextureOverrideA]\nps-t0=Resource\\Store\\Tex\n[ResourceB]\nfilename=../library/color.dds\n[CommandListY]\ncs-t2=ResourceB",
                Reason::DataUse,
            ),
            ("namespace=Store\n[ResourceTex]\nfilename=../library/color.dds\n[TextureOverrideA]\nps-t0=ResourceTex", Reason::Uncertain),
        ] {
            files.put("draw/use.ini", text);
            assert_eq!(reason(&mods), Some(expected));
        }
    }

    #[test]
    fn a_second_scan_reads_only_what_changed() {
        let files = Files::new();
        files.put("A/B/mod.ini", "[TextureOverrideA]\nthis = ResourceA\n[ResourceA]\nfilename = a.dds");
        files.put("A/B/a.dds", Dds::new(FLAT, 64, 64, 1).file());
        let mods = [files.item("xx", "A/B", true)];
        let mut cache = Cache::default();
        scan(&mods, Scope::Enabled, &mut cache, &|| None);
        let texture = files.0.path().join("A/B/a.dds");
        let first = Arc::as_ptr(cache.scripts.lock().unwrap().values().next().unwrap().1.as_ref().unwrap());
        // Same size and time: what was read before still stands.
        let time = fs::metadata(&texture).unwrap().modified().unwrap();
        files.put("A/B/a.dds", vec![0; 148 + 64 * 64 * 4]);
        fs::File::options().write(true).open(&texture).unwrap().set_modified(time).unwrap();
        assert_eq!(scan(&mods, Scope::Enabled, &mut cache, &|| None).totals.counted, 1);
        assert_eq!(first, Arc::as_ptr(cache.scripts.lock().unwrap().values().next().unwrap().1.as_ref().unwrap()));
        files.put("A/B/a.dds", "broken");
        assert_eq!(scan(&mods, Scope::Enabled, &mut cache, &|| None).problems.malformed, 1);
    }
}
