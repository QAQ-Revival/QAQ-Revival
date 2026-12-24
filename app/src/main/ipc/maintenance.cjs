"use strict";

// Settings > Maintenance: the diagnostic package and cache cleaning. The renderer names a bucket, never a path;
// each clean looks at the disk again and removes only what the bucket's finder returns at that moment.
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const childProcess = require("node:child_process");
const electron = require("electron");
const i18n = require("../../shared/i18n/core.cjs");
const configStore = require("../config/store.cjs");
const coreLogger = require("../core/logger.cjs");
const desktopWindows = require("../desktop/windows.cjs");
const { getDataRoot, getLoaderDataRoot, IMPORTERS } = require("../runtime/data-paths.cjs");
const gamesDefinitions = require("../games/definitions.cjs");
const diagnostics = require("../system/diagnostics.cjs");
const buckets = require("../system/cache-buckets.cjs");

// When this process started: anything a task of this run made is newer.
const startedAt = Date.now() - process.uptime() * 1000;
const BUCKETS = ["downloads", "components", "temp", "covers", "browser"];
let cleaning = false;

function readDir(dir) {
  try { return fs.readdirSync(dir, { withFileTypes: true }); } catch { return []; }
}
function userData() {
  return electron.app.getPath("userData");
}
function downloadCacheDir() {
  try { return require("../market/settings.cjs").getMarketDownloadCacheDir(); } catch { return ""; }
}

function createRedactor() {
  let user = "";
  try { user = os.userInfo().username; } catch { /* The profile path rule still applies. */ }
  const host = os.hostname();
  return diagnostics.createRedactor({
    home: os.homedir(),
    users: [user, process.env.USERNAME],
    hosts: [host, process.env.COMPUTERNAME, process.env.USERDOMAIN].filter(value => value && !/^(?:WORKGROUP|NT AUTHORITY)$/i.test(value)),
    secrets: [configStore.currentConfig?.clientId]
  });
}

// Each loader's own logs, state and settings files. Optional ones are listed only when present.
function loaderSources() {
  const sources = [];
  const add = (name, file, optional = false) => {
    if (!optional || fs.existsSync(file)) sources.push({ name, file });
  };
  const efmr = getLoaderDataRoot("EFMR");
  for (const file of ["efmr.log", "efmr.previous.log", "loader-status.json"]) add(`loaders/EFMR/${file}`, path.join(efmr, file));
  add("loaders/EFMR/d3dx.ini", path.join(efmr, "d3dx.ini"), true);
  for (const entry of readDir(efmr)) if (entry.isFile() && /^efmr-[\w-]+\.ini$/i.test(entry.name)) add(`loaders/EFMR/${entry.name}`, path.join(efmr, entry.name));
  const apmi = getLoaderDataRoot("APMI");
  for (const file of ["d3d11_log.txt", "com_log.txt", "d3dx.ini", "loader-status.json"]) add(`loaders/APMI/${file}`, path.join(apmi, file), true);
  const eff = getLoaderDataRoot("EFF");
  add("loaders/EFF/eff_log.txt", path.join(eff, "eff_log.txt"));
  for (const file of ["eff_log.previous.txt", "loader-status.json", "eff.ini", "state.json"]) add(`loaders/EFF/${file}`, path.join(eff, file), true);
  // XXMI: the launcher's log and each importer's 3DMigoto log, wherever the configured launcher keeps them.
  const same = file => path.resolve(file).toLowerCase();
  const dataXxmi = getLoaderDataRoot("XXMI");
  const xxmiRoots = new Map([[same(dataXxmi), { launcherRoot: dataXxmi, importers: Object.values(IMPORTERS).map(name => [name, path.join(dataXxmi, name)]) }]]);
  for (const gameId of Object.keys(IMPORTERS)) {
    try {
      const found = require("../install/xxmi.cjs").resolveInstallation(gameId);
      if (!found?.launcherRoot || !found.miRoot) continue;
      const known = xxmiRoots.get(same(found.launcherRoot)) || { launcherRoot: found.launcherRoot, importers: [] };
      if (!known.importers.some(([, dir]) => same(dir) === same(found.miRoot))) known.importers.push([IMPORTERS[gameId], found.miRoot]);
      xxmiRoots.set(same(found.launcherRoot), known);
    } catch { /* The data folder copy is still read. */ }
  }
  [...xxmiRoots.values()].forEach(({ launcherRoot, importers }, index) => {
    const base = index ? `loaders/XXMI-${index + 1}` : "loaders/XXMI";
    add(`${base}/XXMI Launcher Log.txt`, path.join(launcherRoot, "XXMI Launcher Log.txt"), true);
    for (const [name, dir] of importers) {
      add(`${base}/${name}/d3d11_log.txt`, path.join(dir, "d3d11_log.txt"), true);
      add(`${base}/${name}/ef-vulkan.log`, path.join(dir, "ef-vulkan.log"), true);
    }
  });
  const renodx = getLoaderDataRoot("RenoDX");
  for (const entry of readDir(renodx)) if (entry.isDirectory()) add(`loaders/RenoDX/${entry.name}/ReShade.log`, path.join(renodx, entry.name, "ReShade.log"), true);
  add("loaders/Arknights/binding-check.json", path.join(getLoaderDataRoot("Arknights"), "Runtime", "binding-check.json"), true);
  return sources;
}

