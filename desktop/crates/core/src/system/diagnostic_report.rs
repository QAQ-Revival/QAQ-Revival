//! What an installation holds, read from disk without changing or starting anything.
//!
//! Nothing in an answer means that the disk does not tell: a file that cannot be read, a path on
//! another computer, a link. It is never taken for "no".

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{self, Read},
    path::{Component as PathPart, Prefix},
};

use super::capability_query::{CoreChannel, CoreInfo};
use crate::{
    games::{
        arknights,
        definitions::{
            ARKNIGHTS, AZUR_PROMILIA, BUILTIN_GAMES, ENDFIELD, LaunchMode, WUTHERING_WAVES, builtin_game, current_primary_loader,
            direct_launch_mode,
        },
        endfield::{
            eff, eff_control, efmr_control,
            native_hdr::{HDR_FILE, vulkan_hdr_settings},
            native_runtime::{Comparison, LocalRuntime, scan, snapshot},
        },
        importer_launch::core_version,
        wuwa::dx12,
    },
    install::{
        component_packages::{Component, active_package},
        mi_forks::{
            self, BUNDLE_MISSING, Bundle, EFMR_MARK, FORK_MARK, Manifest, RuntimeBackend, contains_wide, pe_version, runtime_backend,
        },
    },
    overlay::activity_channel::supports_activity_channel,
    prelude::*,
    support::hash::sha256,
};

/// Where the package the manager would install lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageOrigin {
    Bundled,
    Downloaded,
}

/// `capabilities.packages.<name>` when there is no origin to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageStatus {
    Ok,
    Missing,
    Invalid,
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageInfo {
    pub name: &'static str,
    pub origin: Option<PackageOrigin>,
    pub status: PackageStatus,
    pub version: Option<String>,
    pub build: Option<String>,
}

impl PackageInfo {
    fn unusable(name: &'static str, status: PackageStatus) -> Self {
        Self { name, origin: None, status, version: None, build: None }
    }

    fn failed(name: &'static str, error: &Error) -> Self {
        let kind = error.chain().find_map(|cause| cause.downcast_ref::<io::Error>()).map(io::Error::kind);
        let status = if error_code(error) == Some(BUNDLE_MISSING) {
            PackageStatus::Missing
        } else if kind == Some(io::ErrorKind::PermissionDenied) {
            PackageStatus::Unreadable
        } else {
            PackageStatus::Invalid
        };
        Self::unusable(name, status)
    }
}

/// What the disk tells of a loader or plug-in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoaderState {
    pub installed: Option<bool>,
    pub enabled: Option<bool>,
    pub version: Option<String>,
    pub build: Option<String>,
    pub backend: Option<RuntimeBackend>,
    pub matches_package: Option<bool>,
    pub runtime_matches_package: Option<bool>,
    pub loader_matches_package: Option<bool>,
    pub core: Option<CoreInfo>,
    /// Capabilities the build declares.
    pub protocols: Option<Vec<String>>,
    pub activity: Option<bool>,
    /// What is wrong with it, ends of `capabilities.advice.<code>`.
    pub findings: Vec<&'static str>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LaunchState {
    pub current_loader: Option<&'static str>,
    /// Nothing when the game starts without a loader.
    pub mode: Option<LaunchMode>,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub config_known: bool,
    pub active_game_id: Option<String>,
    pub games: HashMap<&'static str, LaunchState>,
    pub packages: Vec<PackageInfo>,
    /// By game and loader.
    pub loaders: HashMap<(&'static str, &'static str), LoaderState>,
}

/// A path on a drive of this computer that goes through no link. Asking another computer could
/// take a minute.
fn local(path: impl AsRef<Path>) -> Option<PathBuf> {
    let path = path.as_ref();
    let on_drive = matches!(path.components().next(), Some(PathPart::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)));
    if !on_drive || !path.is_absolute() {
        return None;
    }
    let path = paths::resolve(path);
    let plain = path.ancestors().all(|folder| match fs::symlink_metadata(folder) {
        Ok(data) => !data.is_symlink(),
        Err(error) => matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory),
    });
    plain.then_some(path)
}

