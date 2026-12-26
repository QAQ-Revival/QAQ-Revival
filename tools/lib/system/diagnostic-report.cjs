"use strict";

// Read an installation from a separate process. Never load code from the
// installation, initialise the app/config store, enumerate Mods or open a pipe.
const { matchesSource } = require("../install/component-source.cjs");
const fs = require("node:fs");
const path = require("node:path");
const { createHash } = require("node:crypto");
const { PACKAGES, createComponentPackages } = require("../install/component-packages.cjs");
const { bundleDirectory, peVersion, runtimeBackend, EFMR_MARK, hasForkMark } = require("../install/mi-forks.cjs");
const { BUILTIN_GAMES, BUILTIN_GAME_MAP, currentPrimaryLoader } = require("../games/definitions.cjs");
const { IMPORTERS } = require("../runtime/data-paths.cjs");
const { scan, snapshot } = require("../games/endfield/native-runtime.cjs");
const { HDR_FILE, vulkanHdrSettings } = require("../games/endfield/native-hdr.cjs");
const { supportsActivityChannel } = require("../overlay/activity-channel.cjs");
const { loaderCapabilities } = require("./diagnostic-capabilities.cjs");

const digest = bytes => createHash("sha256").update(bytes).digest("hex");
function getDirectLaunchMode(game) {
  if (game?.id === 'arknights') return 'ARKNIGHTS';
  if (game?.id === 'wuthering-waves' && game.wuwaDx12Enabled === true) return 'WWMI-DX12';
  if (game?.id === 'endfield' && currentPrimaryLoader(game)?.id === 'efmr') return 'EFMR';
  const importer = { 'genshin-impact': 'GIMI', endfield: 'EFMI', 'wuthering-waves': 'WWMI', zzz: 'ZZMI', 'honkai-star-rail': 'SRMI' }[game?.id];
  if (importer) return importer;
  if (game?.id === 'neverness-to-everness' || game?.id === 'silver-palace') return 'PAK';
  if (game?.id === 'azur-promilia') return 'APMI';
  return null;
}

function effVersion(bytes) {
  const fixed = bytes ? bytes.indexOf(Buffer.from([0xbd, 0x04, 0xef, 0xfe])) : -1;
  if (fixed < 0 || fixed + 24 > bytes.length) return null;
  const high = bytes.readUInt32LE(fixed + 16), low = bytes.readUInt32LE(fixed + 20);
  const parts = [high >>> 16, high & 0xffff, low >>> 16, low & 0xffff];
  // EFF numbers releases with three parts and leaves the fourth at zero.
  return (parts[3] ? parts : parts.slice(0, 3)).join(".");
}

const isFile = file => {
  try {
    return !!file && fs.statSync(file).isFile();
  } catch {
    return false;
  }
};
const fileHash = file => isFile(file) ? digest(fs.readFileSync(file)) : null;

// A package that only ships with the installation, in the shape the component packages of the forks have.
function bundledPackage(roots, name, source) {
  return {
    active() {
      const directory = bundleDirectory(roots(), name);
      const manifest = JSON.parse(fs.readFileSync(path.join(directory, "component.json"), "utf8"));
      const files = Object.fromEntries(Object.keys(manifest.files || {}).map(relative => [relative, path.resolve(directory, relative)]));
      const intact = ([relative, file]) => file.startsWith(directory + path.sep) && fileHash(file) === manifest.files[relative];
      if (manifest.source !== source || !/^[a-f0-9]{40}$/.test(manifest.sourceCommit || "") || !Object.entries(files).every(intact)) throw Error(`Invalid component package: ${name}`);
      return { manifest, files };
    }
  };
}

const versionOf = value => typeof value === "string" && /^\d{1,5}(?:\.\d{1,5}){2}(?:-nhd\.\d{1,5})?(?:\.\d{1,5}){0,2}$/.test(value) ? value : null;
const buildOf = value => typeof value === "string" && /^[a-f0-9]{40}$/.test(value) ? value.slice(0, 12) : null;
const both = (...values) => values.includes(false) ? false : values.includes(null) ? null : true;