// Every component manifest: the copies shipped with the installation and the releases downloaded since.
function componentSources() {
  const { componentRoots } = require("../install/xxmi.cjs");
  const sources = [], bundled = new Set();
  for (const root of componentRoots()) {
    for (const entry of readDir(path.join(root, "local-components"))) {
      const file = path.join(root, "local-components", entry.name, "component.json");
      if (!entry.isDirectory() || bundled.has(entry.name) || !fs.existsSync(file)) continue;
      bundled.add(entry.name);
      sources.push({ name: `components/bundled/${entry.name}/component.json`, file });
    }
  }
  const store = getLoaderDataRoot("Components");
  for (const entry of readDir(store)) {
    if (!entry.isDirectory()) continue;
    for (const commit of readDir(path.join(store, entry.name))) {
      const file = path.join(store, entry.name, commit.name, "component.json");
      if (commit.isDirectory() && fs.existsSync(file)) sources.push({ name: `components/downloaded/${entry.name}/${commit.name}/component.json`, file });
    }
  }
  return sources;
}

// The package each service reads now; a package that cannot be read says why.
function activeComponents() {
  const { PACKAGES } = require("../install/component-packages.cjs");
  const { componentPackages } = require("../install/xxmi.cjs");
  return Object.fromEntries(Object.keys(PACKAGES).map(name => {
    try {
      const { manifest, origin } = componentPackages(name).active();
      return [name, { version: manifest.version || null, sourceCommit: manifest.sourceCommit, origin }];
    } catch (error) {
      return [name, { error: error.code || error.message }];
    }
  }));
}

async function gpuDevices() {
  try {
    const info = await electron.app.getGPUInfo("basic");
    const vendors = { 0x10de: "NVIDIA", 0x1002: "AMD", 0x8086: "Intel", 0x1414: "Microsoft" };
    const hex = value => "0x" + Number(value || 0).toString(16).padStart(4, "0");
    return (info?.gpuDevice || []).map(device => ({ vendor: vendors[device.vendorId] || hex(device.vendorId), deviceId: hex(device.deviceId), driverVersion: device.driverVersion || null, active: !!device.active }));
  } catch {
    return [];
  }
}

async function summary() {
  const config = configStore.currentConfig || {};
  return {
    generatedAt: new Date().toISOString(),
    app: { version: electron.app.getVersion(), packaged: electron.app.isPackaged, electron: process.versions.electron, chrome: process.versions.chrome },
    system: { platform: process.platform, release: os.release(), version: typeof os.version === "function" ? os.version() : null, arch: process.arch, locale: electron.app.getLocale(), memoryGB: Math.round(os.totalmem() / 2 ** 30), elevated: require("../system/windows.cjs").isProcessElevated() },
    gpu: await gpuDevices(),
    activeGameId: config.activeGameId || null,
    games: (config.games || []).map(game => ({
      id: game.id,
      loaders: gamesDefinitions.getGameLoaders(game.id).map(loader => loader.id),
      currentLoader: gamesDefinitions.currentPrimaryLoader(game)?.id || null,
      disabledLoaders: game.disabledLoaders || [],
      launchMode: game.launchMode || null
    })),
    components: activeComponents(),
    paths: { dataRoot: getDataRoot(), userData: userData(), downloadCache: downloadCacheDir(), executable: process.execPath }
  };
}

