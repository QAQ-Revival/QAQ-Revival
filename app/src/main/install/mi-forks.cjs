"use strict";

const { matchesSource } = require("./component-source.cjs");
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const i18n = require("../../shared/i18n/core.cjs");
const SUPPORTED = { endfield: "EFMI", "wuthering-waves": "WWMI", "genshin-impact": "GIMI", zzz: "ZZMI", "honkai-star-rail": "SRMI" };
const RUNTIME_FILE = "d3d11.dll";
const EFMI_FILES = ["Core/EFMI/MergedSkeleton.ini", "Core/EFMI/Shaders/MergedSkeleton_InstanceConfigOverrider_ConstantBuffer.hlsl", "Core/EFMI/Shaders/MergedSkeleton_InstanceConfigOverrider_ConstantBuffer.cs_5_0.8000.bin"];
// Every build of the forks carries its repository in the version resource, so older builds still identify themselves.
// The DX11 fork is XXMI-Libs-Package and the Vulkan one XXMI-Libs-Vulkan, which was a branch of the former until 2026-11.
const FORK_MARKS = ["Mira-Tools", "QAQ-Revival"].map(owner => Buffer.from(`${owner}/XXMI-Libs-`, "utf16le"));
function hasForkMark(bytes) {
  return FORK_MARKS.some(mark => bytes.includes(mark));
}
// Only builds with the Vulkan backend read this setting, whichever branch or release they came from.
const VULKAN_MARK = Buffer.from("extended_rendering", "utf16le");
// The native Vulkan runtime as EFMI's d3d11.dll, before it became EFMR. Only recognised so it can be moved out.
const NATIVE_VULKAN_MARK = Buffer.from("QAQ-Revival/EF-Vulkan-Libs", "utf16le");
const EFMR_MARK = Buffer.from("QAQ-Revival/EFMR", "utf16le");
// Keep the legacy package ID "vulkan" for the DX12 bridge and its existing update catalog.
function runtimeBackend(bytes) {
  if (bytes.includes(NATIVE_VULKAN_MARK)) return "vulkan-native";
  return bytes.includes(VULKAN_MARK) ? "vulkan" : "dx11";
}
const hash = value => crypto.createHash("sha256").update(value).digest("hex");
const fileHash = file => fs.existsSync(file) ? hash(fs.readFileSync(file)) : null;
const textHash = file => fs.existsSync(file) ? hash(fs.readFileSync(file, "utf8").replace(/\r\n/g, "\n")) : null;
const error = (code, values) => Object.assign(Error(i18n.t(`settings.mi.fork.${code}`, values)), { code });
function plain(file) {
  for (let current = path.resolve(file); current !== path.dirname(current); current = path.dirname(current)) if (fs.existsSync(current) && fs.lstatSync(current).isSymbolicLink()) throw error("invalidBundle");
}
function writeAtomic(file, bytes) {
  plain(file);
  if (bytes === null) { if (fs.existsSync(file)) fs.unlinkSync(file); return; }
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const temporary = file + ".qaqr-update-" + crypto.randomUUID();
  try { fs.writeFileSync(temporary, bytes); fs.renameSync(temporary, file); }
  finally { if (fs.existsSync(temporary)) fs.unlinkSync(temporary); }
}
function bundleDirectory(roots, name) {
  const directory = roots.map(root => path.join(root, "local-components", name)).find(root => fs.existsSync(path.join(root, "component.json")));
  if (!directory) throw error("bundleMissing");
  return directory;
}
function loadBundle(roots, name, repository) {
  return loadBundleAt(bundleDirectory(roots, name), repository);
}
function loadBundleAt(directory, repository) {
  plain(directory);
  const manifest = JSON.parse(fs.readFileSync(path.join(directory, "component.json"), "utf8"));
  if (!matchesSource(manifest.source, `https://github.com/Mira-Tools/${repository}`) || !/^[a-f0-9]{40}$/.test(manifest.sourceCommit || "") || !manifest.files) throw error("invalidBundle");
  const files = {};
  for (const [relative, digest] of Object.entries(manifest.files)) {
    const file = path.resolve(directory, relative);
    if (!file.startsWith(directory + path.sep) || !/^[a-f0-9]{64}$/.test(digest)) throw error("invalidBundle");
    plain(file);
    if (fileHash(file) !== digest) throw error("invalidBundle");
    files[relative] = file;
  }
  return { manifest, files };
}
function coreVersion(ctx) {
  try {
    const main = fs.readFileSync(path.join(ctx.root, "Core", ctx.importer, ctx.importer === "WWMI" ? "WuWa-Model-Importer.ini" : "main.ini"), "utf8");
    const match = /^global\s+\$(?:wwmi_)?version\s*=\s*(\d+)\.(\d)(\d*)/m.exec(main);
    return match ? `${match[1]}.${match[2]}.${match[3] || 0}` : null;
  } catch {
    return null;
  }
}
function peVersion(bytes) {
  const fixedInfo = bytes.indexOf(Buffer.from([0xbd, 0x04, 0xef, 0xfe]));
  if (fixedInfo < 0 || fixedInfo + 16 > bytes.length) return null;
  const high = bytes.readUInt32LE(fixedInfo + 8), low = bytes.readUInt32LE(fixedInfo + 12);
  return [high >>> 16, high & 0xffff, low >>> 16, low & 0xffff].join(".");
}
// In memory only: a crash mid-way leaves a mixed set, which status reports and either target repairs.
function replaceFiles(root, plans) {
  const written = [];
  try {
    for (const plan of plans) {
      const target = path.join(root, plan.relative), before = fs.existsSync(target) ? fs.readFileSync(target) : null;
      written.push({ target, before });
      writeAtomic(target, plan.bytes);
      if (fileHash(target) !== (plan.bytes === null ? null : hash(plan.bytes))) throw error("writeFailed");
    }
  } catch {
    for (const { target, before } of written.reverse()) { try { writeAtomic(target, before); } catch { /* status reports what is left */ } }
    throw error("writeFailed");
  }
  return { success: true, restartRequired: true };
}

