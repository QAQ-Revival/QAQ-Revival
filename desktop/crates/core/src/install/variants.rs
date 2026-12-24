//! The official and the repaired build of an importer's runtime and Core: which of them is in the folder, and switching
//! between them.

use std::fs;

use super::{
    mi_forks::{self, Bundle, FORK_MARK, Replacement, RuntimeBackend, contains_wide, pe_version, runtime_backend, sha256},
    official_packages::official_package,
    xxmi::{ImporterComponent, ImporterPart, LocalBuild, LocalKind, OfficialRelease, RepairedBuild, Variant},
};
use crate::{
    games::{
        definitions,
        importer_launch::{CONFIG, RUNTIME, core_version},
        importers::profiles::profile,
    },
    prelude::*,
};

/// Error codes, `settings.mi.fork.<code>`.
const UNSUPPORTED: &str = "unsupported";
const NOT_INITIALIZED: &str = "notInitialized";
const OFFICIAL_MISSING: &str = "officialMissing";
const CONFIRM_REQUIRED: &str = "confirmRequired";
const VULKAN_ACTIVE: &str = "vulkanActive";
const UNKNOWN_CORE: &str = "unknownCore";

/// What the repair of EFMI's Core replaces. The last one is a cache the runtime rebuilds whenever its time differs, so
/// it says nothing about where the files are from.
const CORE_FILES: [&str; 3] = [
    "Core/EFMI/MergedSkeleton.ini",
    "Core/EFMI/Shaders/MergedSkeleton_InstanceConfigOverrider_ConstantBuffer.hlsl",
    "Core/EFMI/Shaders/MergedSkeleton_InstanceConfigOverrider_ConstantBuffer.cs_5_0.8000.bin",
];

fn failure(code: &'static str) -> Error {
    coded(code, t!(format!("settings.mi.fork.{code}")))
}

/// A digest that does not depend on how lines end. Nothing for a file that is not there.
fn text_digest(file: &Path) -> Option<String> {
    let bytes = fs::read(file).ok()?;
    let mut text = Vec::with_capacity(bytes.len());
    for (at, byte) in bytes.iter().enumerate() {
        if !(*byte == b'\r' && bytes.get(at + 1) == Some(&b'\n')) {
            text.push(*byte);
        }
    }
    Some(sha256(&text))
}

/// The official runtime at hand.
pub struct OfficialRuntime {
    pub version: String,
    pub bytes: Vec<u8>,
}

/// What a switch writes, or why it is not possible.
type Switch = Result<Vec<Replacement>>;

/// A part of an importer, and both ways to change it.
struct Part {
    view: ImporterComponent,
    official: Switch,
    fork: Switch,
}

struct Reading<'a> {
    id: ImporterPart,
    name: &'a str,
    source: String,
    local: LocalBuild,
    official_version: Option<String>,
    repaired: Option<RepairedBuild>,
    official: Switch,
    fork: Switch,
}

impl Part {
    fn new(reading: Reading) -> Self {
        let Reading { id, name, source, local, official_version, repaired, official, fork } = reading;
        let kind = local.kind;
        // Without a download the switch to the official build fetches one first, so it stays open.
        let blocked = |switch: &Switch, own: LocalKind| {
            let error = switch.as_ref().err().filter(|error| kind != own && error_code(error) != Some(OFFICIAL_MISSING));
            error.map(ToString::to_string)
        };
        let (no_official, no_fork) = (blocked(&official, LocalKind::Official), blocked(&fork, LocalKind::Fork));
        let view = ImporterComponent {
            id,
            name: name.into(),
            source,
            official: official_version,
            fork: repaired,
            switchable: true,
            can_use_official: kind != LocalKind::Official && no_official.is_none(),
            can_use_fork: kind != LocalKind::Fork && no_fork.is_none(),
            can_update_official: true,
            confirm_replace: kind == LocalKind::Other,
            reason: no_fork.or(no_official),
            note: None,
            updates: OfficialRelease::default(),
            fork_updates: None,
            local,
        };
        Self { view, official, fork }
    }

    /// There is no repaired build of it for this game.
    fn without_fork(mut self) -> Self {
        let view = &mut self.view;
        (view.switchable, view.can_use_official, view.can_use_fork) = (false, false, false);
        (view.fork, view.reason) = (None, None);
        self
    }
}

/// The repair of EFMI's Core. The files it replaces travel with it in their official form as well.
struct CoreRepair {
    bundle: Bundle,
    /// The version of the Core it was made from.
    version: String,
    /// The official files that show where a Core is from.
    identity: Vec<String>,
}