fn present(file: &Path) -> Option<bool> {
    match fs::symlink_metadata(local(file)?) {
        Ok(data) => Some(data.is_file()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Some(false),
        Err(_) => None,
    }
}

fn read(file: &Path, limit: u64) -> Option<Vec<u8>> {
    let file = local(file)?;
    let data = fs::symlink_metadata(&file).ok()?;
    (data.is_file() && data.len() <= limit).then(|| fs::read(&file).ok()).flatten()
}

fn read_program(file: &Path) -> Option<Vec<u8>> {
    read(file, 64 << 20)
}

fn read_text(file: &Path) -> Option<Vec<u8>> {
    read(file, 16 << 20)
}

fn read_json(file: &Path) -> Value {
    read_text(file).and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// False when one is false, and nothing when one is not known.
fn both(left: Option<bool>, right: Option<bool>) -> Option<bool> {
    if left == Some(false) || right == Some(false) { Some(false) } else { left.zip(right).map(|_| true) }
}

fn matches(bytes: Option<&[u8]>, bundle: Option<&Bundle>, name: &str) -> Option<bool> {
    Some(sha256(bytes?) == *bundle?.manifest.files.get(name)?)
}

/// A version as the manager's packages number themselves; anything else could be any text.
fn version_of(version: &str) -> Option<String> {
    let numbers = version.replacen("-nhd", "", 1);
    let parts: Vec<_> = numbers.split('.').collect();
    let plain = parts.iter().all(|part| (1..=5).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit()));
    (plain && (3..=6).contains(&parts.len())).then(|| version.to_owned())
}

fn commit_of(commit: &str) -> Option<String> {
    let plain = commit.len() == 40 && commit.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    plain.then(|| commit[..12].to_owned())
}

type Bundles = BTreeMap<&'static str, Bundle>;

/// The package of every component the manager would install from, verified.
fn packages() -> (Vec<PackageInfo>, Bundles) {
    type Load = Box<dyn FnOnce() -> (&'static str, Result<(Bundle, bool)>) + Send>;
    let mut work: Vec<Load> =
        Component::ALL.map(|component| Box::new(move || (component.package_name(), active_package(component))) as Load).into();
    work.push(Box::new(|| {
        let folder = mi_forks::bundle_directory("apmi-core");
        let load = |folder: PathBuf| mi_forks::load_package(&folder, "https://github.com/myparsleycat/APMI-Package");
        ("apmi-core", folder.and_then(load).map(|bundle| (bundle, false)))
    }));
    let (mut infos, mut bundles) = (Vec::new(), Bundles::new());
    let count = work.len();
    for (name, bundle) in task::parallel(work, count) {
        let (bundle, is_downloaded) = match bundle {
            Ok(found) => found,
            Err(error) => {
                infos.push(PackageInfo::failed(name, &error));
                continue;
            }
        };
        // The runtime's own number counts, as in its updates.
        let version = if name == "xxmi-runtime" {
            bundle.read("d3d11.dll").and_then(|bytes| pe_version(&bytes))
        } else {
            bundle.manifest.version.clone()
        };
        infos.push(PackageInfo {
            name,
            origin: Some(if is_downloaded { PackageOrigin::Downloaded } else { PackageOrigin::Bundled }),
            status: PackageStatus::Ok,
            version: version.as_deref().and_then(version_of),
            build: commit_of(&bundle.manifest.source_commit),
        });
        bundles.insert(name, bundle);
    }
    (infos, bundles)
}

/// The Arknights tools ship with the manager. Only their programs are checked, not the whole
/// distribution of Python inside. Returns what they can do too.
fn arknights_tools() -> (PackageInfo, Option<Vec<String>>) {
    const NAME: &str = "arknights-tools";
    if !paths::components_dir().join(NAME).join("component.json").exists() {
        return (PackageInfo::unusable(NAME, PackageStatus::Missing), None);
    }
    let package = match arknights::component::package() {
        Ok(package) if arknights::component::state().component_error.is_none() => package,
        Ok(_) => return (PackageInfo::unusable(NAME, PackageStatus::Invalid), None),
        Err(error) => return (PackageInfo::failed(NAME, &error), None),
    };
    let text = |name: &str| package.manifest[name].as_str().unwrap_or_default();
    let info = PackageInfo {
        name: NAME,
        origin: Some(PackageOrigin::Bundled),
        status: PackageStatus::Ok,
        version: version_of(text("version")),
        build: commit_of(text("sourceCommit")),
    };
    (info, Vec::<String>::deserialize(&package.manifest["capabilities"]).ok())
}

/// Whether the last start through a loader went wrong.
fn last_launch_failed(root: &Path, status_file: &str) -> bool {
    matches!(read_json(&root.join(status_file))["state"].as_str(), Some("error" | "timeout"))
}

/// The first line of a log, once it is complete. A runtime starts its log anew on every launch.
fn first_line(file: &Path) -> Option<Vec<u8>> {
    let mut line = Vec::new();
    fs::File::open(local(file)?).ok()?.take(512).read_to_end(&mut line).ok()?;
    line.truncate(line.iter().position(|byte| *byte == b'\n')? + 1);
    Some(line)
}

fn inspect_efmr(root: &Path, bundle: Option<&Bundle>, enabled: Option<bool>) -> LoaderState {
    const LOADER: &str = "EFMRLoader.exe";
    let spec = &efmr_control::SPEC;
    let manifest = bundle.map(|bundle| &bundle.manifest);
    let runtime = read_program(&root.join(spec.runtime_file));
    let identified = runtime.as_ref().map(|bytes| contains_wide(bytes, EFMR_MARK));
    let version = runtime.as_ref().filter(|_| identified == Some(true)).and_then(|bytes| (spec.read_version)(bytes));
    let runtime_matches = matches(runtime.as_deref(), bundle, spec.runtime_file);
    let loader_matches = matches(read_program(&root.join(LOADER)).as_deref(), bundle, LOADER);
    let matches_package = both(runtime_matches, loader_matches);
    let installed = both(present(&root.join(spec.runtime_file)), present(&root.join(LOADER)));
    let package_version = manifest.and_then(|manifest| version_of(manifest.version.as_deref()?));
    let log = first_line(&root.join("efmr.log")).map(|line| scan(&line, None));
    let on_disk = LocalRuntime { version: version.clone(), outdated: Some(matches_package != Some(true)) };
    let running = snapshot(&on_disk, manifest, log.as_ref(), false);
    let hdr = version.is_some() && root.join(HDR_FILE).exists() && vulkan_hdr_settings(root, version.as_deref()).enabled;
    let other_version = version.is_some() && package_version.is_some() && version != package_version;
    let findings = [
        (enabled == Some(true) && installed == Some(false), "loaderMissing"),
        (identified == Some(false), "unknownRuntime"),
        (hdr && enabled == Some(false), "hdrInactive"),
        (matches_package == Some(false) || other_version, "packageMismatch"),
        (matches!(running.comparison, Comparison::VersionMismatch | Comparison::BuildMismatch), "logMismatch"),
        (last_launch_failed(root, spec.status_file), "lastLaunchFailed"),
    ];
    LoaderState {
        installed,
        enabled,
        version,
        build: running.installed.and_then(|build| build.build),
        matches_package,
        runtime_matches_package: runtime_matches,
        loader_matches_package: loader_matches,
        findings: findings.into_iter().filter(|finding| finding.0).map(|finding| finding.1).collect(),
        ..Default::default()
    }
}

fn inspect_eff(root: &Path, bundle: Option<&Bundle>, beside_vulkan: bool) -> LoaderState {
    let spec = &eff_control::SPEC;
    let runtime = read_program(&root.join(spec.runtime_file));
    let installed = present(&root.join(spec.runtime_file));
    let switched_on = local(root.join("disabled")).map(|file| !file.exists());
    let enabled = both(installed, switched_on);
    let reads_external = runtime.as_ref().map(|bytes| memchr::memmem::find(bytes, b"EFF_ExternalData_v1").is_some());
    let has_loader = present(&root.join("EFFLoader.exe"));
    let runs = enabled == Some(true);
    let findings = [
        (runs && (has_loader == Some(false) || reads_external == Some(false)), "externalLoaderMissing"),
        (runs && beside_vulkan, "effVulkan"),
        (last_launch_failed(root, spec.status_file), "lastLaunchFailed"),
    ];
    LoaderState {
        installed,
        enabled,
        version: runtime.as_deref().and_then(eff::runtime_version),
        matches_package: matches(runtime.as_deref(), bundle, "plugin/eff.dll"),
        findings: findings.into_iter().filter(|finding| finding.0).map(|finding| finding.1).collect(),
        ..Default::default()
    }
}

/// The importer's folder, the parent of the game's Mods folder.
fn importer_root(game: Option<&GameConfig>, importer: &str) -> Option<PathBuf> {
    let chosen = game.map(|game| game.text("modFolderPath")).filter(|path| !path.is_empty());
    let mods = chosen.map_or_else(|| paths::data_root().join("XXMI").join(importer).join("Mods"), PathBuf::from);
    let mods = local(mods).filter(|mods| mods.file_name().is_some_and(|name| name.eq_ignore_ascii_case("mods")))?;
    mods.parent().map(Path::to_path_buf)
}

fn inspect_importer(root: Option<&Path>, bundles: &Bundles, enabled: Option<bool>) -> LoaderState {
    let Some(root) = root else { return LoaderState { enabled, ..Default::default() } };
    let bytes = read_program(&root.join("d3d11.dll"));
    let runtime = bytes.as_deref().filter(|bytes| !bytes.is_empty());
    let version = runtime.and_then(pe_version);
    // Another program's d3d11.dll has neither a version nor our mark.
    let is_ours = runtime.is_some_and(|bytes| version.is_some() || contains_wide(bytes, FORK_MARK));
    let backend = runtime.map(runtime_backend).filter(|backend| *backend != RuntimeBackend::Dx11 || is_ours);
    let package = match backend {
        Some(RuntimeBackend::Dx11) => bundles.get("xxmi-runtime"),
        Some(RuntimeBackend::Vulkan) => bundles.get("xxmi-runtime-vulkan"),
        _ => None,
    };
    LoaderState {
        installed: both(present(&root.join("d3d11.dll")), present(&root.join("d3dx.ini"))),
        enabled,
        matches_package: matches(runtime, package, "d3d11.dll"),
        activity: runtime.map(|_| supports_activity_channel(root)),
        version,
        backend,
        ..Default::default()
    }
}

/// Which Core EFMI has. Only its sources are compared, without the ends of their lines; the shader
/// cache is made again by the runtime.
fn inspect_core(root: Option<&Path>, bundle: Option<&Bundle>) -> CoreInfo {
    let Some(root) = root else { return CoreInfo::default() };
    let version = local(root.join("Core/EFMI/main.ini")).and_then(|script| version_of(&core_version(&script)?));
    let names: Vec<String> =
        bundle.and_then(|bundle| Deserialize::deserialize(&bundle.manifest.other.get("official")?["files"]).ok()).unwrap_or_default();
    let is_source = |name: &String| {
        let extension = Path::new(name).extension().unwrap_or_default().to_string_lossy().to_lowercase();
        name.starts_with("Core/EFMI/") && !name.contains("..") && ["ini", "hlsl"].contains(&extension.as_str())
    };
    let Some(bundle) = bundle.filter(|_| !names.is_empty() && names.iter().all(is_source)) else {
        return CoreInfo { version, channel: None };
    };
    let plain = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
    let own: Vec<_> = names.iter().map(|name| read_text(&root.join(name)).map(plain)).collect();
    let is = |prefix: &str| {
        names.iter().zip(&own).all(|(name, own)| own.is_some() && *own == bundle.read(&format!("{prefix}{name}")).map(plain))
    };
    let channel = if is("") { Some(CoreChannel::Fork) } else { is("official/").then_some(CoreChannel::Official) };
    CoreInfo { version, channel }
}

/// RenoDX for EFMI, which a start loads when its mode is `native`.
fn inspect_hdr(root: &Path, efmi: &LoaderState) -> LoaderState {
    let is_ours = |bundle: &Bundle| {
        let files = ["dxgi.dll", "renodx-endfield.addon64"];
        mi_forks::matches_source(&bundle.manifest.source, "https://github.com/Mira-Tools/renodx")
            && commit_of(&bundle.manifest.source_commit).is_some()
            && files.iter().all(|name| matches(read_program(&root.join(name)).as_deref(), Some(bundle), name) == Some(true))
    };
    let manifest: Option<Manifest> = Deserialize::deserialize(read_json(&root.join("component.json"))).ok();
    let installed = manifest.map(|manifest| Bundle { manifest, ..Default::default() }).filter(is_ours);
    let state = root.join("state.json");
    let enabled = match read_json(&state)["mode"].as_str() {
        Some(mode) => Some(mode == "native"),
        None => (present(&state) == Some(false)).then_some(false),
    };
    let unused = installed.is_none() || efmi.enabled == Some(false) || efmi.backend == Some(RuntimeBackend::Vulkan);
    LoaderState {
        installed: Some(installed.is_some()),
        enabled,
        version: installed.and_then(|bundle| version_of(bundle.manifest.version.as_deref()?)),
        findings: if enabled == Some(true) && unused { vec!["hdrMismatch"] } else { Vec::new() },
        ..Default::default()
    }
}

/// Where `ReShade.ini` lets ReShade look for add-ons, and whether it switches ours off.
fn reshade_addons(text: &str, folder: &Path) -> (PathBuf, bool) {
    let (mut addons, mut disabled, mut inside) = (folder.to_path_buf(), false, false);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line.to_uppercase().starts_with("[ADDON]");
        }
        let Some((key, value)) = line.split_once('=').filter(|_| inside) else { continue };
        match key.trim().to_lowercase().as_str() {
            "addonpath" if !value.trim().is_empty() => addons = folder.join(value.trim()),
            "disabledaddons" => disabled = value.to_lowercase().replace('-', "_").contains("wwmi_dx12"),
            _ => {}
        }
    }
    (addons, disabled)
}

