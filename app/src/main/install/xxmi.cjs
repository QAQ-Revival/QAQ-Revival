"use strict";

// The runtime and Core of the 3DMigoto importers: what is installed, which releases there are, installing, updating
// and switching between the official and QAQR's repaired builds. The files are in the importer's folder, the parent
// of the game's Mods folder (games/importers/files.cjs).
const fs = require("node:fs");
const path = require("node:path");
const electron = require("electron");
const i18n = require("../../shared/i18n/core.cjs");
const settings = require("../games/settings.cjs");
const { getLoaderDataRoot, IMPORTERS } = require("../runtime/data-paths.cjs");
const { createMiForksService, replaceFiles, plain } = require("./mi-forks.cjs");
const { createComponentPackages } = require("./component-packages.cjs");
const { createOfficialPackages } = require("./official-packages.cjs");
const importerFiles = require("../games/importers/files.cjs");
const { PROFILES } = require("../games/importers/profiles.cjs");
const { runningPrograms } = require("../games/running-programs.cjs");
const { jobs } = require("../core/jobs.cjs");
const RUNTIME = "d3d11.dll";
const componentRoots = () => [path.dirname(process.execPath), path.resolve(electron.app.getAppPath(), "../.."), path.resolve(electron.app.getAppPath(), "..")];
const fetch = (...args) => electron.net.fetch(...args);
// The importer's folder, whether or not anything is in it yet.
function importerRoot(gameId) {
  if (!Object.hasOwn(IMPORTERS, gameId)) throw Error(i18n.t("settings.mi.unsupported"));
  const root = importerFiles.rootOf(settings.getResolvedGamePaths(gameId).folderModsPath);
  if (!root) throw Error(i18n.t("settings.mi.modsFolderRequired"));
  return root;
}
function resolveInstallation(gameId) {
  try {
    const miRoot = importerRoot(gameId);
    return importerFiles.isInstalled(miRoot, gameId) ? { miRoot } : null;
  } catch {
    return null;
  }
}
// Each fork releases every build of its component; a newer one than the bundled copy is kept under data.
const componentPackages = createComponentPackages({ roots: componentRoots, storeRoot: () => getLoaderDataRoot("Components"), fetch });
const officialPackages = createOfficialPackages({ storeRoot: () => getLoaderDataRoot("Components/Official"), fetch });
const officialRuntime = officialPackages("XXMI");
const downloadedRuntime = () => {
  try {
    const { manifest, files } = officialRuntime.active();
    return { version: manifest.version, file: files[RUNTIME] };
  } catch {
    return null;
  }
};
const runtimeUpdates = componentPackages("xxmi-runtime"), coreUpdates = componentPackages("efmi-core");
// The lines under Settings that a fork release can move, by the id the fork service gives them.
const forkUpdates = { runtime: runtimeUpdates, core: coreUpdates };
const maintained = createMiForksService({ bundleRoots: componentRoots, resolveInstallation, officialRuntime: downloadedRuntime, runtimeBundle: () => runtimeUpdates.active(), coreBundle: () => coreUpdates.active() });
let operation = null;
const announce = (channel, payload) => {
  for (const window of electron.BrowserWindow.getAllWindows()) if (!window.isDestroyed()) window.webContents.send(channel, payload);
};
// Runs one change of a game's importer at a time. Afterwards only the installed side needs to be read again.
async function operate(gameId, action) {
  if (operation) throw Error(i18n.t("settings.mi.busy"));
  operation = { gameId };
  announce("xxmi:changed", { gameId });
  try {
    return await action();
  } finally {
    operation = null;
    try { await require("../games/updates.cjs").refreshMi(gameId); } catch { /* the next check rewrites the record */ }
    announce("xxmi:changed", { gameId });
  }
}
// The XXMI Launcher writes into the same folder, for those who still open it.
function assertClosed(gameId) {
  const [running] = runningPrograms([...PROFILES[gameId].programs, "XXMI Launcher.exe"]);
  if (running) throw Error(i18n.t("settings.mi.closeForUpdate", { name: running.name }));
}
const partOf = (gameId, id) => maintained.status(gameId).components?.find(item => item.id === id);
// Puts QAQR's repair back over a Core just replaced, if it is made for that version. Over another one it is the user's call.
function repairAgain(gameId, version) {
  if (partOf(gameId, "core")?.fork?.version?.startsWith(version + ".")) maintained.change(gameId, "core", "fork", { confirmed: true });
}
function deployRuntime(root, { files }) {
  const bytes = fs.readFileSync(files[RUNTIME]), target = path.join(root, RUNTIME);
  if (!fs.existsSync(target) || !fs.readFileSync(target).equals(bytes)) replaceFiles(root, [{ relative: RUNTIME, bytes }]);
}
// Downloads with their progress in the task list and on the settings page.
async function download(job, gameId, names) {
  const bundles = [];
  for (const name of names) {
    const report = progress => announce("xxmi:progress", { gameId, package: name, ...progress });
    report({ stage: "download" });
    bundles.push(await officialPackages(name).download((downloaded, total) => {
      job.progress({ phase: "settings.mi.progress.download", values: { name }, done: downloaded, total, bytes: true });
      report({ stage: "download", downloaded, total });
    }));
    report({ stage: "install" });
  }
  return bundles;
}
// The official releases next to what is installed, in the rows the update checks read.
function officialRows(gameId, fork) {
  const importer = IMPORTERS[gameId];
  let root = "";
  try { root = importerRoot(gameId); } catch { /* Shown as not installed. */ }
  const runtime = fork.components?.find(item => item.id === "runtime")?.local;
  const row = (id, installed) => {
    const { latest, error, source, updateAvailable } = officialPackages(id).state(installed);
    return { id, installed: installed || "", latest: latest || "", updateAvailable, error, source };
  };
  return [row("XXMI", runtime?.kind === "official" ? runtime.version : downloadedRuntime()?.version), row(importer, importerFiles.installedVersion(root, gameId))];
}
async function status(gameId, action = "status", options) {
  const importer = IMPORTERS[gameId];
  if (!importer) throw Error(i18n.t("settings.mi.unsupported"));
  if (action === "check" && !operation) {
    const switchable = (maintained.status(gameId).components || []).filter(item => forkUpdates[item.id] && item.switchable !== false);
    // Offline, what is on disk goes on being used. None of these rejects.
    await Promise.all([officialRuntime.check(options), officialPackages(importer).check(options), ...switchable.map(item => forkUpdates[item.id].check(options))]);
  }
  const fork = maintained.status(gameId);
  let components = officialRows(gameId, fork);
  if (action === "status") {
    const updates = require("../games/updates.cjs");
    components = updates.mergeInstalled(updates.checkedComponents(gameId), components);
  }
  for (const item of fork.components || []) {
    if (forkUpdates[item.id] && item.switchable !== false) item.forkUpdates = forkUpdates[item.id].state(item.fork?.version);
    const checked = components.find(row => row.id === (item.id === "runtime" ? "XXMI" : importer));
    if (checked) item.updates = checked;
  }
  let root = "";
  try { root = importerRoot(gameId); } catch { /* The page asks for the Mods folder. */ }
  return { success: true, importer, root, installed: !!resolveInstallation(gameId), components, fork, busy: !!operation };
}
// Puts the importer into its folder: the official Core, and the runtime QAQR repaired where there is one. An existing
// installation keeps its variants and gets what is missing or newer.
function install({ gameId } = {}) {
  const importer = IMPORTERS[gameId];
  return operate(gameId, async () => {
    const root = importerRoot(gameId);
    plain(root);
    assertClosed(gameId);
    const before = !!resolveInstallation(gameId), official = before && partOf(gameId, "runtime")?.local.kind === "official";
    await Promise.all([officialRuntime.check(), officialPackages(importer).check()]);
    return jobs.track({ kind: "xxmi-install", title: "downloads.jobs.kinds.xxmiInstall", values: { name: importer } }, async job => {
      const [core, runtime] = await download(job, gameId, [importer, "XXMI"]);
      assertClosed(gameId);
      const repaired = before && partOf(gameId, "core")?.local.kind === "fork";
      importerFiles.installCore(root, gameId, core);
      if (official || !fs.existsSync(path.join(root, RUNTIME))) deployRuntime(root, runtime);
      const result = { success: true, importer, root, versions: { core: core.manifest.version, runtime: runtime.manifest.version } };
      if (!before) result.preferredForks = maintained.preferForks(gameId, { runtimeEnabled: settings.getGameById(gameId)?.wuwaDx12Enabled !== true });
      else if (repaired) repairAgain(gameId, core.manifest.version);
      settings.notifyGamesChanged();
      return result;
    });
  });
}
const changeFork = ({ gameId, component, target, confirmed } = {}) => operate(gameId, async () => {
  assertClosed(gameId);
  if (component === "runtime" && target === "official" && !downloadedRuntime()) await jobs.track({ kind: "xxmi-update", title: "downloads.jobs.kinds.officialUpdate", values: { name: "XXMI" } }, job => download(job, gameId, ["XXMI"]));
  const result = maintained.change(gameId, component, target, { confirmed: confirmed === true });
  if (gameId === "endfield" && component === "runtime") settings.notifyGamesChanged();
  return result;
});
function switchableEntry(gameId, component) {
  const state = maintained.status(gameId), entry = state.components?.find(item => item.id === component);
  if (!state.ready || !entry) throw Error(state.error || i18n.t("settings.mi.unsupported"));
  return entry;
}
// Takes the fix the fork released last. A fix that is in use is replaced with it; the official runtime is left in place.
async function updateFork({ gameId, component } = {}) {
  if (!forkUpdates[component]) throw Error(i18n.t("settings.mi.unsupported"));
  const entry = switchableEntry(gameId, component);
  if (entry.switchable === false) throw Error(i18n.t("settings.mi.unsupported"));
  const inUse = ["fork", "outdated"].includes(entry.local.kind);
  return operate(gameId, async () => {
    if (inUse) assertClosed(gameId);
    const installed = await forkUpdates[component].update(entry.fork?.version);
    let applied = false, pending = null;
    if (inUse) {
      try { applied = maintained.change(gameId, component, "fork").success === true; }
      catch (failure) { pending = failure.message; }
    }
    return { success: true, ...installed, applied, pending };
  });
}
// The latest official release of one part. An official runtime in use is replaced with it; next to a repaired one it
// is only kept for switching back.
async function updateOfficial({ gameId, component } = {}) {
  const entry = switchableEntry(gameId, component), name = component === "runtime" ? "XXMI" : IMPORTERS[gameId];
  return operate(gameId, async () => {
    const root = importerRoot(gameId), deploy = component === "core" || entry.local.kind === "official";
    if (deploy) assertClosed(gameId);
    await officialPackages(name).check({ force: true });
    return jobs.track({ kind: "xxmi-update", title: "downloads.jobs.kinds.officialUpdate", values: { name } }, async job => {
      const [bundle] = await download(job, gameId, [name]);
      if (deploy) assertClosed(gameId);
      if (component === "core") {
        importerFiles.installCore(root, gameId, bundle);
        if (entry.local.kind === "fork") repairAgain(gameId, bundle.manifest.version);
      } else if (deploy) deployRuntime(root, bundle);
      return { success: true, component, version: bundle.manifest.version, restartRequired: deploy };
    });
  });
}
function registerIpc() {
  for (const [channel, action] of [["xxmi:status", gameId => status(gameId)], ["xxmi:install", install], ["xxmi:fork-switch", changeFork], ["xxmi:fork-update", updateFork], ["xxmi:update-official", updateOfficial]]) {
    electron.ipcMain.handle(channel, async (_, payload) => {
      try { return await action(payload); }
      catch (error) { return { success: false, error: error.message }; }
    });
  }
}
module.exports = { registerIpc, status, install, changeFork, updateFork, updateOfficial, importerRoot, resolveInstallation, componentRoots, componentPackages, officialPackages, miForks: maintained, runtimeUpdates, isBusy: () => !!operation };