impl CoreRepair {
    fn new(bundle: Bundle) -> Option<Self> {
        let official = bundle.manifest.other.get("official")?;
        let version = official.get("version")?.as_str().filter(|version| !version.is_empty())?.to_owned();
        let identity = Vec::<String>::deserialize(official.get("files")?).ok().filter(|files| !files.is_empty())?;
        let compatible = bundle.manifest.other.get("compatibleFiles")?;
        let complete = identity.iter().all(|relative| bundle.files.contains_key(&format!("official/{relative}")))
            && CORE_FILES.iter().all(|relative| {
                bundle.files.contains_key(*relative) && compatible.get(relative).is_some_and(Value::is_array)
            });
        complete.then_some(Self { bundle, version, identity })
    }

    fn repaired(&self, relative: &str) -> &Path {
        &self.bundle.files[relative]
    }
    fn official(&self, relative: &str) -> &Path {
        &self.bundle.files[&format!("official/{relative}")]
    }

    /// Its own number, `<upstream version>.<patch>`. Packages from before that have only the upstream version.
    fn number(&self) -> String {
        let own = self.bundle.manifest.version.clone().unwrap_or_default();
        let rest = own.strip_prefix(&self.version).and_then(|rest| rest.strip_prefix('.'));
        let is_numbered = own.split('.').count() == 4 && rest.is_some_and(|patch| patch.bytes().all(|byte| byte.is_ascii_digit()));
        if is_numbered { own } else { self.version.clone() }
    }

    /// The file is one of an earlier repair, or missing where the list has a null.
    fn is_compatible(&self, relative: &str, file: &Path) -> bool {
        let listed = self.bundle.manifest.other.get("compatibleFiles").and_then(|files| files.get(relative)?.as_array());
        let (text, bytes) = (text_digest(file), mi_forks::file_sha256(file));
        listed.is_some_and(|listed| listed.iter().any(|digest| digest.as_str() == text.as_deref() || digest.as_str() == bytes.as_deref()))
    }
}

type Source<T> = Box<dyn Fn() -> T + Send + Sync>;

/// Reads and switches the parts of every importer.
pub struct Variants {
    /// The importer's folder of a game once its files are in it.
    pub installation: Box<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>,
    pub official_runtime: Source<Option<OfficialRuntime>>,
    pub runtime: Source<Result<Bundle>>,
    pub core: Source<Result<Bundle>>,
}

impl Variants {
    fn root(&self, game_id: &str) -> Result<PathBuf> {
        ensure!(profile(game_id).is_some(), failure(UNSUPPORTED));
        let root = (self.installation)(game_id).ok_or_else(|| failure(NOT_INITIALIZED))?;
        mi_forks::ensure_plain(&root)?;
        ensure!([CONFIG, RUNTIME].iter().all(|name| root.join(name).is_file()), failure(NOT_INITIALIZED));
        Ok(root)
    }

    /// The repaired runtime with its version and content.
    fn repaired_runtime(&self) -> Result<(Bundle, RepairedBuild, Vec<u8>)> {
        let bundle = (self.runtime)()?;
        let bytes = bundle.read(RUNTIME).ok_or_else(mi_forks::missing_bundle)?;
        let build = RepairedBuild { version: pe_version(&bytes), build: bundle.manifest.build() };
        Ok((bundle, build, bytes))
    }