fn inspect_dx12(game: Option<&GameConfig>, bundle: Option<&Bundle>) -> LoaderState {
    use dx12::packages::{ADDON, RESHADE};
    let enabled = game.map(|game| game.flag("wuwaDx12Enabled", false));
    let game_path = game.and_then(|game| local(game.text("gamePath")));
    let Some(folder) = dx12::resolve_paths(game_path.as_deref(), None).win64 else {
        let findings = if enabled == Some(true) { vec!["addonUnavailable"] } else { Vec::new() };
        return LoaderState { enabled, findings, ..Default::default() };
    };
    let settings = folder.join("ReShade.ini");
    let (addons, disabled) = if present(&settings) == Some(false) {
        (Some(folder.clone()), false)
    } else {
        // Without its settings nobody knows where ReShade looks.
        read(&settings, 2 << 20).map_or((None, false), |bytes| {
            let encoding = if bytes.starts_with(&[0xff, 0xfe]) { encoding_rs::UTF_16LE } else { encoding_rs::UTF_8 };
            let (addons, disabled) = reshade_addons(&encoding.decode_with_bom_removal(&bytes).0, &folder);
            (Some(addons), disabled)
        })
    };
    let addon = addons.map(|folder| folder.join(ADDON));
    let bytes = addon.as_deref().and_then(read_program);
    let matches_package = matches(bytes.as_deref(), bundle, ADDON);
    let installed = addon.as_deref().and_then(present);
    let unusable = installed != Some(true) || present(&folder.join(RESHADE)) != Some(true) || disabled;
    LoaderState {
        installed,
        enabled,
        version: match matches_package {
            Some(true) => bundle.and_then(|bundle| version_of(bundle.manifest.version.as_deref()?)),
            _ => bytes.as_deref().and_then(pe_version),
        },
        matches_package,
        findings: if enabled == Some(true) && unusable { vec!["addonUnavailable"] } else { Vec::new() },
        ..Default::default()
    }
}