// Ignore network/device paths, drive-relative names and links. Never use a
// config value as an output field, including on an error path.
function localPath(value, base) {
  if (typeof value !== "string" || !value.trim() || /^(?:[\\/]{2}|[a-z]:(?![\\/]))|[\0\r\n]/i.test(value.trim())) return null;
  if (!base && !path.isAbsolute(value.trim())) return null;
  const file = path.resolve(base || "", value.trim());
  if (file.slice(path.parse(file).root.length).includes(":")) return null;
  let current = path.parse(file).root;
  try {
    for (const name of file.slice(current.length).split(path.sep)) {
      current = path.join(current, name);
      const stat = fs.lstatSync(current, { throwIfNoEntry: false });
      if (!stat) break;
      if (stat.isSymbolicLink()) return null;
    }
    return file;
  } catch { return null; }
}

function present(file, marker = false) {
  if (!file) return null;
  try {
    const stat = fs.lstatSync(file, { throwIfNoEntry: false });
    return stat?.isSymbolicLink() ? null : marker ? !!stat : !!stat?.isFile();
  } catch { return null; }
}

function read(file, limit = 64 * 1024 * 1024) {
  if (!file) return null;
  try {
    const stat = fs.lstatSync(file);
    return stat.isFile() && stat.size <= limit ? fs.readFileSync(file) : null;
  } catch { return null; }
}
function json(file) {
  const bytes = read(file, 16 * 1024 * 1024);
  if (!bytes) return null;
  try {
    const value = JSON.parse(bytes.toString("utf8").replace(/^\uFEFF/, ""));
    return value && typeof value === "object" && !Array.isArray(value) ? value : null;
  } catch { return null; }
}
const matches = (bytes, expected) => bytes && expected ? digest(bytes) === expected : null;

// Only active() validates and selects a local package. check() / update() and
// the cached online catalog are deliberately outside this report.
function packages(installRoot, dataRoot) {
  const roots = [installRoot, path.join(installRoot, "resources")];
  const storeRoot = path.join(dataRoot, "Components");
  const getPackage = createComponentPackages({ roots, storeRoot });
  const bundles = {}, components = {};
  function inspect(name, load) {
    try {
      const bundle = load();
      const { manifest, origin } = bundle;
      const version = name === "xxmi-runtime" ? PACKAGES[name].version(bundle) : manifest.version;
      components[name] = { status: "ok", origin, version: versionOf(version), build: buildOf(manifest.sourceCommit) };
      bundles[name] = bundle;
    } catch (error) {
      const status = error.code === "bundleMissing" ? "missing" : ["EACCES", "EPERM"].includes(error.code) ? "unreadable" : "invalid";
      components[name] = { status, origin: null, version: null, build: null };
    }
  }
  for (const name of Object.keys(PACKAGES)) inspect(name, () => getPackage(name).active());

  // These two tools ship with the manager. Check just the entry points, not
  // the whole Python distribution or any of the generated game bundles.
  function tool(name, sources, entries) {
    inspect(name, () => {
      const dir = bundleDirectory(roots, name);
      const manifest = json(localPath("component.json", dir));
      if (manifest?.protocol !== 1 || !sources.some(source => matchesSource(manifest.source, source)) ||
          !entries.every(file => matches(read(localPath(file, dir)), manifest.files?.[file]))) throw Error();
      return { manifest, origin: "bundled" };
    });
  }
  tool("arknights-tools", ["https://github.com/Mira-Tools/Arknights-Mod-Tools"],
    ["loader/ArkLoader.exe", "loader/ArkRuntime.dll", "ArknightsTools/ArknightsTools.exe"]);
  inspect("apmi-core", () => ({ ...bundledPackage(() => roots, "apmi-core", "https://github.com/myparsleycat/APMI-Package").active(), origin: "bundled" }));
  return { components, bundles };
}

function lastLaunch(root) {
  const state = json(localPath("loader-status.json", root))?.state;
  return ["loaded", "error", "timeout"].includes(state) ? state : null;
}

// The runtime opens a fresh log on launch. Use only the first complete line,
// through the same version and build parser as the settings page.
function logHeader(file) {
  if (!present(file)) return null;
  let fd;
  try {
    fd = fs.openSync(file, "r");
    const bytes = Buffer.alloc(512);
    const count = fs.readSync(fd, bytes, 0, bytes.length, 0);
    const end = bytes.indexOf(10);
    return end < 0 || end >= count ? null : scan(bytes.subarray(0, end + 1));
  } catch { return null; }
  finally { if (fd !== undefined) fs.closeSync(fd); }
}