    /// The file in the folder says itself what it is: a download of the manager's, an official build the repair's
    /// package lists, or a build with the fork's mark in it.
    fn read_runtime(&self, root: &Path) -> Result<Part> {
        let bytes = fs::read(root.join(RUNTIME)).with_context(|| root.join(RUNTIME).display().to_string())?;
        let official = (self.official_runtime)();
        let repaired = self.repaired_runtime();
        let mut reading = Reading {
            id: ImporterPart::Runtime,
            name: "XXMI-Libs",
            source: mi_forks::source_of("XXMI-Libs-Package"),
            local: LocalBuild { kind: LocalKind::Vulkan, version: pe_version(&bytes), build: None },
            official_version: official.as_ref().map(|official| official.version.clone()),
            repaired: repaired.as_ref().ok().map(|(_, build, _)| build.clone()),
            // The Vulkan runtime belongs to the switch of the renderer.
            official: Err(failure(VULKAN_ACTIVE)),
            fork: Err(failure(VULKAN_ACTIVE)),
        };
        if runtime_backend(&bytes) != RuntimeBackend::Dx11 {
            return Ok(Part::new(reading));
        }
        reading.local.kind = match (&official, &repaired) {
            (Some(official), _) if official.bytes == bytes => LocalKind::Official,
            (_, Ok((.., fork))) if *fork == bytes => LocalKind::Fork,
            _ if contains_wide(&bytes, FORK_MARK) => LocalKind::Outdated,
            (_, Ok((bundle, ..))) if lists_runtime(bundle, &bytes) => LocalKind::Official,
            _ => LocalKind::Other,
        };
        match (reading.local.kind, &official) {
            (LocalKind::Official, Some(official)) if official.bytes == bytes => {
                reading.local.version = Some(official.version.clone());
            }
            // Official builds are numbered 1.4.6; the version resource adds a zero.
            (LocalKind::Official, _) => {
                let version = reading.local.version.as_deref();
                reading.local.version = version.map(|version| version.strip_suffix(".0").unwrap_or(version).to_owned());
            }
            (LocalKind::Fork, _) => reading.local.build = reading.repaired.as_ref().map(|fork| fork.build.clone()),
            _ => {}
        }
        reading.official = match official {
            Some(official) => Ok(vec![Replacement::write(RUNTIME, official.bytes)]),
            None => Err(failure(OFFICIAL_MISSING)),
        };
        reading.fork = repaired.map(|(.., bytes)| vec![Replacement::write(RUNTIME, bytes)]);
        Ok(Part::new(reading))
    }

    fn read_core(&self, root: &Path, installed: Option<String>) -> Result<Part> {
        let mut reading = Reading {
            id: ImporterPart::Core,
            name: "EFMI-Package",
            source: mi_forks::source_of("EFMI-Package"),
            local: LocalBuild { kind: LocalKind::Other, version: installed.clone(), build: None },
            official_version: None,
            repaired: None,
            official: Ok(Vec::new()),
            fork: Ok(Vec::new()),
        };
        let repair = (self.core)().and_then(|bundle| CoreRepair::new(bundle).ok_or_else(|| failure(mi_forks::INVALID_BUNDLE)));
        let repair = match repair {
            Ok(repair) => repair,
            Err(error) => {
                let copy = match error_code(&error) {
                    Some(code) => coded(code, error.to_string()),
                    None => Error::msg(error.to_string()),
                };
                (reading.official, reading.fork) = (Err(copy), Err(error));
                return Ok(Part::new(reading));
            }
        };
        let all_are = |source: &dyn Fn(&str) -> PathBuf| {
            repair.identity.iter().all(|relative| {
                let own = text_digest(&root.join(relative));
                own.is_some() && own == text_digest(&source(relative))
            })
        };
        let is_repaired = all_are(&|relative| repair.repaired(relative).into());
        let is_official = all_are(&|relative| repair.official(relative).into());
        let is_known = |relative: &String| {
            let file = root.join(relative);
            let own = text_digest(&file);
            repair.is_compatible(relative, &file)
                || own == text_digest(repair.repaired(relative))
                || own == text_digest(repair.official(relative))
        };
        let is_known = is_repaired || is_official || repair.identity.iter().all(is_known);
        let same_version = installed.as_ref().is_none_or(|installed| *installed == repair.version);
        let version = installed.unwrap_or_else(|| repair.version.clone());
        let fork = RepairedBuild { version: Some(repair.number()), build: repair.bundle.manifest.build() };
        let local = |kind, version: &str| LocalBuild { kind, version: Some(version.into()), build: None };
        if is_repaired {
            reading.local = LocalBuild { kind: LocalKind::Fork, version: fork.version.clone(), build: Some(fork.build.clone()) };
        } else if is_official {
            reading.local = local(LocalKind::Official, &version);
        } else if is_known {
            reading.local = local(LocalKind::Outdated, &version);
        } else if !same_version {
            // Files nobody knows on another version are most likely that version's own.
            reading.local = local(LocalKind::Official, &version);
        }
        // Read from a file no switch touches, so the official line shows it whichever build is in use.
        reading.official_version = Some(version.clone());
        reading.repaired = Some(fork);
        let plan = |contents: &dyn Fn(&str) -> Result<Option<Vec<u8>>>| -> Switch {
            let files = CORE_FILES.iter();
            files.map(|relative| Ok(Replacement { relative: relative.to_string(), contents: contents(relative)? })).collect()
        };
        reading.official = plan(&|relative| {
            let is_shipped = repair.identity.iter().any(|own| own == relative);
            Ok(if is_shipped { Some(fs::read(repair.official(relative))?) } else { None })
        });
        reading.fork = if reading.local.kind == LocalKind::Other {
            Err(failure(UNKNOWN_CORE))
        } else {
            plan(&|relative| Ok(Some(fs::read(repair.repaired(relative))?)))
        };
        let mut part = Part::new(reading);
        part.view.confirm_replace = !is_known;
        // The repair replaces these files and leaves the rest of the Core alone, so it can go onto another version.
        // Whether that pair works is the user's call.
        part.view.note = (!same_version).then(|| t!("settings.mi.fork.coreMismatch", fork = repair.version, version = version));
        Ok(part)
    }

