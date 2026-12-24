"use strict";

// EFMR: the native Vulkan Mod loader of Endfield, run from its own folder (data/EFMR) and started by QAQR itself.
// The folder holds the component package's files, the Mods, QAQR's bridges (qaqm/), the runtime's log and settings.
const i18n = require("../../../shared/i18n/core.cjs");
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const { peVersion, replaceFiles } = require("../../install/mi-forks.cjs");
const { uidSettings, setUidSetting, nativeOptions, setNativeOption } = require("./native-settings.cjs");
const { cameraSettings, setCamera: writeCamera } = require("./native-camera.cjs");
const { createRuntimeReader } = require("./native-runtime-reader.cjs");
const RUNTIME = "efmr.dll";
const LOADER = "EFMRLoader.exe";
const STATUS = "loader-status.json";
// The default root configuration. QAQR adds its include lines to it later, so an existing one is never replaced.
const ROOT_CONFIG = "d3dx.ini";
const ELEVATION_REQUIRED = 740;
// Loaders from 1.1.0.279 take further DLLs along. An older one refuses the argument and starts nothing.
const COMPANION_ARGUMENT = Buffer.from("--with", "utf16le");
const hash = bytes => crypto.createHash("sha256").update(bytes).digest("hex");
const fail = (key, values) => Error(i18n.t(`backend.efmr.${key}`, values));
const isFile = file => {
  try {
    return !!file && fs.statSync(file).isFile();
  } catch {
    return false;
  }
};
const fileHash = file => isFile(file) ? hash(fs.readFileSync(file)) : null;
// Words the loader passes on to the game. The renderer is the runtime's to choose.
const gameArguments = args => args.filter(word => !/^-force-(?:d3d11|d3d12|vulkan)$/i.test(word));