function inspectEfmr(root, bundle) {
  const file = localPath("efmr.dll", root), loader = localPath("EFMRLoader.exe", root);
  const runtime = read(file), manifest = bundle?.manifest;
  const identified = runtime ? runtime.includes(EFMR_MARK) : null;
  const version = identified ? peVersion(runtime) : null;
  const runtimeMatchesPackage = matches(runtime, manifest?.files["efmr.dll"]);
  const loaderMatchesPackage = matches(read(loader), manifest?.files["EFMRLoader.exe"]);
  const matchesPackage = both(runtimeMatchesPackage, loaderMatchesPackage);
  const packageVersion = versionOf(manifest?.version);
  const { installed, loaded, comparison } = snapshot({ nativeVersion: version, nativeOutdated: matchesPackage !== true },
    manifest, logHeader(localPath("efmr.log", root)));
  const hdr = version && localPath(HDR_FILE, root) ? vulkanHdrSettings(root, version).enabled : null;
  return {
    installed: both(present(file), present(loader)), identified, version, build: installed?.build ?? null,
    hdrEnabled: hdr ? hdr === "on" : null,
    packageVersion, versionMatchesPackage: version && packageVersion ? version === packageVersion : null,
    matchesPackage, runtimeMatchesPackage, loaderMatchesPackage,
    lastLog: loaded, logComparison: comparison, lastLaunch: lastLaunch(root),
    capabilities: loaderCapabilities("efmr", { version })
  };
}

function inspectEff(root, bundle) {
  const file = localPath("eff.dll", root), runtime = read(file);
  const installed = present(file), disabled = present(localPath("disabled", root), true);
  const external = runtime ? runtime.includes("EFF_ExternalData_v1") : null;
  const version = effVersion(runtime);
  return {
    installed, enabled: both(installed, disabled === null ? null : !disabled), version,
    external, loaderPresent: present(localPath("EFFLoader.exe", root)),
    matchesPackage: matches(runtime, bundle?.manifest.files["plugin/eff.dll"]),
    lastLaunch: lastLaunch(root), capabilities: loaderCapabilities("eff", { version })
  };
}

// The importer's folder is the parent of the game's Mods folder, as in install/xxmi.cjs, without the config singleton.
function importerRoot(game, name, dataRoot) {
  const mods = typeof game?.modFolderPath === "string" && game.modFolderPath ? localPath(game.modFolderPath) : localPath(`XXMI/${name}/Mods`, dataRoot);
  return mods && path.basename(mods).toLowerCase() === "mods" ? path.dirname(mods) : null;
}

function inspectMi(id, root, bundles) {
  const file = localPath("d3d11.dll", root), bytes = read(file);
  const installed = root ? both(present(file), present(localPath("d3dx.ini", root))) : null;
  const version = bytes && peVersion(bytes);
  const detected = bytes?.length ? runtimeBackend(bytes) : null;
  const marked = bytes && hasForkMark(bytes);
  const backend = detected === "dx11" && !version && !marked ? null : detected;
  const pkg = backend === "dx11" ? "xxmi-runtime" : backend === "vulkan" ? "xxmi-runtime-vulkan" : null;
  const matchesPackage = matches(bytes, bundles[pkg]?.manifest.files["d3d11.dll"]);
  const activityChannel = bytes?.length && bytes.length <= 32 * 1024 * 1024 ? supportsActivityChannel(root) : null;
  const info = {
    installed, version, backend, matchesPackage,
    fork: matchesPackage === true || marked ? true : null,
    capabilities: loaderCapabilities(id, { activityChannel })
  };
  if (id === "efmi") info.core = inspectCore(root, bundles["efmi-core"]);
  return info;
}

// As in mi-forks, compare only the source files, ignoring line endings and
// the generated shader cache. Never use a path from an unvalidated manifest.
function inspectCore(root, bundle) {
  const main = read(localPath("Core/EFMI/main.ini", root), 1024 * 1024);
  const parts = /^global\s+\$version\s*=\s*(\d+)\.(\d)(\d*)/m.exec(main?.toString("utf8"));
  const version = parts ? versionOf([parts[1], parts[2], parts[3] || 0].join(".")) : null;
  const identity = bundle?.manifest.official.files;
  let channel = null;
  if (root && Array.isArray(identity) && identity.length && identity.every(name =>
    typeof name === "string" && /^Core\/EFMI\/(?:Shaders\/)?[\w.-]+\.(ini|hlsl)$/i.test(name) && bundle.files[name] && bundle.files["official/" + name])) {
    const text = file => read(file)?.toString("utf8").replace(/\r\n/g, "\n");
    const local = identity.map(name => text(localPath(name, root)));
    const same = prefix => identity.every((name, i) => local[i] !== undefined && local[i] === text(bundle.files[prefix + name]));
    channel = same("") ? "fork" : same("official/") ? "official" : null;
  }
  return { version, channel };
}