async function exportDiagnostics() {
  const stamp = new Date().toISOString().replace(/[-:]/g, "").replace("T", "-").slice(0, 15);
  const options = {
    title: i18n.t("settings.maintenance.diagnosticsSaveTitle"),
    defaultPath: path.join(electron.app.getPath("downloads"), `QAQR-diagnostics-${stamp}.zip`),
    filters: [{ name: "ZIP", extensions: ["zip"] }]
  };
  const window = desktopWindows.mainWindowRef;
  const choice = window && !window.isDestroyed() ? await electron.dialog.showSaveDialog(window, options) : await electron.dialog.showSaveDialog(options);
  if (choice.canceled || !choice.filePath) return { canceled: true };
  const logsDir = coreLogger.logger.getLogsPath();
  const logs = readDir(logsDir).filter(entry => entry.isFile() && /^manager-[\d-]+\.log$/.test(entry.name)).map(entry => entry.name).sort().slice(-7);
  const result = diagnostics.buildDiagnosticPackage({
    redact: createRedactor(),
    summary: await summary(),
    sources: [
      { name: "manager/config.json", json: diagnostics.sanitizeConfig(configStore.currentConfig, value => value) },
      ...logs.map(name => ({ name: `manager/logs/${name}`, file: path.join(logsDir, name) })),
      ...loaderSources(),
      ...componentSources()
    ]
  });
  fs.writeFileSync(choice.filePath, result.buffer);
  coreLogger.logger.info("[Diagnostics] Exported", result.files.length, "files");
  return { path: choice.filePath, fileCount: result.files.length, bytes: result.buffer.length };
}