    fn read(&self, game_id: &str, root: &Path) -> Result<[Part; 2]> {
        let importer = definitions::importer(game_id).unwrap_or_default();
        let runtime = self.read_runtime(root)?;
        let runtime = if ["EFMI", "WWMI", "GIMI"].contains(&importer) { runtime } else { runtime.without_fork() };
        let version = profile(game_id).and_then(|profile| core_version(&root.join(profile.core_script)));
        if importer == "EFMI" {
            return Ok([runtime, self.read_core(root, version)?]);
        }
        let core = Reading {
            id: ImporterPart::Core,
            name: &format!("{importer}-Package"),
            source: official_package(importer).map(|package| package.source()).unwrap_or_default(),
            local: LocalBuild { kind: LocalKind::Official, version: version.clone(), build: None },
            official_version: version,
            repaired: None,
            official: Ok(Vec::new()),
            fork: Err(failure(UNSUPPORTED)),
        };
        Ok([runtime, Part::new(core).without_fork()])
    }

    /// The parts of an installed importer. What the last checks found is left empty.
    pub fn components(&self, game_id: &str) -> Result<Vec<ImporterComponent>> {
        let parts = self.read(game_id, &self.root(game_id)?)?;
        Ok(parts.into_iter().map(|part| part.view).collect())
    }

    /// `confirmed` allows replacing files that are in no version the manager holds.
    pub fn change(&self, game_id: &str, part: ImporterPart, variant: Variant, confirmed: bool) -> Result<()> {
        let root = self.root(game_id)?;
        let entry = self.read(game_id, &root)?.into_iter().find(|entry| entry.view.id == part && entry.view.switchable);
        let entry = entry.ok_or_else(|| failure(UNSUPPORTED))?;
        let (in_use, switch) = match variant {
            Variant::Official => (LocalKind::Official, entry.official),
            Variant::Fork => (LocalKind::Fork, entry.fork),
        };
        if entry.view.local.kind == in_use {
            return Ok(());
        }
        let plans = switch?;
        ensure!(confirmed || !entry.view.confirm_replace, failure(CONFIRM_REQUIRED));
        mi_forks::replace_files(&root, &plans)
    }

    /// The DX11 runtime of a variant, or of the other one where there is none.
    pub fn dx11_runtime(&self, game_id: &str, variant: Variant) -> Result<(Variant, Vec<u8>)> {
        self.root(game_id)?;
        let fork = || self.repaired_runtime().ok().map(|(.., bytes)| (Variant::Fork, bytes));
        let official = || (self.official_runtime)().map(|official| (Variant::Official, official.bytes));
        let found = match variant {
            Variant::Fork => fork().or_else(official),
            Variant::Official => official().or_else(fork),
        };
        found.ok_or_else(|| failure(OFFICIAL_MISSING))
    }

    /// New installations prefer the repaired builds. Files nobody knows stay. Returns what changed.
    pub fn prefer_forks(&self, game_id: &str, with_runtime: bool) -> Result<Vec<ImporterPart>> {
        let mut changed = Vec::new();
        for component in self.components(game_id)? {
            let is_wanted = component.fork.is_some() && (with_runtime || component.id != ImporterPart::Runtime);
            if is_wanted && component.can_use_fork && !component.confirm_replace {
                self.change(game_id, component.id, Variant::Fork, false)?;
                changed.push(component.id);
            }
        }
        Ok(changed)
    }
}

/// Whether the package names this runtime as one of the official builds it takes the place of.
fn lists_runtime(bundle: &Bundle, bytes: &[u8]) -> bool {
    let listed = bundle.manifest.other.get("compatibleRuntimeHashes").and_then(Value::as_array);
    let digest = sha256(bytes);
    listed.is_some_and(|listed| listed.iter().any(|known| *known == digest.as_str()))
}

#[cfg(test)]
pub(super) mod tests;