// The XXMI-Libs package, as the component updates read it from the installation or from a download.
// A downloaded DLL has to be a build of the fork that carries the number its manifest gives.
const runtimePackage = {
  name: "xxmi-runtime",
  repository: "Mira-Tools/XXMI-Libs-Package",
  load(directory, { downloaded = false } = {}) {
    const bundle = loadBundleAt(directory, "XXMI-Libs-Package");
    if (bundle.manifest.activityProtocol !== 1 || !bundle.files[RUNTIME_FILE] || !Array.isArray(bundle.manifest.compatibleRuntimeHashes)) throw error("invalidBundle");
    if (downloaded) {
      const bytes = fs.readFileSync(bundle.files[RUNTIME_FILE]);
      if (!hasForkMark(bytes) || runtimeBackend(bytes) !== "dx11" || peVersion(bytes) !== bundle.manifest.version) throw error("invalidBundle");
    }
    return bundle;
  },
  version(bundle) {
    if (!bundle.files[RUNTIME_FILE]) throw error("invalidBundle");
    return peVersion(fs.readFileSync(bundle.files[RUNTIME_FILE]));
  }
};

// The official runtime numbers its builds 1.4.6; the version resource adds a zero.
const officialVersion = bytes => peVersion(bytes)?.replace(/\.0$/, "") || null;