function createEfmrService({
  root,
  // The component package: the newer of the bundled copy and a downloaded release.
  componentPackage,
  resolveGame,
  readPresent,
  assertStopped,
  // (executable, workingDirectory, args) => { success, error }; the loader needs administrator rights.
  startLoader,
  isCurrent = () => false,
  isEnabled = () => false,
  notifyChanged = () => {},
  launchTimeout = 30000,
  pollInterval = 100,
  sleep = ms => new Promise(resolve => setTimeout(resolve, ms)),
  now = Date.now
}) {
  root = path.resolve(root);
  let busy = false;
  const at = relative => path.join(root, relative);
  const inspectRuntime = createRuntimeReader();
  function bundle() {
    try {
      return componentPackage.active();
    } catch {
      return null;
    }
  }
  const installed = () => isFile(at(RUNTIME)) && isFile(at(LOADER));
  // The runtime and its loader decide; the scripts beside them come from the same package.
  const outdated = source => !source || [RUNTIME, LOADER].some(name => fileHash(at(name)) !== source.manifest.files[name]);
  function local(source = bundle()) {
    if (!installed()) return null;
    const bytes = fs.readFileSync(at(RUNTIME));
    const stale = outdated(source);
    return { version: peVersion(bytes), outdated: stale, build: stale ? null : source.manifest.sourceCommit.slice(0, 12) };
  }
  async function status() {
    const gamePath = resolveGame()?.gamePath || "";
    const source = bundle(), current = local(source);
    const present = await readPresent();
    const checks = [
      { id: "game", title: i18n.t("backend.efmr.gameTitle"), ok: isFile(gamePath), message: gamePath || i18n.t("backend.efmr.gameRequired") },
      { id: "gpu", title: "NVIDIA", ok: present.vendor === "nvidia", message: present.vendor === "nvidia" ? present.gpu || "NVIDIA" : i18n.t("backend.efmr.nvidiaOnly") },
      { id: "files", title: i18n.t("backend.efmr.filesTitle"), ok: !!current && !current.outdated,
        message: i18n.t(!current ? "backend.efmr.notInstalled" : current.outdated ? "backend.efmr.filesOutdated" : "backend.efmr.filesReady", { path: root }) }
    ];
    return {
      success: true,
      installed: !!current,
      current: isCurrent(),
      enabled: isCurrent() && isEnabled(),
      version: current?.version || null,
      build: current?.build || null,
      outdated: !!current?.outdated,
      ready: checks.every(item => item.ok),
      checks,
      uid: current ? uidSettings(root) : null,
      names: current ? uidSettings(root, true) : null,
      options: current ? nativeOptions(root, current.version) : null,
      camera: current ? cameraSettings(root, current.version) : null,
      sources: { native: source ? { version: source.manifest.version, build: source.manifest.sourceCommit.slice(0, 12) } : null },
      nativeUpdates: componentPackage.state(source?.manifest.version) || null,
      paths: { root, mods: at("Mods"), game: gamePath }
    };
  }
  async function locked(action) {
    if (busy) throw fail("operationInProgress");
    busy = true;
    try {
      const result = await action();
      notifyChanged();
      return result;
    } finally {
      busy = false;
    }
  }
  // Every file of the package goes into the folder; the root configuration only when there is none yet.
  async function installFiles() {
    const source = bundle();
    if (!source) throw fail("packageMissing");
    await assertStopped();
    const plans = Object.entries(source.files).filter(([relative]) => relative !== ROOT_CONFIG || !fs.existsSync(at(ROOT_CONFIG)))
      .map(([relative, file]) => ({ relative, bytes: fs.readFileSync(file) }));
    fs.mkdirSync(root, { recursive: true });
    replaceFiles(root, plans);
    fs.mkdirSync(at("Mods"), { recursive: true });
    return source;
  }
  const install = () => locked(async () => {
    await installFiles();
    return status();
  });
  async function runtime() {
    try {
      const source = bundle(), current = local(source);
      if (!current) return { success: false };
      const summary = await inspectRuntime(root, { nativeVersion: current.version, nativeOutdated: current.outdated }, source?.manifest, { complete: true });
      return summary ? { success: true, runtime: summary } : { success: false };
    } catch {
      return { success: false };
    }
  }
  const setUid = change => locked(() => {
    if (!installed()) throw fail("notInstalled");
    setUidSetting(root, change);
    return status();
  });
  const setOption = change => locked(() => {
    if (!installed()) throw fail("notInstalled");
    setNativeOption(root, change, local()?.version);
    return status();
  });
  // Every in-game key of EFMR; the running game's pipe adds what it loaded (efmr-keys.cjs).
  const control = () => require("./efmr-control.cjs").createEfmrControl({ root });
  async function hotkeys() {
    if (!installed()) throw fail("notInstalled");
    const { efmrHotkeys } = require("./efmr-keys.cjs");
    return efmrHotkeys(root, local()?.version, { control: control() });
  }
  async function loadedScripts(generation) {
    try {
      return { success: true, ...await control().files(generation) };
    } catch (error) {
      if (error.remote === "unknown_command" || error.remote === "unsupported")
        throw Error(i18n.t("settings.efmrKeys.scripts.unsupported"));
      if (error.remote === "stale") throw Error(i18n.t("settings.efmrKeys.scripts.stale"));
      throw error;
    }
  }
  const setCamera = change => locked(() => {
    if (!installed()) throw fail("notInstalled");
    writeCamera(root, change, local()?.version);
    return status();
  });
  async function checkUpdates(options) {
    await componentPackage.check(options);
    return status();
  }
  // Takes the release the fork published last. Installed files are replaced with it, so the game has to be closed
  // before anything is downloaded.
  const update = () => locked(async () => {
    const state = await status();
    if (!state.nativeUpdates?.updateAvailable && !state.outdated) throw fail("alreadyCurrent");
    const inUse = state.installed;
    if (inUse) await assertStopped();
    if (state.nativeUpdates?.updateAvailable) await componentPackage.update(state.sources.native?.version);
    if (inUse) await installFiles();
    const next = await status();
    return { ...next, updated: next.sources.native?.version, applied: inUse, restartRequired: inUse };
  });
  // Brings the folder up to the package before a launch, or before EFMR becomes the current loader.
  const prepareLaunch = () => locked(async () => {
    if (!installed() || outdated(bundle())) await installFiles();
  });
  async function readLoaderStatus(request) {
    try {
      const state = JSON.parse(fs.readFileSync(at(STATUS), "utf8"));
      return state?.request === request ? state : null;
    } catch {
      return null; // Not written yet, or caught mid-write.
    }
  }
  // Starts the game through EFMRLoader and waits until it reports the runtime loaded into it.
  // `libraries` are DLLs of other tools the loader takes along; `skipped` tells that one did not load.
  async function launch({ gamePath, launchParent = null, args = [], libraries = [] }) {
    if (!isFile(gamePath)) throw fail("gameRequired");
    const request = crypto.randomUUID();
    const refused = libraries.length > 0 && !fs.readFileSync(at(LOADER)).includes(COMPANION_ARGUMENT);
    if (refused) libraries = [];
    fs.rmSync(at(STATUS), { force: true });
    const argv = ["--game", gamePath, "--dll", at(RUNTIME), "--request", request, ...(launchParent ? ["--launch", launchParent] : []),
      ...libraries.flatMap(file => ["--with", file]),
      ...gameArguments(args).flatMap(word => ["--arg", word])];
    const started = await startLoader(at(LOADER), root, argv);
    if (!started?.success) throw fail("loaderFailed", { code: started?.error || "start" });
    const deadline = now() + launchTimeout;
    while (now() < deadline) {
      const state = await readLoaderStatus(request);
      if (state?.state === "loaded") return { success: true, pid: state.pid, ...(state.error || refused ? { skipped: state.error || "EFMRLoader" } : {}) };
      if (state?.state === "error") throw state.error === ELEVATION_REQUIRED ? fail("loaderElevation") : fail("loaderFailed", { code: state.error });
      await sleep(pollInterval);
    }
    throw fail("loaderFailed", { code: "timeout" });
  }
  return { root, installed, status, install, runtime, setUid, setOption, setCamera, hotkeys, loadedScripts, checkUpdates, update, prepareLaunch, launch };
}

module.exports = { createEfmrService, gameArguments, RUNTIME, LOADER };
