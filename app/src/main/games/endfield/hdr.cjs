"use strict";

const { matchesSource } = require("../../install/component-source.cjs");
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const i18n = require("../../../shared/i18n/core.cjs");
const { loadBundle, peVersion, replaceFiles, runtimeBackend } = require("../../install/mi-forks.cjs");
const { autoHdrAllowed, withAutoHdr } = require("./hdr-windows.cjs");
const { vulkanHdrSettings, setVulkanHdr, restoreVulkanHdr } = require("./native-hdr.cjs");
const DLL = "dxgi.dll", ADDON = "renodx-endfield.addon64";
// native: RenoDX on DX11, loaded ahead of EFMI's runtime. vulkan: HDR10 output of EFMR.
const MODES = ["off", "auto", "native", "vulkan"];
const supportsVulkanHdr = ctx => !!ctx.efmrVersion;
const digest = bytes => crypto.createHash("sha256").update(bytes).digest("hex");
const same = (a, b) => path.resolve(a).toLowerCase() === path.resolve(b).toLowerCase();
const failure = key => Error(i18n.t(`backend.endfieldHdr.${key}`));
// `forkPackage` is the fork's own releases of the component: the newer of the bundled copy and a downloaded one.
// `efmrRoot` is EFMR's folder, which holds efmr-hdr.ini once EFMR is installed there.
function createEndfieldHdrService({ storageRoot, efmrRoot, bundleRoots, forkPackage, resolveInstallation, preferences, assertStopped, notifyChanged = () => {} }) {
  let busy = false;
  const managedDll = path.join(storageRoot, DLL);
  const stateFile = path.join(storageRoot, "state.json");
  function context() {
    const found = resolveInstallation() || {};
    const runtime = found.miRoot && path.join(found.miRoot, "d3d11.dll");
    const bytes = !!runtime && fs.existsSync(runtime) ? fs.readFileSync(runtime) : null;
    const backend = bytes ? runtimeBackend(bytes) : null;
    const vulkan = !!backend && backend !== "dx11";
    const efmr = path.join(efmrRoot, "efmr.dll");
    const efmrVersion = fs.existsSync(efmr) && fs.existsSync(path.join(efmrRoot, "EFMRLoader.exe")) ? peVersion(fs.readFileSync(efmr)) : null;
    const state = fs.existsSync(stateFile) ? JSON.parse(fs.readFileSync(stateFile, "utf8")) : null;
    if (state && state.protocol !== 1) throw failure("invalidState");
    return { ...found, runtime, backend, vulkan, efmrVersion, state };
  }
  function bundle() { return forkPackage ? forkPackage.active() : loadBundle(typeof bundleRoots === "function" ? bundleRoots() : bundleRoots, "endfield-hdr", "renodx"); }
  function installed() {
    try {
      const record = JSON.parse(fs.readFileSync(path.join(storageRoot, "component.json"), "utf8"));
      if (!matchesSource(record.source, "https://github.com/Mira-Tools/renodx") || !/^[a-f0-9]{40}$/.test(record.sourceCommit)) return null;
      for (const file of [DLL, ADDON]) if (digest(fs.readFileSync(path.join(storageRoot, file))) !== record.files?.[file]) return null;
      return { version: record.version, build: record.sourceCommit.slice(0, 12) };
    } catch { return null; }
  }
  const active = ctx => ctx.state?.mode === "native";
  async function status() {
    const ctx = context();
    const prefs = ctx.gamePath ? await preferences.read(ctx.gamePath) : { app: null, global: null };
    const auto = autoHdrAllowed(prefs.app, autoHdrAllowed(prefs.global));
    const native = active(ctx);
    let available = null;
    try { const source = bundle().manifest; available = { version: source.version, build: source.sourceCommit.slice(0, 12) }; } catch { /* A partial installation can still use Windows Auto HDR. */ }
    const local = installed();
    const gameReady = !!ctx.gamePath && fs.existsSync(ctx.gamePath);
    const loaderReady = !!ctx.runtime && fs.existsSync(ctx.runtime);
    const vulkanReady = supportsVulkanHdr(ctx);
    const settings = vulkanReady ? vulkanHdrSettings(efmrRoot, ctx.efmrVersion) : null;
    const vulkan = settings?.enabled === "on";
    return {
      success: true, mode: native ? "native" : vulkan ? "vulkan" : auto ? "auto" : "off", native, auto, vulkan,
      conflict: (native || vulkan) && auto, installed: !!local, local, available,
      backend: ctx.backend,
      // The DLLs on disk decide, as they are what the next launch loads.
      vulkanHdr: {
        ready: vulkanReady, version: ctx.efmrVersion, required: null, settings,
        canUse: vulkanReady && !!ctx.gamePath && !settings?.readOnly
      },
      forkUpdates: forkPackage ? forkPackage.state(available?.version) : null,
      canUseNative: gameReady && loaderReady && !ctx.vulkan && !!(local || available),
      checks: [
        { id: "game", title: i18n.t("backend.endfieldHdr.game"), ok: gameReady, message: ctx.gamePath || i18n.t("backend.endfieldHdr.gameRequired") },
        { id: "loader", title: "EFMI", ok: loaderReady, message: i18n.t(loaderReady ? "backend.endfieldHdr.loaderReady" : "backend.endfieldHdr.loaderRequired") },
        { id: "renderer", title: "DirectX 11", ok: loaderReady && !ctx.vulkan, message: i18n.t(ctx.vulkan ? "backend.endfieldHdr.dx11Required" : "backend.endfieldHdr.dx11Hint") }
      ],
      paths: { root: storageRoot, game: ctx.gamePath || "" }
    };
  }
  function installFiles() {
    const source = bundle();
    if (![DLL, ADDON].every(file => source.files[file])) throw failure("bundleMissing");
    const plans = [DLL, ADDON].map(relative => ({ relative, bytes: fs.readFileSync(source.files[relative]) }));
    for (const [relative, file] of Object.entries(source.files)) if (relative.startsWith("licenses/")) plans.push({ relative, bytes: fs.readFileSync(file) });
    plans.push({ relative: "component.json", bytes: JSON.stringify(source.manifest, null, 2) + "\n" });
    if (!fs.existsSync(path.join(storageRoot, "ReShade.ini"))) {
      plans.push({ relative: "ReShade.ini", bytes: "[ADDON]\nAddonPath=.\n\n[GENERAL]\nEffectSearchPaths=.\\shaders\nTextureSearchPaths=.\\textures\nPresetPath=.\\Preset.ini\n\n[SCREENSHOT]\nSavePath=.\\Screenshots\n\n[OVERLAY]\nTutorialProgress=4\n" });
    }
    replaceFiles(storageRoot, plans);
  }
  // Earlier versions had the XXMI Launcher load RenoDX. Its list goes back to what it was before, so that it does not
  // go on loading files of QAQR's. A list changed since then only loses QAQR's entries.
  function leaveLauncher() {
    const { state } = context();
    if (!state?.previous) return;
    const next = { protocol: 1, mode: state.mode, gamePath: state.gamePath };
    if (state.launcherConfig && fs.existsSync(state.launcherConfig)) {
      const root = path.dirname(state.launcherConfig), config = JSON.parse(fs.readFileSync(state.launcherConfig, "utf8").replace(/^\uFEFF/, ""));
      const importer = config.Importers?.EFMI?.Importer;
      if (importer) {
        const listed = value => String(value || "").split(/\r?\n/).filter(line => line.trim()).map(line => path.resolve(root, line.trim()).toLowerCase()).join("\n");
        const untouched = listed(importer.extra_libraries) === listed(state.applied.extra_libraries);
        if (!untouched) {
          const own = String(state.applied.extra_libraries).split(/\r?\n/).filter(Boolean).slice(0, 2);
          importer.extra_libraries = String(importer.extra_libraries || "").split(/\r?\n/).filter(line => line.trim() && !own.some(file => same(path.resolve(root, line.trim()), path.resolve(root, file)))).join("\n");
          delete importer.extra_libraries_signature;
          if (!importer.extra_libraries) importer.extra_libraries_enabled = false;
        }
        const keys = [...(untouched ? ["extra_libraries", "extra_libraries_enabled", "extra_libraries_signature"] : []), ...(importer.xxmi_dll_inject_mode === state.applied.xxmi_dll_inject_mode ? ["xxmi_dll_inject_mode"] : [])];
        for (const key of keys) {
          if (Object.hasOwn(state.previous, key)) importer[key] = state.previous[key];
          else delete importer[key];
        }
        replaceFiles(root, [{ relative: path.basename(state.launcherConfig), bytes: JSON.stringify(config, null, 4) + "\n" }]);
      }
    }
    replaceFiles(storageRoot, [{ relative: "state.json", bytes: JSON.stringify(next, null, 2) + "\n" }]);
  }
  async function locked(action) {
    if (busy) throw failure("busy");
    busy = true;
    try { return await action(); } finally { busy = false; notifyChanged(); }
  }
  async function install() {
    return locked(async () => { const ctx = context(); await assertStopped(ctx); installFiles(); return status(); });
  }
  async function checkUpdates(options) {
    await forkPackage?.check(options);
    return status();
  }
  // Takes the build the fork released last. Installed files are replaced with it, so the game has to be
  // closed before anything is downloaded.
  async function updateFork() {
    return locked(async () => {
      if (!forkPackage) throw failure("bundleMissing");
      const ctx = context(), inUse = !!installed();
      if (inUse) await assertStopped(ctx);
      let current;
      try { current = bundle().manifest.version; } catch { /* Nothing bundled: any release is newer. */ }
      const got = await forkPackage.update(current);
      if (inUse) installFiles();
      return { ...await status(), updated: got.version, applied: inUse, restartRequired: inUse && active(ctx) };
    });
  }
  async function setMode(mode) {
    if (!MODES.includes(mode)) throw failure("invalidMode");
    return locked(async () => {
      const ctx = context();
      if (!ctx.gamePath || (mode === "native" && !fs.existsSync(ctx.gamePath))) throw failure("gameRequired");
      await assertStopped(ctx);
      if (mode === "vulkan" && !supportsVulkanHdr(ctx)) throw failure("vulkanRequired");
      if (mode === "native") {
        if (!ctx.runtime || !fs.existsSync(ctx.runtime)) throw failure("loaderRequired");
        if (ctx.vulkan) throw failure("dx11Required");
        const gameReshade = ["dxgi.dll", "d3d12.dll", "ReShade64.dll", "ReShade.ini", ADDON].some(file => fs.existsSync(path.join(path.dirname(ctx.gamePath), file)));
        if (gameReshade) throw failure("reshadeConflict");
        if (!installed()) installFiles();
      }
      const previousPrefs = await preferences.read(ctx.gamePath);
      // What leaveLauncher() still has to put back stays until it could.
      const { launcherConfig, previous, applied } = ctx.state || {};
      const nextState = { protocol: 1, mode, gamePath: ctx.gamePath, ...(previous && { launcherConfig, previous, applied }) };
      let wrotePreferences = false;
      let rollbackVulkan;
      try {
        // The application override controls only Endfield, including when the global toggle is off.
        await preferences.write(ctx.gamePath, withAutoHdr(previousPrefs.app, mode === "auto"));
        wrotePreferences = true;
        // The modes exclude each other, so any other choice switches the runtime's HDR off.
        if (mode === "vulkan") rollbackVulkan = setVulkanHdr(efmrRoot, { enabled: "on" }, ctx.efmrVersion);
        else if (supportsVulkanHdr(ctx) && vulkanHdrSettings(efmrRoot, ctx.efmrVersion).enabled === "on") rollbackVulkan = setVulkanHdr(efmrRoot, { enabled: "off" }, ctx.efmrVersion);
        replaceFiles(storageRoot, [{ relative: "state.json", bytes: JSON.stringify(nextState, null, 2) + "\n" }]);
      } catch (error) {
        const rollback = [];
        if (rollbackVulkan !== undefined) { try { restoreVulkanHdr(efmrRoot, rollbackVulkan); } catch { rollback.push("vulkan"); } }
        if (wrotePreferences) { try { await preferences.write(ctx.gamePath, previousPrefs.app ?? null); } catch { rollback.push("registry"); } }
        if (rollback.length) throw failure("rollbackFailed");
        throw error;
      }
      return { ...await status(), restartRequired: true };
    });
  }
  // Tuning of the runtime's HDR output. The game reads it on F10, so it may be running.
  async function setVulkan(change) {
    return locked(async () => {
      const ctx = context();
      if (!supportsVulkanHdr(ctx)) throw failure("vulkanRequired");
      if (!change || Object.hasOwn(change, "enabled")) throw failure("invalidValue");
      setVulkanHdr(efmrRoot, change, ctx.efmrVersion);
      return status();
    });
  }
  // RenoDX comes along with EFMI. EFMR starts the game without it, which skipped() tells.
  async function prepareLaunch(mode) {
    const ctx = context();
    if (!active(ctx) || mode === "EFMR") return;
    if (mode !== "EFMI") throw failure("useEfmi");
    if (!installed()) throw failure("repairRequired");
    if (ctx.vulkan) throw failure("dx11Required");
    const prefs = await preferences.read(ctx.gamePath);
    if (autoHdrAllowed(prefs.app, autoHdrAllowed(prefs.global))) throw failure("hdrConflict");
  }
  // What a launch with EFMI loads ahead of the runtime: ReShade has to be there before the game makes its device.
  const libraries = () => active(context()) ? [managedDll] : [];
  // The HDR output a launch goes without: RenoDX loads only with EFMI, EFMR's own HDR only when EFMR starts the game. `launcher` is "EFMI", "EFMR" or null for a launch with neither.
  function skipped(launcher) {
    const ctx = context();
    if (launcher !== "EFMI" && active(ctx)) return "skippedRenodx";
    if (launcher !== "EFMR" && supportsVulkanHdr(ctx) && vulkanHdrSettings(efmrRoot, ctx.efmrVersion).enabled === "on") return "skippedVulkan";
    return null;
  }
  return { status, install, checkUpdates, updateFork, setMode, setVulkan, prepareLaunch, libraries, skipped, leaveLauncher };
}
module.exports = { createEndfieldHdrService };