/// Reads everything. Verifying the packages takes most of the time.
pub fn inspect() -> Report {
    let config = config::current();
    let ((mut packages, bundles), (tools, protocols)) = std::thread::scope(|scope| {
        let tools = scope.spawn(arknights_tools);
        let packages = packages();
        (packages, tools.join().unwrap_or_else(|_| (PackageInfo::unusable("arknights-tools", PackageStatus::Invalid), None)))
    });
    let mut report = Report {
        config_known: config.value("games").is_array(),
        active_game_id: config.active_game_id().filter(|id| builtin_game(id).is_some()),
        ..Default::default()
    };
    let data = paths::data_root();
    for definition in &BUILTIN_GAMES {
        let game = config.game(definition.id);
        let game = game.as_ref();
        let primary = game.and_then(current_primary_loader).map(|loader| loader.id);
        let mode = game.and_then(direct_launch_mode);
        let enabled = game.map(|game| {
            let off: Vec<String> = game.get("disabledLoaders");
            definition.loaders.len() == 1 || !primary.is_some_and(|primary| off.iter().any(|id| id == primary))
        });
        report.games.insert(definition.id, LaunchState { current_loader: primary, mode: mode.filter(|_| enabled != Some(false)) });
        let mut add = |id: &'static str, state: LoaderState| {
            report.loaders.insert((definition.id, id), state);
        };
        if definition.id == ARKNIGHTS {
            let builds_whole = protocols.as_ref().is_none_or(|all| all.iter().any(|name| name == "in-place-bundle-build-v1"));
            add(
                "arknights",
                LoaderState {
                    installed: match tools.status {
                        PackageStatus::Ok => Some(true),
                        PackageStatus::Missing => Some(false),
                        PackageStatus::Invalid | PackageStatus::Unreadable => None,
                    },
                    enabled,
                    version: tools.version.clone(),
                    build: tools.build.clone(),
                    findings: if builds_whole { Vec::new() } else { vec!["buildUnsupported"] },
                    protocols: protocols.clone(),
                    ..Default::default()
                },
            );
        } else if definition.id == AZUR_PROMILIA {
            add("apmi", inspect_importer(Some(&data.join("APMI")), &bundles, enabled));
        } else if let Some(importer) = definition.importer
            && let Some(loader) = definition.loaders.iter().find(|loader| loader.label == importer)
        {
            let root = importer_root(game, importer);
            let runs = primary == Some(loader.id) && enabled == Some(true) && mode != Some(LaunchMode::WwmiDx12);
            let mut state = inspect_importer(root.as_deref(), &bundles, game.map(|_| runs));
            if runs && state.installed == Some(false) && game.is_some_and(|game| !game.text("gamePath").is_empty()) {
                state.findings.push("importerIncomplete");
            }
            if definition.id == ENDFIELD {
                if state.backend == Some(RuntimeBackend::VulkanNative) {
                    state.findings.push("legacyNative");
                }
                state.core = Some(inspect_core(root.as_deref(), bundles.get("efmi-core")));
                add("endfield-hdr", inspect_hdr(&data.join("RenoDX").join("Endfield"), &state));
                let runs_efmr = primary == Some("efmr") && enabled == Some(true);
                let mut efmr = inspect_efmr(&data.join("EFMR"), bundles.get("efmr"), game.map(|_| runs_efmr));
                let is_missing = |package: &PackageInfo| package.name == "efmr" && package.status == PackageStatus::Missing;
                if runs_efmr && packages.iter().any(is_missing) {
                    efmr.findings.insert(0, "packageMissing");
                }
                add("efmr", efmr);
                let beside_vulkan = runs_efmr || runs && state.backend == Some(RuntimeBackend::Vulkan);
                add("eff", inspect_eff(&data.join("EFF"), bundles.get("eff"), beside_vulkan));
            }
            if definition.id == WUTHERING_WAVES {
                add("wwmi-dx12", inspect_dx12(game, bundles.get("wwmi-dx12-qaqr")));
            }
            add(loader.id, state);
        } else if mode == Some(LaunchMode::Pak) {
            // Aurora is a program of its own. Without a picked copy only the registry knows its
            // place, which is not asked here.
            let picked = game.map(|game| game.text("pakLoaderPath")).filter(|path| !path.is_empty());
            let installed = picked.and_then(|picked| present(Path::new(&picked)));
            add("pak", LoaderState { installed, enabled, ..Default::default() });
        }
    }
    packages.push(tools);
    report.packages = packages;
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A DLL that is nothing but a version resource and a mark.
    fn dll(revision: u32, mark: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        for value in [0xfeef_04bd, 0, 0x1_0001, revision, 0x2_0000, 35 << 16 | revision] {
            bytes.extend(u32::to_le_bytes(value));
        }
        bytes.extend(mark.encode_utf16().flat_map(u16::to_le_bytes));
        bytes
    }

    fn bundle(version: &str, files: &[(&str, &[u8])]) -> Bundle {
        let files = files.iter().map(|(name, bytes)| ((*name).to_owned(), sha256(bytes))).collect();
        let manifest = Manifest { source_commit: "b".repeat(40), version: Some(version.into()), files, ..Default::default() };
        Bundle { manifest, ..Default::default() }
    }

    fn folder() -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(folder.path()).unwrap().to_string_lossy().trim_start_matches(r"\\?\").into();
        (folder, root)
    }

    #[test]
    fn efmr_on_disk_its_package_and_its_last_log_are_told_apart() {
        let (_folder, root) = folder();
        let package = bundle("1.1.0.261", &[("efmr.dll", &dll(261, EFMR_MARK)), ("EFMRLoader.exe", b"loader")]);
        assert_eq!(inspect_efmr(&root, Some(&package), Some(true)).findings, ["loaderMissing"]);
        fs::write(root.join("efmr.dll"), dll(253, EFMR_MARK)).unwrap();
        fs::write(root.join("EFMRLoader.exe"), "loader").unwrap();
        fs::write(root.join("efmr-hdr.ini"), "[hdr]\nenabled=on\n").unwrap();
        fs::write(root.join("efmr.log"), "EFMR ready 1.1.0.252 123456789abc\r\nmore").unwrap();
        fs::write(root.join("loader-status.json"), r#"{"state":"error"}"#).unwrap();
        let old = inspect_efmr(&root, Some(&package), Some(false));
        assert_eq!((old.version.as_deref(), old.build.as_deref()), (Some("1.1.0.253"), None));
        assert_eq!((old.runtime_matches_package, old.loader_matches_package), (Some(false), Some(true)));
        assert_eq!(old.findings, ["hdrInactive", "packageMismatch", "logMismatch", "lastLaunchFailed"]);
        fs::write(root.join("efmr.dll"), dll(261, EFMR_MARK)).unwrap();
        let current = inspect_efmr(&root, Some(&package), Some(true));
        assert_eq!((current.matches_package, current.build), (Some(true), Some("b".repeat(12))));
        fs::write(root.join("efmr.dll"), dll(261, "other")).unwrap();
        let foreign = inspect_efmr(&root, Some(&package), Some(true));
        assert_eq!(foreign.version, None);
        assert!(foreign.findings.contains(&"unknownRuntime"));
    }

    #[test]
    fn eff_needs_its_loader_and_no_vulkan_runtime() {
        let (_folder, root) = folder();
        let mut runtime = dll(14, "");
        runtime.extend(b"EFF_ExternalData_v1");
        fs::write(root.join("eff.dll"), &runtime).unwrap();
        let state = inspect_eff(&root, None, true);
        assert_eq!((state.version.as_deref(), state.enabled), (Some("2.0.35.14"), Some(true)));
        assert_eq!(state.findings, ["externalLoaderMissing", "effVulkan"]);
        fs::write(root.join("disabled"), "").unwrap();
        let state = inspect_eff(&root, None, true);
        assert_eq!((state.enabled, state.findings), (Some(false), vec![]));
    }

    #[test]
    fn an_importer_is_the_folder_beside_its_mods() {
        let (_folder, root) = folder();
        let game = |mods: PathBuf| {
            let Value::Object(fields) = json!({ "modFolderPath": mods }) else { unreachable!() };
            GameConfig(fields)
        };
        assert_eq!(importer_root(Some(&game(root.join("alternate\\Mods"))), "EFMI"), Some(root.join("alternate")));
        assert_eq!(importer_root(Some(&game(root.join("alternate\\Other"))), "EFMI"), None);
        assert_eq!(importer_root(Some(&game(r"\\network\share\Mods".into())), "EFMI"), None);
        let bundles = Bundles::from([("xxmi-runtime-vulkan", bundle("1", &[("d3d11.dll", &dll(5, mi_forks::VULKAN_MARK))]))]);
        assert_eq!(inspect_importer(Some(&root), &bundles, None).installed, Some(false));
        fs::write(root.join("d3d11.dll"), dll(5, mi_forks::VULKAN_MARK)).unwrap();
        fs::write(root.join("d3dx.ini"), "").unwrap();
        let state = inspect_importer(Some(&root), &bundles, None);
        assert_eq!((state.installed, state.backend, state.matches_package), (Some(true), Some(RuntimeBackend::Vulkan), Some(true)));
        assert_eq!(state.activity, Some(false));
        assert_eq!(inspect_importer(None, &bundles, None).installed, None);
    }

    #[test]
    fn hdr_counts_as_on_by_its_saved_mode() {
        let (_folder, root) = folder();
        let efmi = LoaderState { enabled: Some(true), backend: Some(RuntimeBackend::Vulkan), ..Default::default() };
        assert_eq!(inspect_hdr(&root, &efmi).enabled, Some(false));
        fs::write(root.join("state.json"), r#"{"protocol":1,"mode":"native"}"#).unwrap();
        let state = inspect_hdr(&root, &efmi);
        assert_eq!((state.enabled, state.installed, state.findings), (Some(true), Some(false), vec!["hdrMismatch"]));
        fs::write(root.join("state.json"), "{").unwrap();
        assert_eq!(inspect_hdr(&root, &efmi).enabled, None);
    }

    #[test]
    fn reshade_may_look_elsewhere_and_switch_the_addon_off() {
        let folder = Path::new(r"C:\Game");
        let text = "[GENERAL]\nAddonPath=wrong\n[ADDON]\nAddonPath = .\\addons\nDisabledAddons=x,WWMI-DX12@wwmi_dx12.addon64\n[OTHER]\nDisabledAddons=";
        assert_eq!(reshade_addons(text, folder), (folder.join(r".\addons"), true));
        assert_eq!(reshade_addons("", folder), (folder.to_path_buf(), false));
    }

    #[test]
    fn versions_and_commits_are_plain() {
        for version in ["1.2.3", "1.4.4.11", "1.2.2-nhd.30.13"] {
            assert_eq!(version_of(version).as_deref(), Some(version));
        }
        for version in ["1.2", "PrivateSample_123456", "1.2.3-x", "1.2.123456"] {
            assert_eq!(version_of(version), None, "{version}");
        }
        assert_eq!(commit_of(&"a".repeat(40)), Some("a".repeat(12)));
        assert_eq!(commit_of("x"), None);
    }
}