// Image names of running processes, or null when the list cannot be read.
function runningImages() {
  return new Promise(resolve => {
    childProcess.execFile("tasklist", ["/FO", "CSV", "/NH"], { windowsHide: true, maxBuffer: 8 * 1024 * 1024 }, (error, stdout) => {
      if (error) return resolve(null);
      resolve(new Set(String(stdout).split(/\r?\n/).map(line => /^"([^"]+)"/.exec(line)?.[1].toLowerCase()).filter(Boolean)));
    });
  });
}
// A configured game, or a loader that runs beside one. Unreal games run as Client-Win64-Shipping.exe.
function gameImages() {
  const names = new Set(["efmrloader.exe", "effloader.exe", "xxmi launcher.exe", "3dmigoto loader.exe", "client-win64-shipping.exe",
    "htgame.exe", "silverpalaceclient-win64-shipping.exe", "azurpromiliajp.exe", "aurora.exe"]);
  for (const game of configStore.currentConfig?.games || []) if (game.gamePath) names.add(path.basename(game.gamePath).toLowerCase());
  for (const game of gamesDefinitions.BUILTIN_GAMES) for (const name of String(game.executableHint || "").split("/")) if (name.trim()) names.add(name.trim().toLowerCase());
  return names;
}

function downloadState() {
  const market = require("../market/downloads.cjs");
  const archive = market.archiveDownloadManager, mega = require("../market/sources.cjs").megaDownloads;
  const busy = market.marketDownloadControls?.size > 0 || !!archive?.busy() || !!mega?.busy();
  let referenced = null;
  try {
    if (archive && mega) referenced = [...archive.referencedPaths(), ...mega.referencedPaths()];
  } catch { /* A task list that cannot be read could name anything in the folder. */ }
  return { busy, referenced };
}

function extractRoots(downloadDir) {
  const anchors = [downloadDir, getDataRoot(), electron.app.getPath("temp"), process.execPath, ...(configStore.currentConfig?.games || []).flatMap(game => [game.modFolderPath, game.gamePath])];
  const drives = new Set(anchors.filter(value => value && path.isAbsolute(value)).map(value => path.parse(path.resolve(value)).root.toLowerCase()));
  return [
    downloadDir && path.join(downloadDir, "QAQR_TempExtract"),
    path.join(electron.app.getPath("temp"), "QAQR_TempExtract"),
    ...[...drives].map(root => path.join(root, "QAQR_TempExtractCache"))
  ].filter(Boolean);
}

// Old component releases. `active` is settled per package; one whose state cannot be read keeps all its folders.
function componentItems() {
  const { PACKAGES } = require("../install/component-packages.cjs");
  const { componentPackages } = require("../install/xxmi.cjs");
  const active = {};
  for (const name of Object.keys(PACKAGES)) {
    try {
      const bundle = componentPackages(name).active();
      active[name] = bundle.origin === "downloaded" ? bundle.manifest.sourceCommit : null;
    } catch { /* Not settled: nothing of it is offered. */ }
  }
  const effPackages = path.join(getLoaderDataRoot("EFF"), "packages");
  const legacyEff = path.join(userData(), "eff", "packages");
  return [
    ...buckets.componentStoreItems({ root: getLoaderDataRoot("Components"), known: Object.keys(PACKAGES), active }),
    ...buckets.versionStoreItems({ dir: path.join(userData(), "efmi-vulkan", "packages"), pinned: require("../games/endfield/vulkan-packages.cjs").PINNED.version }),
    ...buckets.versionStoreItems({ dir: effPackages, pinned: require("../games/endfield/eff-packages.cjs").PINNED.version }),
    // EFF kept its packages under the profile before it moved to the data folder; nothing reads them now.
    ...(path.resolve(legacyEff).toLowerCase() !== path.resolve(effPackages).toLowerCase() && fs.existsSync(legacyEff) ? [{ path: legacyEff, size: buckets.sizeOf(legacyEff) }] : []),
    ...buckets.wuwaPackageItems({ dir: path.join(userData(), "wuwa-dx12", "packages"), defaults: require("../games/wuwa/dx12-components.cjs").PACKAGES })
  ];
}

// Each bucket with what it would free and, when it cannot be cleaned now, why.
async function scan() {
  const downloadDir = downloadCacheDir();
  const downloads = downloadState();
  const images = await runningImages();
  const gameRunning = !images || [...gameImages()].some(name => images.has(name));
  const componentsBusy = !!require("../install/xxmi.cjs").isBusy();
  const result = {};
  result.downloads = downloads.busy ? { blocked: "downloading" } : !downloads.referenced ? { blocked: "unreadable" }
    : { items: buckets.downloadCacheItems({ dir: downloadDir, referenced: downloads.referenced, startedAt }) };
  result.components = !images ? { blocked: "gameUnknown" } : gameRunning ? { blocked: "gameRunning" } : componentsBusy ? { blocked: "componentBusy" } : { items: componentItems() };
  result.temp = { items: buckets.tempItems({ extractRoots: extractRoots(downloadDir), systemTemp: electron.app.getPath("temp"), startedAt }) };
  result.covers = { items: buckets.coverItems({ dir: path.join(userData(), "character-image-cache"), startedAt }) };
  const session = electron.session?.defaultSession;
  result.browser = downloads.busy ? { blocked: "downloading" } : session ? { bytes: await session.getCacheSize() } : { blocked: "unreadable" };
  for (const id of BUCKETS) {
    const entry = result[id];
    if (entry.items) Object.assign(entry, { bytes: buckets.total(entry.items), count: entry.items.length });
  }
  return result;
}
const view = result => BUCKETS.map(id => ({ id, bytes: result[id].bytes || 0, count: result[id].count ?? null, blocked: result[id].blocked || null }));

async function clean(id) {
  if (!BUCKETS.includes(id)) throw Error(i18n.t("settings.maintenance.cacheUnknown"));
  if (cleaning) throw Error(i18n.t("settings.maintenance.cacheCleaning"));
  cleaning = true;
  try {
    const current = (await scan())[id];
    if (current.blocked) throw Error(i18n.t(`settings.maintenance.cacheBlocked.${current.blocked}`));
    let outcome;
    if (id === "browser") {
      await electron.session.defaultSession.clearCache();
      outcome = { freed: current.bytes, failed: 0 };
    } else {
      outcome = buckets.removeItems(current.items);
    }
    coreLogger.logger.info(`[Cache] Cleared ${id}: ${outcome.freed} bytes, ${outcome.failed} skipped`);
    return { ...outcome, buckets: view(await scan()) };
  } finally {
    cleaning = false;
  }
}

function registerIpc() {
  const handle = (channel, action) => electron.ipcMain.handle(channel, async (_event, payload) => {
    try {
      return { success: true, ...(await action(payload)) };
    } catch (error) {
      coreLogger.logger.warn(`[Maintenance] ${channel} failed:`, error?.message || error);
      return { success: false, error: error?.message || String(error) };
    }
  });
  handle("maintenance:export-diagnostics", exportDiagnostics);
  handle("maintenance:list-caches", async () => ({ buckets: view(await scan()) }));
  handle("maintenance:clear-cache", clean);
  handle("logs:list", filter => coreLogger.history.list(filter));
  handle("logs:skipped-archives", async paths => {
    for (const file of paths) {
      if (typeof file === "string") coreLogger.logger.event("import", i18n.t("settings.logs.skipped") + " · " + path.basename(file), { file }, "WARN");
    }
  });
  handle("logs:retention", async days => {
    const result = await coreLogger.history.setRetention(days);
    coreLogger.logger.event("settings", i18n.t("settings.logs.retention"), { days });
    return result;
  });
  handle("logs:clear", async () => { await coreLogger.history.clear(); });
  handle("logs:export", async filter => {
    const choice = await electron.dialog.showSaveDialog({
      defaultPath: path.join(electron.app.getPath("downloads"), `QAQR-${new Date().toISOString().slice(0, 10)}.txt`),
      filters: [{ name: "Text", extensions: ["txt"] }]
    });
    if (choice.canceled || !choice.filePath) return { canceled: true };
    return coreLogger.history.export(filter, choice.filePath);
  });
}

module.exports = { registerIpc };