// `runtimeBundle` and `coreBundle` hand over the package to use when a newer one than the bundled copy may be on disk.
// `officialRuntime` gives the official runtime QAQR has downloaded, { version, file }, or null.
function createMiForksService({ bundleRoots, resolveInstallation, officialRuntime = () => null, runtimeBundle, coreBundle } = {}) {
  const roots = () => typeof bundleRoots === "function" ? bundleRoots() : bundleRoots;
  function context(gameId) {
    const importer = SUPPORTED[gameId];
    if (!Object.hasOwn(SUPPORTED, gameId)) throw error("unsupported");
    const installation = resolveInstallation(gameId);
    if (!installation?.miRoot) throw error("notInitialized");
    const root = path.resolve(installation.miRoot);
    plain(root);
    if (!fs.existsSync(path.join(root, "d3dx.ini")) || !fs.existsSync(path.join(root, RUNTIME_FILE))) throw error("notInitialized");
    return { importer, root };
  }
  // `unrecognized`: the files on disk are in no version QAQR holds, so a switch cannot bring them back.
  // `note`: something to say once after a switch that went through.
  function item({ id, name, source, local, official, fork, plans, blocked, unrecognized = local.kind === "other", note = null }) {
    const kind = local.kind;
    return {
      plans, blocked,
      view: {
        id, name, source, local, official, fork, note, canUpdateOfficial: true,
        canUseOfficial: kind !== "official" && !blocked.official,
        canUseFork: kind !== "fork" && !blocked.fork,
        confirmReplace: unrecognized,
        reason: [kind !== "fork" && blocked.fork, kind !== "official" && blocked.official].find(Boolean)?.message || null
      }
    };
  }
  function runtimeSources() {
    const downloaded = officialRuntime();
    const officialBytes = downloaded ? fs.readFileSync(downloaded.file) : null;
    const official = downloaded && { version: downloaded.version };
    let bundle = null, bundleFailure = null;
    try {
      bundle = runtimeBundle ? runtimeBundle() : loadBundle(roots(), "xxmi-runtime", "XXMI-Libs-Package");
      if (bundle.manifest.activityProtocol !== 1 || !bundle.files[RUNTIME_FILE] || !Array.isArray(bundle.manifest.compatibleRuntimeHashes)) throw error("invalidBundle");
    } catch (failure) { bundle = null; bundleFailure = failure; }
    const forkBytes = bundle && fs.readFileSync(bundle.files[RUNTIME_FILE]);
    const fork = bundle && { version: peVersion(forkBytes), build: bundle.manifest.sourceCommit.slice(0, 12) };
    return { officialBytes, official, bundle, bundleFailure, forkBytes, fork };
  }
  // The file in the importer's folder identifies itself: as a download of QAQR's, as an official build the fork's
  // package lists, or by the fork's mark in it.
  function readRuntime(ctx) {
    const bytes = fs.readFileSync(path.join(ctx.root, RUNTIME_FILE)), current = hash(bytes);
    const { officialBytes, official, bundle, bundleFailure, forkBytes, fork } = runtimeSources();
    // The Vulkan runtime belongs to the Vulkan switch.
    if (runtimeBackend(bytes) !== "dx11") {
      const active = error("vulkanActive");
      return item({
        id: "runtime", name: "XXMI-Libs", source: "https://github.com/Mira-Tools/XXMI-Libs-Package",
        local: { kind: "vulkan", version: peVersion(bytes) }, official, fork,
        plans: {}, blocked: { official: active, fork: active }
      });
    }
    const local = officialBytes && hash(officialBytes) === current ? { kind: "official", version: official.version }
      : forkBytes && hash(forkBytes) === current ? { kind: "fork", ...fork }
      : hasForkMark(bytes) ? { kind: "outdated", version: peVersion(bytes) }
      : bundle?.manifest.compatibleRuntimeHashes.includes(current) ? { kind: "official", version: officialVersion(bytes) }
      : { kind: "other", version: peVersion(bytes) };
    return item({
      id: "runtime", name: "XXMI-Libs", source: "https://github.com/Mira-Tools/XXMI-Libs-Package",
      local, official, fork,
      plans: { official: [{ relative: RUNTIME_FILE, bytes: officialBytes }], fork: [{ relative: RUNTIME_FILE, bytes: forkBytes }] },
      // Without a download the switch to the official build fetches one first.
      blocked: { official: null, fork: bundleFailure }
    });
  }
  // The files the repair replaces travel with its package in their official form as well.
  function readCore(ctx) {
    const base = { id: "core", name: "EFMI-Package", source: "https://github.com/Mira-Tools/EFMI-Package" };
    const installed = coreVersion(ctx);
    let bundle;
    try {
      bundle = coreBundle ? coreBundle() : loadBundle(roots(), "efmi-core", "EFMI-Package");
      const { official, compatibleFiles } = bundle.manifest;
      if (!official?.version || !Array.isArray(official.files) || !official.files.length || official.files.some(relative => !bundle.files[`official/${relative}`]) || EFMI_FILES.some(relative => !bundle.files[relative] || !Array.isArray(compatibleFiles?.[relative]))) throw error("invalidBundle");
    } catch (failure) {
      return item({ ...base, local: { kind: "other", version: installed }, official: null, fork: null, plans: {}, blocked: { official: failure, fork: failure } });
    }
    const { official: { version, files: identity }, compatibleFiles, sourceCommit } = bundle.manifest;
    const target = relative => path.join(ctx.root, relative), forkFile = relative => bundle.files[relative], officialFile = relative => bundle.files[`official/${relative}`];
    // The compiled shader is a cache the runtime rebuilds whenever its timestamp differs, so it says nothing about origin.
    const matches = source => identity.every(relative => textHash(target(relative)) === textHash(source(relative)));
    const known = identity.every(relative => {
      const text = textHash(target(relative));
      return compatibleFiles[relative].includes(text) || compatibleFiles[relative].includes(fileHash(target(relative))) || text === textHash(forkFile(relative)) || text === textHash(officialFile(relative));
    });
    const sameVersion = !installed || installed === version;
    // <upstream version>.<QAQR patch number>; bundles from before that carry only the upstream version.
    const fork = { version: /^\d+(?:\.\d+){3}$/.test(bundle.manifest.version || "") && bundle.manifest.version.startsWith(version + ".") ? bundle.manifest.version : version, build: sourceCommit.slice(0, 12) };
    // The fix replaces these files and leaves the rest of Core alone, so it can go onto a Core of another version.
    // Whether that pair works is the user's call: the switch stays open and only says the versions differ.
    const recognized = matches(forkFile) || matches(officialFile) || known;
    const local = matches(forkFile) ? { kind: "fork", ...fork }
      : matches(officialFile) ? { kind: "official", version: installed || version }
      : known ? { kind: "outdated", version: installed || version }
      : sameVersion ? { kind: "other", version: installed }
      // Files QAQR does not know on another version are most likely that version's own.
      : { kind: "official", version: installed };
    return item({
      // The version of Core is read from a file no switch touches, so the official line shows it whichever variant is in use.
      ...base, local, official: { version: installed || version }, fork, unrecognized: !recognized,
      note: sameVersion ? null : i18n.t("settings.mi.fork.coreMismatch", { fork: version, version: installed }),
      plans: {
        official: EFMI_FILES.map(relative => ({ relative, bytes: identity.includes(relative) ? fs.readFileSync(officialFile(relative)) : null })),
        fork: EFMI_FILES.map(relative => ({ relative, bytes: fs.readFileSync(forkFile(relative)) }))
      },
      blocked: { official: null, fork: local.kind === "other" ? error("unknownCore") : null }
    });
  }
  function read(ctx) {
    const runtime = readRuntime(ctx);
    if (!["EFMI", "WWMI", "GIMI"].includes(ctx.importer)) {
      Object.assign(runtime.view, { switchable: false, canUseOfficial: false, canUseFork: false, fork: null, reason: null });
    }
    const core = ctx.importer === "EFMI" ? readCore(ctx) : { view: {
      id: "core", name: `${ctx.importer}-Package`, source: `https://github.com/SpectrumQT/${ctx.importer}-Package`,
      local: { kind: "official", version: coreVersion(ctx) }, official: { version: coreVersion(ctx) },
      fork: null, switchable: false, canUseOfficial: false, canUseFork: false, canUpdateOfficial: true
    } };
    return [runtime, core];
  }
  function status(gameId) {
    if (!Object.hasOwn(SUPPORTED, gameId)) return { supported: false };
    const importer = SUPPORTED[gameId];
    try {
      const ctx = context(gameId);
      return { supported: true, ready: true, importer, root: ctx.root, components: read(ctx).map(entry => entry.view) };
    } catch (failure) { return { supported: true, ready: false, importer, error: failure.message }; }
  }
  function change(gameId, component, target, { confirmed = false } = {}) {
    const ctx = context(gameId);
    const entry = read(ctx).find(entry => entry.view.id === component);
    if (!entry || entry.view.switchable === false || !["official", "fork"].includes(target)) throw error("unsupported");
    if (entry.view.local.kind === target) return { success: true, restartRequired: false };
    if (entry.blocked[target]) throw entry.blocked[target];
    if (component === "runtime" && target === "official" && !entry.view.official) throw error("officialMissing");
    if (entry.view.confirmReplace && !confirmed) throw error("confirmRequired");
    return replaceFiles(ctx.root, entry.plans[target]);
  }
  // The DX11 runtime of a channel, or of the other one where there is none.
  function dx11Runtime(gameId, channel) {
    context(gameId);
    const { officialBytes, forkBytes } = runtimeSources();
    if (forkBytes && (channel === "fork" || !officialBytes)) return { channel: "fork", bytes: forkBytes };
    if (officialBytes) return { channel: "official", bytes: officialBytes };
    throw error("officialMissing");
  }
  // New installations prefer QAQR's builds. Unknown local edits stay.
  function preferForks(gameId, { runtimeEnabled = true } = {}) {
    const state = status(gameId), changed = [], pending = [];
    for (const entry of state.components || []) {
      if (!entry.fork || entry.local.kind === "fork" || entry.id === "runtime" && !runtimeEnabled) continue;
      if (entry.canUseFork && !entry.confirmReplace) {
        change(gameId, entry.id, "fork");
        changed.push(entry.id);
      } else pending.push({ component: entry.id, reason: entry.reason });
    }
    return { changed, pending };
  }
  return { status, change, dx11Runtime, preferForks };
}

module.exports = { createMiForksService, bundleDirectory, loadBundle, loadBundleAt, replaceFiles, runtimePackage, hasForkMark, VULKAN_MARK, NATIVE_VULKAN_MARK, EFMR_MARK, runtimeBackend, peVersion, writeAtomic, plain };