function inspectHdr(dataRoot) {
  const root = localPath("RenoDX/Endfield", dataRoot);
  const manifest = json(localPath("component.json", root));
  const installed = matchesSource(manifest?.source, "https://github.com/Mira-Tools/renodx") && !!buildOf(manifest.sourceCommit)
    && ["dxgi.dll", "renodx-endfield.addon64"].every(name => matches(read(localPath(name, root)), manifest.files?.[name]));
  const state = localPath("state.json", root), mode = json(state)?.mode;
  const enabled = mode ? mode === "native" : present(state) === false ? false : null;
  return { installed, enabled, version: installed ? versionOf(manifest.version) : null };
}

function inspectDx12(game, bundle) {
  const gamePath = localPath(game?.gamePath);
  let folder = gamePath ? path.dirname(gamePath) : "";
  for (let level = 0; folder && level < 6; level++) {
    if (isFile(path.join(folder, "Wuthering Waves.exe"))) break;
    const parent = path.dirname(folder);
    folder = parent === folder ? "" : parent;
  }
  const root = folder && isFile(path.join(folder, "Wuthering Waves.exe"))
    ? localPath("Client/Binaries/Win64", folder) : null;
  const ini = localPath("ReShade.ini", root);
  let dir = root, disabled = null;
  if (present(ini) !== false) {
    const bytes = read(ini, 2 * 1024 * 1024);
    if (!bytes) dir = null;
    else {
      const text = bytes.toString(bytes[0] === 255 && bytes[1] === 254 ? "utf16le" : "utf8").replace(/^\uFEFF/, "");
      let addon = false;
      disabled = false;
      for (const line of text.split(/\r?\n/)) {
        if (/^\s*\[/.test(line)) addon = /^\s*\[ADDON\]/i.test(line);
        if (!addon) continue;
        const setting = /^\s*(AddonPath|DisabledAddons)\s*=\s*(.+)$/i.exec(line);
        if (setting?.[1].toLowerCase() === "addonpath") dir = localPath(setting[2], root);
        if (setting?.[1].toLowerCase() === "disabledaddons") disabled = /wwmi[-_]dx12/i.test(setting[2]);
      }
    }
  }
  const file = localPath("wwmi_dx12.addon64", dir), bytes = read(file);
  const matchesPackage = matches(bytes, bundle?.manifest.files["wwmi_dx12.addon64"]);
  return {
    enabled: game ? game.wuwaDx12Enabled === true : null, installed: present(file), disabled,
    reshade: present(localPath("dxgi.dll", root)), matchesPackage,
    version: matchesPackage ? versionOf(bundle.manifest.version) : bytes && peVersion(bytes)
  };
}

function managerExecutable(installRoot) {
  const mira = present(localPath("Mira.exe", installRoot));
  if (mira !== false) return mira;
  // When both names ship, QAQ-Revival.exe is only a shortcut forwarder.
  const manifest = json(localPath("release-manifest.json", installRoot)) ?? json(localPath("installed-payload-manifest.json", installRoot));
  if (Object.hasOwn(manifest?.files ?? {}, "Mira.exe")) return false;
  return present(localPath("QAQ-Revival.exe", installRoot));
}

function inspectInstallation({ installRoot, dataRoot = path.join(installRoot, "data"), userData }) {
  const app = localPath("resources/app", installRoot);
  const version = versionOf(json(localPath("package.json", app))?.version);
  const file = localPath("config.json", userData);
  const config = json(file);
  const games = Array.isArray(config?.games) ? config.games : [];
  const manager = {
    version, executable: managerExecutable(installRoot),
    main: present(localPath("out/main/index.js", app)),
    config: present(file) === false ? "missing" : Array.isArray(config?.games) ? "ok" : "invalid",
    activeGameId: BUILTIN_GAME_MAP.has(config?.activeGameId) ? config.activeGameId : null
  };
  const { components, bundles } = packages(installRoot, dataRoot);
  const loaders = {}, projections = [];
  for (const definition of BUILTIN_GAMES) {
    const { id, loaders: declared } = definition;
    const game = games.find(item => item?.id === id);
    const primary = currentPrimaryLoader(game)?.id || null;
    const disabled = Array.isArray(game?.disabledLoaders) ? game.disabledLoaders : [];
    const mode = getDirectLaunchMode(game);
    const enabled = game ? declared.length === 1 || !disabled.includes(primary) : null;
    projections.push({ id, currentLoader: primary, launchMode: enabled === false ? "DIRECT" : mode,
      gameConfigured: game ? !!game.gamePath : null });
    if (id === "endfield") {
      loaders.efmr = { ...inspectEfmr(path.join(dataRoot, "EFMR"), bundles.efmr), enabled: game ? primary === "efmr" && enabled : null };
      loaders.eff = inspectEff(path.join(dataRoot, "EFF"), bundles.eff);
    }
    if (IMPORTERS[id]) {
      const name = IMPORTERS[id], key = name.toLowerCase();
      loaders[key] = { ...inspectMi(key, importerRoot(game, name, dataRoot), bundles), enabled: game ? primary === key && enabled && mode !== "WWMI-DX12" : null };
      if (key === "efmi") loaders["endfield-hdr"] = inspectHdr(dataRoot);
      if (key === "wwmi") loaders["wwmi-dx12"] = inspectDx12(game, bundles["wwmi-dx12-qaqr"]);
    } else if (id === "arknights") {
      const ark = components["arknights-tools"], protocols = bundles["arknights-tools"]?.manifest.capabilities;
      loaders.arknights = { installed: ark.status === "ok", enabled, version: ark.version, build: ark.build,
        capabilities: loaderCapabilities("arknights", { protocols }) };
    } else if (id === "azur-promilia") {
      loaders.apmi = { ...inspectMi("apmi", localPath("APMI", dataRoot), bundles), enabled };
    } else if (mode === "PAK") {
      // Aurora is a program of its own. Without a picked copy only the registry knows its place, which is not asked here.
      loaders[`${id}/pak`] = { enabled, installed: game?.pakLoaderPath ? present(localPath(game.pakLoaderPath)) : null, version: null };
    }
  }
  const report = { schemaVersion: 1, offline: true, manager, components, games: projections, loaders };
  return { ...report, findings: diagnose(report) };
}

function diagnose({ manager, components, games, loaders }) {
  const findings = [];
  const add = (code, target) => findings.push({ code, target });
  if (!manager.version || !manager.main || !manager.executable) add("managerIncomplete", "manager");
  if (manager.config !== "ok") add("configUnavailable", "manager");
  for (const [id, item] of Object.entries(components)) {
    if (item.status === "invalid" || item.status === "unreadable") add("packageInvalid", id);
  }
  const { efmr, eff, efmi, arknights } = loaders;
  if (efmr.enabled && components.efmr.status === "missing") add("packageMissing", "efmr");
  if (efmr.enabled && efmr.installed === false) add("loaderMissing", "efmr");
  if (efmr.identified === false) add("unknownRuntime", "efmr");
  if (efmr.hdrEnabled && efmr.enabled === false) add("hdrInactive", "efmr");
  if (efmr.matchesPackage === false || efmr.versionMatchesPackage === false) add("packageMismatch", "efmr");
  if (["versionMismatch", "buildMismatch"].includes(efmr.logComparison)) add("logMismatch", "efmr");
  if (eff.enabled && (eff.loaderPresent === false || eff.external === false)) add("externalLoaderMissing", "eff");
  if (eff.enabled && (efmr.enabled || efmi.enabled && efmi.backend === "vulkan")) add("effVulkan", "eff");
  for (const [game, name] of Object.entries(IMPORTERS)) {
    const id = name.toLowerCase(), mi = loaders[id];
    if (mi.enabled && mi.installed === false && games.find(item => item.id === game).gameConfigured) add("importerIncomplete", id);
  }
  if (efmi.backend === "vulkan-native") add("legacyNative", "efmi");
  const hdr = loaders["endfield-hdr"], dx12 = loaders["wwmi-dx12"];
  if (hdr.enabled && (!hdr.installed || efmi.enabled === false || efmi.backend === "vulkan")) add("hdrMismatch", "endfield-hdr");
  if (dx12.enabled && (!dx12.installed || !dx12.reshade || dx12.disabled)) add("addonUnavailable", "wwmi-dx12");
  if (arknights.capabilities.some(row => row.id === "inPlaceBuild" && row.supported === false)) add("buildUnsupported", "arknights");
  for (const id of ["efmr", "eff"]) {
    const item = loaders[id];
    if (["error", "timeout"].includes(item.lastLaunch)) add("lastLaunchFailed", id);
    if (item.enabled && item.installed && item.capabilities.some(row => row.supported === false)) add("versionTooOld", id);
  }
  return findings;
}

module.exports = { inspectInstallation, localPath };
