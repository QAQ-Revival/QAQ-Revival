"use strict";

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const { spawn } = require("node:child_process");
const { Worker } = require("node:worker_threads");
const electron = require("electron");
const i18n = require("../../../shared/i18n/core.cjs");
const files = require("./files.cjs");
const deployment = require("./deployment.cjs");
const selection = require("./bundle-selection.cjs");
const layout = require("./layout.cjs");
const filing = require("./filing.cjs");
const migration = require("./migration.cjs");
const { upkeep, rivals, activationPlan } = require("./upkeep.cjs");
const bundleCache = require("./bundle-cache.cjs");
const { modId } = require("./reload.cjs");
const settings = require("../settings.cjs");
const directories = require("../../characters/directories.cjs");
const hidden = require("../../characters/hidden.cjs");
const sourceComponent = require("./component.cjs");
const { getDataRoot } = require("../../runtime/data-paths.cjs");
const configStore = require("../../config/store.cjs");
const { jobs } = require("../../core/jobs.cjs");

const GAME = "arknights";
const quality = require("./quality.cjs").createQuality({
  get: () => settings.getGameById(GAME)?.arknightsQuality,
  save: value => settings.updateActiveGameConfig({ arknightsQuality: value }, GAME),
  characterIds
});
const BUILD_STATE = ".qaqr-build-state.json";
const BINDING_CHECK = "binding-check.json";
const HASH_STORE = "file-hashes.tsv";
const BUILD_SILENCE_LIMIT = 15 * 60 * 1000;
const workers = new Set();
let lastSync = null;
let processing = false;
let pendingSync = false;
let lastSignature = "";
let lastReports;
const reports = new Map();
const initializedLibraries = new Set();

function paths() {
  const game = settings.getGameById(GAME);
  const root = configStore.currentConfig.arknightsLegacyDataRoot || path.join(getDataRoot(), "Arknights");
  return { root, library: game?.modFolderPath || path.join(root, "Mods"), destination: path.join(root, "Resources"), bundleRoot: path.join(root, "PC-Bundles"), gamePath: game?.gamePath || "" };
}
function workerPath() { return sourceComponent.resolveFile("ArknightsTools/ArknightsTools.exe"); }
function characterIds(characterName) {
  const aliases = require("../../characters/catalog.cjs").getCharacterAliasCandidates(characterName, GAME);
  return [...new Set(aliases.flatMap(alias => String(alias).match(/char_\d+_[a-z0-9]+/gi) || []))];
}
function validateLibrary(library, gamePath = paths().gamePath) {
  if (!library || !path.isAbsolute(library)) throw Error(i18n.t("arknights.errors.invalidPath"));
  files.assertOutsideGame(library, gamePath);
  if (gamePath && files.inside(path.dirname(gamePath), library)) throw Error(i18n.t("arknights.errors.gameWrite"));
  const { destination, bundleRoot } = paths();
  if ([destination, bundleRoot].some(dir => files.inside(library, dir) || files.inside(dir, library))) throw Error(i18n.t("arknights.errors.overlap"));
  return library;
}
function initialize() {
  const p = paths();
  try {
    validateLibrary(p.library);
    // A library of the older layout is brought over before anything reads it.
    if (migration.needed(p.library)) { bringOver(); return; }
    fs.mkdirSync(p.library, { recursive: true });
    if (!layout.current(p.library)) layout.mark(p.library);
    if (!initializedLibraries.has(p.library)) {
      directories.ensureDefaultCharacterFolders(p.library, GAME);
      initializedLibraries.add(p.library);
    }
  } catch (error) { lastSync = { success: false, error: error.message }; }
}
// The names folders are given. The game's own tables come from its files, read once per game version.
async function names() {
  let index = null;
  try { index = await require("../../ipc/characters.cjs").storyCatalogue(); } catch { /* The files' own names are used. */ }
  return require("./names.cjs").context(index?.stories && Object.keys(index.stories).length ? index : null);
}
// Runs once for a library of the older layout, off the main thread and shown in the task list.
// Everything that reads or changes the library waits for it through ready().
let bringing = null, bringError = "", bringFailed = 0;
function bringOver() {
  if (bringing) return bringing;
  const p = paths();
  processing = true;
  bringError = "";
  bringing = jobs.track({ kind: "arknights-layout", title: "downloads.jobs.kinds.arknightsLayout" }, async job => {
    const context = await names();
    const run = task => new Promise((resolve, reject) => {
      const worker = new Worker(path.join(__dirname, "migration-worker.cjs"), { workerData: { dataRoot: getDataRoot(), ...task } });
      worker.on("message", message => {
        if (message.total) job.progress({ phase: "downloads.jobs.phases.layout", done: message.done, total: message.total });
        else if (message.error) reject(Error(message.error));
        else resolve(message.result);
      });
      worker.once("error", reject);
      worker.once("exit", code => { if (code) reject(Error(i18n.t("arknights.errors.workerExited", { code }))); });
    });
    const result = await run({ library: p.library, root: p.root, destination: p.destination, context });
    for (const { name, error } of result.failed) job.log(name + ": " + error);
    // Presets and other lists follow the new names. The library counts as brought over only after that.
    require("./settings-migration.cjs").convert(result.packages, p);
    layout.mark(p.library);
    // Parts cut from a package are new to the deployment. Copying gigabytes of them is no work for
    // the main thread; what goes wrong here is said by the next sync.
    if (result.packages.length) try { await run({ deploy: { entries: enabledEntries(), library: p.library, destination: p.destination, gamePath: p.gamePath } }); } catch (error) { job.log(error.message); }
    return result;
  }).catch(error => {
    bringError = error.message;
    bringFailed = Date.now();
    lastSync = { success: false, error: i18n.t("arknights.errors.layout", { error: error.message }) };
  }).finally(() => {
    bringing = null;
    processing = false;
    lastSignature = "";
    lastReports = null;
    initializedLibraries.delete(p.library);
    if (!bringError) initialize();
    require("../../desktop/notifications.cjs").notifyAllModWindowsChanged("__all__", { gameId: GAME, reason: "arknights-layout", fullRefresh: true });
  });
  return bringing;
}
// Resolves when the library can be read. A migration that failed is tried again by whoever asks next.
async function ready() {
  const { library } = paths();
  if (!bringing && migration.needed(library) && Date.now() - bringFailed > 15000) initialize();
  if (bringing) await bringing;
  if (migration.needed(library)) throw Error(i18n.t("arknights.errors.layout", { error: bringError }));
}
// What was changed in Explorer since the library was last read. `found` is a fresh inventory.
let tended = Promise.resolve();
function tend(found) {
  return tended = tended.then(async () => {
    const { library } = paths();
    if (processing || !layout.current(library)) return null;
    found ||= await layout.inventory(library);
    if (!upkeep(library, { inventory: found, dry: true }) || processing) return null;
    // Names are only needed to file something new.
    const context = await names();
    let changed = upkeep(library, { inventory: found, context });
    if (changed?.renamed) changed = upkeep(library, { inventory: await layout.inventory(library), context }) || { failed: [] };
    if (changed) {
      if (changed.moved?.length) require("./settings-migration.cjs").follow(changed.moved);
      for (const { name, error } of changed.failed) require("../../core/logger.cjs").logger.warn(`Arknights library: ${name}: ${error}`);
      directories.CHARACTER_DIRECTORY_STATS_CACHE?.clear();
      try { sync(); } catch { /* lastSync says why. */ }
    }
    return changed;
  }).catch(error => { require("../../core/logger.cjs").logger.warn("Arknights library: " + error.message); return null; });
}
function enabledEntries() {
  const p = paths();
  validateLibrary(p.library);
  if (!layout.current(p.library)) return [];
  const entries = [];
  const listings = new Map(), checkedRoots = new Set();
  for (const character of directories.listCharacterDirectories(p.library, GAME, listings)) {
    if (hidden.isCharacterHidden(character.displayName, GAME)) continue;
    files.assertNoLinks(character.characterRootPath, checkedRoots);
    const ids = characterIds(character.displayName);
    for (const mod of listings.get(character.characterRootPath) || layout.versions(character.characterRootPath)) {
      if (!mod.isDirectory() || !mod.enabled) continue;
      entries.push({ path: mod.path, name: `${character.displayName}/${mod.modName}`, characterIds: ids });
    }
  }
  return inOrder(entries);
}
const collator = new Intl.Collator("zh-CN");
const inOrder = entries => entries.sort((a, b) => collator.compare(a.name, b.name));
// The same list after some switches, without going through the library's folders for it again.
function switchedEntries(entries, staged) {
  const known = new Map(entries.map(entry => [entry.path, entry]));
  for (const item of staged) {
    known.delete(item.current);
    known.delete(item.target);
    if (item.enable) known.set(item.target, { path: item.target, name: `${item.characterName}/${item.cleanName}`, characterIds: characterIds(item.characterName) });
  }
  return inOrder([...known.values()]);
}
// Compatible versions contribute different resources to the same bundle.
function sync({ force = false, changedModPath = "", staged, recheck = false } = {}) {
  const p = paths();
  initialize();
  if (!layout.current(p.library)) return lastSync;
  try {
    // Consecutive switches can reuse the list and the other Mods' reports. A normal sync or
    // launch always checks the library again, including edits made outside the manager.
    const known = staged && !recheck && !pendingSync && lastReports?.library === p.library ? lastReports : null;
    const entries = known ? switchedEntries(known.list, staged) : enabledEntries();
    const reuse = known && new Map(known.entries);
    if (reuse) for (const dir of staged.flatMap(item => [item.current, item.target])) reuse.delete(dir);
    const plan = deployment.prepareDeployment(entries, { reuse });
    const signature = JSON.stringify([p.library, p.destination, ...plan.planned.map(entry => [entry.path, ...[...entry.resources, ...entry.manifests].map(file => [file.relative, file.size, file.mtimeMs, file.ctimeMs])])]);
    lastReports = { library: p.library, entries: plan.reports, list: entries };
    if (!force && !changedModPath && lastSync?.success && signature === lastSignature && fs.existsSync(p.destination)) return lastSync;
    const { sources: _sources, approvedResourcePairs: _pairs, modOrder: _order, ...summary } = deployment.deploy({ ...p, entries, plan, force, changedModPath });
    lastSync = { success: true, ...summary };
    lastSignature = signature;
  } catch (error) {
    lastReports = null;
    lastSync = { success: false, error: error.message };
    throw error;
  }
  return lastSync;
}
function onModsChanged(gameId) {
  if (gameId !== GAME) return null;
  if (processing) { pendingSync = true; return lastSync; }
  try { return sync(); } catch { return lastSync; }
}
// Files an unpacked package: each part of it becomes a version, switched off. `installed` collects them.
let importQueue = Promise.resolve();
function prepareImportedMod(modPath, installed = [], skipped = []) {
  // Concurrent archive batches must also see what the previous answer kept.
  const work = importQueue.then(() => prepareOne(modPath, installed, skipped));
  importQueue = work.catch(() => {});
  return work;
}
async function prepareOne(modPath, installed, skipped) {
  try { return await fileImported(modPath, installed, skipped); }
  catch (error) {
    // What cannot be filed is a copy of the user's file. It must not stay where nobody sees it.
    if (files.inside(modPath, path.join(paths().library, layout.INCOMING))) fs.rmSync(modPath, { recursive: true, force: true });
    throw error;
  }
}
// The names versions are addressed by, for the lists an import answers with.
function describeVersions(directoriesOfVersions) {
  const { library } = paths();
  return directoriesOfVersions.map(directory => {
    const { characterName, modName } = layout.identify(library, directory);
    return { characterName: directories.resolveCharacterEntry(characterName, GAME, false)?.displayName || characterName, modName };
  });
}
async function fileImported(modPath, installed, skipped) {
  await ready();
  const p = paths();
  validateLibrary(p.library);
  if (!files.inside(modPath, p.library)) throw Error(i18n.t("arknights.errors.invalidPath"));
  if (files.inspect(modPath).kind === "unknown") throw Error(i18n.t("arknights.errors.noResources"));
  const context = await names();
  const folders = importFolders(p.library);
  // The character it was imported for only decides about resources that do not say what they are.
  const group = path.basename(path.dirname(modPath));
  const hint = Object.values(context.operators).includes(group) ? group : "";
  const first = installed.length;
  const queue = filing.file(modPath, { folders, context, hint });
  while (queue.length) {
    const version = queue.shift();
    let item = version.path;
    if (version.raw) {
      const owner = () => require("../../mods/store.cjs").owner(item);
      let issue;
      try {
        const converted = await require("./import-pc.cjs").convert(item, { ...p, characterIds: characterIds(layout.identify(p.library, item)?.characterName || group), runWorker });
        if (converted?.identical && skipped && require("./import-review.cjs").discard(version, p, converted.fingerprint)) {
          skipped.push({ status: "identical", modName: path.basename(item), existing: "game" });
          continue;
        }
        if (converted?.unmatched) issue = i18n.t("arknights.errors.autoPartial", { count: converted.unmatched });
        // Converted, the file says which parts it holds.
        const store = require("../../mods/store.cjs");
        store.set(owner(), "arknights-import-issue", issue || null);
        queue.unshift(...filing.file(item, { folders, context, hint }).map(part => ({ ...part, raw: false })));
        continue;
      } catch (error) {
        // An unreadable or unsupported AB remains a disabled, repairable import.
        require("../../mods/store.cjs").set(owner(), "arknights-import-issue", error.message);
      }
    }
    if (skipped && !version.raw) {
      try {
        const skip = await require("./import-review.cjs").review(version, p,
          payload => previewWorker.request(payload, "user"),
          (request, sizes) => require("./comparison-window.cjs").reviewImport(request, sizes, modPreview, compareParts));
        if (skip) { skipped.push(skip); continue; }
      } catch (error) {
        // Unknown layouts, unavailable tools and decode failures are not proof of equality.
        if (!fs.existsSync(item)) throw error;
        console.warn("Arknights import comparison unavailable:", error.message);
      }
    }
    installed.push(item);
    scheduleCard(item);
  }
  return installed[first];
}
// One index of the library's folders serves a batch of imports.
let sharedFolders = null;
function importFolders(library) {
  if (sharedFolders?.library !== library || Date.now() - sharedFolders.at > 60000) sharedFolders = { library, value: new filing.Folders(library) };
  sharedFolders.at = Date.now();
  return sharedFolders.value;
}
function status() {
  const p = paths();
  return { success: true, ...p, ...sourceComponent.state(), sync: lastSync, layout: { filing: !!bringing, error: bringError, backup: layoutBackup() }, migrationError: configStore.currentConfig.arknightsMigrationError || "" };
}
function layoutBackup() {
  try { return migration.backupInfo(paths().root); } catch { return null; }
}
// The older layout is kept for going back to an older manager until the user removes it.
async function changeLayoutBackup({ action } = {}) {
  const p = paths();
  if (action === "remove") migration.removeBackup(p.root);
  else if (action === "restore") {
    if ((await sourceComponent.runNative(["--status"]).catch(() => ({}))).running) throw Error(i18n.t("arknights.errors.gameRunning"));
    const result = migration.restore({ library: p.library, root: p.root });
    require("./settings-migration.cjs").restore(p);
    // This manager would bring the library over again at its next start. It ends here.
    setTimeout(() => electron.app.quit(), 500);
    return { success: true, ...result };
  } else throw Error(i18n.t("arknights.errors.invalidPath"));
  return { success: true, backup: layoutBackup() };
}
function generatedFingerprint(root) {
  return deployment.fingerprint(root);
}
function buildGeneration() {
  const base = bundleCache.buildGeneration(sourceComponent.packageInfo().manifest);
  const policy = quality.read();
  const custom = !policy.enabled || policy.disabledOperators.length || policy.disabledParts.length;
  const signature = custom ? "+" + crypto.createHash("sha256").update(JSON.stringify(policy.enabled ? policy : false)).digest("hex").slice(0, 16) : "";
  return base + (policy.enabled && settings.getGameById(GAME)?.arknightsOriginalHD ? "+stock" : "") + signature;
}
// Mods the last build left out because the current game has no unambiguous place for them.
function skippedNotice(skipped, key = "arknights.skippedMods", entries) {
  if (!Array.isArray(skipped) || !skipped.length) return "";
  let names = new Map();
  try { names = new Map((entries || enabledEntries()).map(entry => [modId(entry.path), entry.name])); } catch { /* Fall back to the Mod identities. */ }
  const labels = skipped.map(item => names.get(item.mod) || item.mod);
  const shown = labels.slice(0, 3).join(i18n.t("common.listSeparator")) + (labels.length > 3 ? "…" : "");
  return i18n.t(key, { count: labels.length, names: shown });
}
// The newest hot update list version of the game's bundles, as the tools pick it.
const versions = new Map();
function gameVersion(gamePath) {
  let newest = "";
  for (const root of ["PersistentData/Bundles", "StreamingAssets/AB/Windows"]) {
    let fd;
    try {
      const file = path.join(path.dirname(gamePath), "Arknights_Data", root, "hot_update_list.json");
      const stat = fs.statSync(file, { throwIfNoEntry: false });
      if (!stat) continue;
      const stamp = stat.size + ":" + stat.mtimeMs + ":" + stat.ctimeMs;
      const cached = versions.get(file);
      if (cached?.stamp === stamp) {
        if (cached.version > newest) newest = cached.version;
        continue;
      }
      fd = fs.openSync(file, "r");
      const head = Buffer.alloc(256);
      const version = head.subarray(0, fs.readSync(fd, head, 0, head.length, 0)).toString("utf8").match(/^\s*\{\s*"versionId"\s*:\s*"([^"]+)"/)?.[1] || "";
      if (versions.size >= 8) versions.clear();
      versions.set(file, { stamp, version });
      if (version > newest) newest = version;
    } catch { /* This root has no list. */ }
    finally { if (fd !== undefined) fs.closeSync(fd); }
  }
  return newest;
}
let partCatalogue;
async function operatorCatalogue() {
  const { gamePath } = paths();
  if (!gamePath || !fs.existsSync(gamePath)) return {};
  const key = gamePath + "|" + gameVersion(gamePath);
  if (partCatalogue?.key !== key) {
    const result = runWorker({ action: "operator-parts", gamePath }).then(r => r.operators || {}).catch(() => ({}));
    partCatalogue = { key, result };
  }
  return partCatalogue.result;
}
// Tools that let a Mod do without the effect textures an update took out of its bundle.
const partialBindings = () => !!sourceComponent.packageInfo().manifest.capabilities?.includes("partial-bindings-v1");
// Which files that concerned goes into the log. The Mods are used, so there is nothing to ask or say.
function noteAdapted(adapted, entries) {
  if (!Array.isArray(adapted) || !adapted.length) return;
  const names = new Map(entries.map(entry => [modId(entry.path), entry.name]));
  require("../../core/logger.cjs").logger.event("mod", i18n.t("arknights.adaptedMods", { count: adapted.length }), {
    game: GAME, mods: adapted.map(item => ({ mod: names.get(item.mod) || item.mod, usesGameTextures: item.left }))
  });
}
// A check is redone when the game's bundles or the tools change; a build in between records its own result.
function bindingSignature(p) {
  return crypto.createHash("sha256").update(JSON.stringify([p.gamePath.toLowerCase(), gameVersion(p.gamePath), buildGeneration(), ...(partialBindings() ? ["partial"] : [])])).digest("hex");
}
function recordBindingCheck(p, signature, skippedMods) {
  const state = { signature, skippedMods, checkedAt: new Date().toISOString() };
  try { fs.writeFileSync(path.join(p.root, BINDING_CHECK), JSON.stringify(state)); } catch { /* Checked again next time. */ }
  return state;
}
function bindingResult(state) {
  return { success: true, checked: true, signature: state.signature, skippedMods: state.skippedMods, notice: skippedNotice(state.skippedMods, "arknights.checkedSkippedMods") };
}
// After a game update, a dry run of the full build names the Mods the next launch would leave out.
// It writes nothing the build uses, so it neither waits for nor blocks other Arknights operations.
let bindingCheck = null;
async function checkBindings() {
  const p = paths();
  try {
    if (!p.gamePath || !/^Arknights\.exe$/i.test(path.basename(p.gamePath)) || !fs.existsSync(p.gamePath) || !workerPath()) return { success: true, checked: false };
    if (!sourceComponent.packageInfo().manifest.capabilities?.includes("binding-check-v1")) return { success: true, checked: false };
  } catch { return { success: true, checked: false }; }
  const signature = bindingSignature(p);
  try {
    const saved = JSON.parse(fs.readFileSync(path.join(p.root, BINDING_CHECK), "utf8"));
    if (saved?.signature === signature && Array.isArray(saved.skippedMods)) return bindingResult(saved);
  } catch { /* Not checked yet. */ }
  if (processing || !fs.existsSync(path.join(p.destination, deployment.MARKER))) return { success: true, checked: false };
  bindingCheck ||= (async () => {
    const entries = enabledEntries();
    const { fingerprint } = await inspectDeployment(p, entries, { checkOnly: true });
    // A changed library is validated when it is next deployed. Never copy
    // a whole library on the Electron thread just to open the manager.
    if (!fingerprint || processing || bindingSignature(paths()) !== signature) return null;
    let cacheDirectory;
    try {
      const cached = JSON.parse(fs.readFileSync(path.join(p.bundleRoot, BUILD_STATE), "utf8"));
      if (bundleCache.evaluate(cached, { generation: buildGeneration(), gamePath: p.gamePath, resourceFingerprint: fingerprint }).reusable) cacheDirectory = p.bundleRoot;
    } catch { /* Nothing built yet. */ }
    const checked = await jobs.track({ kind: "arknights-check", title: "downloads.jobs.kinds.arknightsCheck" },
      job => runWorker({ action: "build-bundles", dryRun: true, source: p.destination, gamePath: p.gamePath, cacheDirectory, characterIds: [...new Set(entries.flatMap(entry => entry.characterIds || []))] }, job));
    if (generatedFingerprint(p.destination) !== fingerprint || bindingSignature(p) !== signature) return null;
    return recordBindingCheck(p, signature, Array.isArray(checked.skippedMods) ? checked.skippedMods : []);
  })().finally(() => { bindingCheck = null; });
  try {
    const state = await bindingCheck;
    return state ? bindingResult(state) : { success: true, checked: false };
  } catch { return { success: true, checked: false }; }
}
function checkBundles(manifest) {
  const changedOnly = sourceComponent.packageInfo().manifest.capabilities?.includes("incremental-bundle-validation-v1");
  return sourceComponent.runNative(["--check", "--manifest", manifest, ...(changedOnly ? ["--changed-only"] : [])]);
}
// The newest patches the running game took: they hold the bundles of the Mods changed since the
// last launch, which the next build would otherwise make again.
function reloadPatches(bundleRoot) {
  const root = path.join(bundleRoot, "reloads");
  try {
    return fs.readdirSync(root, { withFileTypes: true }).filter(entry => entry.isDirectory()).map(entry => path.join(root, entry.name))
      .map(directory => [directory, fs.statSync(directory).mtimeMs]).sort((a, b) => b[1] - a[1]).slice(0, 8).map(([directory]) => directory);
  } catch { return []; }
}
function writeJson(file, data) {
  fs.writeFileSync(file + ".new", JSON.stringify(data));
  fs.renameSync(file + ".new", file);
}
function inspectDeployment(p, entries, options) {
  const workerData = { ...p, dataRoot: getDataRoot(), entries, ...options };
  return new Promise((resolve, reject) => {
    const worker = new Worker(path.join(__dirname, "deployment-worker.cjs"), { workerData });
    worker.once("message", resolve);
    worker.once("error", reject);
    worker.once("exit", code => { if (code) reject(Error(i18n.t("arknights.errors.workerExited", { code }))); });
  });
}
async function syncForLaunch(p, entries, current, cached) {
  lastSignature = "";
  lastReports = null;
  try {
    const { fingerprint, summary } = await inspectDeployment(p, entries, { current, cached });
    const latest = paths();
    if (pendingSync || latest.library !== p.library || latest.root !== p.root || latest.gamePath !== p.gamePath) throw Error(i18n.t("arknights.errors.changed"));
    lastSync = { success: true, ...summary };
    return fingerprint;
  } catch (error) {
    lastSync = { success: false, error: error.message };
    throw error;
  }
}
// The work of a launch follows what changed since the last one. Nothing changed: no file is read.
// A Mod changed: its resources are copied, its bundles built and verified, and nothing else is
// read, written or linked. Bundles are built in the directory that holds them for that reason;
// a directory being built in has no manifest and its state says so, until the build is verified.
function prepareLoader() { return prepare(); }
async function prepare(launchCached) {
  const p = paths();
  if (!p.gamePath || !/^Arknights\.exe$/i.test(path.basename(p.gamePath)) || !fs.existsSync(p.gamePath)) throw Error(i18n.t("arknights.errors.gameMissing"));
  if ((await sourceComponent.runNative(["--status"])).running) throw Error(i18n.t("arknights.errors.gameRunning"));
  initialize();
  const entries = enabledEntries();
  const current = { generation: buildGeneration(), gamePath: p.gamePath, gameVersion: gameVersion(p.gamePath), partialBindings: partialBindings() };
  const previous = path.join(p.root, "PC-Bundles.previous");
  files.assertOutsideGame(p.bundleRoot, p.gamePath);
  files.assertOutsideGame(previous, p.gamePath);
  for (const dir of [p.bundleRoot, previous]) if (fs.existsSync(dir) && !fs.existsSync(path.join(dir, ".qaqr-generated"))) throw Error(i18n.t("arknights.errors.unowned"));
  const stateFile = path.join(p.bundleRoot, BUILD_STATE);
  const manifest = path.join(p.bundleRoot, "manifest.tsv");
  const prepared = (state, extra) => {
    const notice = skippedNotice(state.skippedMods, "arknights.skippedMods", entries);
    return { success: true, path: sourceComponent.resolveFile("loader/ArkLoader.exe"), manifest, bundleCount: state.bundleCount, resourceCount: state.resourceCount, skippedMods: state.skippedMods || [], ...(notice ? { notice } : {}), experimental: true, ...extra };
  };
  let cached = null;
  try {
    files.assertNoLinks(stateFile);
    cached = JSON.parse(fs.readFileSync(stateFile, "utf8"));
  } catch { /* Nothing built yet. */ }
  current.resourceFingerprint = await syncForLaunch(p, entries, current, cached);
  const { reusable, unchanged } = bundleCache.evaluate(cached, current);
  if (unchanged) {
    // --launch verifies the same manifest as --check. New loaders distinguish
    // a failed validation (safe to rebuild) from an error after launch began.
    const combined = launchCached && sourceComponent.packageInfo().manifest.capabilities?.includes("manifest-error-v1");
    let result;
    try {
      result = await (combined ? launchCached(manifest) : checkBundles(manifest));
    } catch (error) {
      if (combined && error.code !== "INVALID_MANIFEST") throw error;
      // The worker now needs Resources, including any missing deployed copies.
      current.resourceFingerprint = await syncForLaunch(p, entries, current, null);
    }
    if (result) {
      bundleCache.discard([previous, ...bundleCache.leftoverBuilds(p.root)]);
      return prepared(cached, { cached: true, ...(combined ? { launched: result } : {}) });
    }
  }
  if (!sourceComponent.packageInfo().manifest.capabilities?.includes("in-place-bundle-build-v1")) throw Error(i18n.t("arknights.errors.componentInvalid"));
  // Bundles of another generation are of no use to this one.
  if (!reusable && fs.existsSync(p.bundleRoot)) fs.rmSync(p.bundleRoot, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
  fs.mkdirSync(p.bundleRoot, { recursive: true });
  fs.writeFileSync(path.join(p.bundleRoot, ".qaqr-generated"), "arknights-bundles-v1");
  writeJson(stateFile, bundleCache.started(current));
  const reloads = path.join(p.bundleRoot, "reloads");
  const leftovers = bundleCache.leftoverBuilds(p.root);
  // A build stopped from the task list is taken up where it stopped by the next one, as after a quit.
  const built = await jobs.track({ kind: "arknights-build", title: "downloads.jobs.kinds.arknightsBuild" },
    job => runWorker({ action: "build-bundles", source: p.destination, gamePath: p.gamePath, output: p.bundleRoot, skipUnboundMods: true, resumeDirectories: [...reloadPatches(p.bundleRoot), ...leftovers], characterIds: [...new Set(entries.flatMap(entry => entry.characterIds || []))] }, job));
  if (pendingSync || buildGeneration() !== current.generation || generatedFingerprint(p.destination) !== current.resourceFingerprint) throw Error(i18n.t("arknights.errors.changed"));
  const skippedMods = Array.isArray(built.skippedMods) ? built.skippedMods : [];
  noteAdapted(built.adaptedMods, entries);
  writeJson(path.join(p.bundleRoot, "bundle-index.json"), { schemaVersion: 1, bundles: built.bundles, skippedMods });
  fs.rmSync(path.join(p.bundleRoot, "bundle-index.partial.jsonl"), { force: true });
  // The loader reads the bundles this build added and remembers the others, which nothing touched.
  await checkBundles(manifest);
  const state = bundleCache.record(current, { ...built, skippedMods });
  writeJson(stateFile, state);
  bundleCache.discard([reloads, previous, ...leftovers]);
  try { recordBindingCheck(p, bindingSignature(p), skippedMods); } catch { /* The next check runs its own. */ }
  return prepared(state);
}
async function launch() {
  if (processing) throw Error(i18n.t("arknights.errors.busy"));
  processing = true;
  try {
    const start = manifest => sourceComponent.runNative(["--launch", "--manifest", manifest, ...windowService.launchArguments(), ...mouseService.launchArguments()]);
    const prepared = await prepare(start);
    const result = prepared.launched || await start(prepared.manifest);
    return prepared.notice && result?.success ? { ...result, notice: prepared.notice } : result;
  } finally { finishProcessing(); }
}
// `job`, when given, is the task-list entry of a library build: it gets the worker's progress and stderr, and can stop it.
function runWorker(payload, job = null) {
  const executable = workerPath();
  if (!executable) return Promise.reject(Error(i18n.t("arknights.errors.workerMissing")));
  // Every build compares files by content and reads only those it has not met in this state.
  if (payload.action === "build-bundles") payload = { hashStore: path.join(paths().root, HASH_STORE), quality: quality.read(),
    originalHD: settings.getGameById(GAME)?.arknightsOriginalHD === true, ...payload };
  return new Promise((resolve, reject) => {
    const child = spawn(executable, [], { windowsHide: true, shell: false, cwd: path.dirname(executable), stdio: ["pipe", "pipe", "pipe"] });
    const chunks = [];
    let stderr = "";
    let size = 0;
    let failed = false;
    const fail = error => { if (!failed) { failed = true; clearTimeout(timeout); child.kill(); reject(error); } };
    const expire = () => fail(Error(i18n.t("arknights.errors.timeout")));
    // A build of the library, dry or not, reports every bundle on stderr. It has no overall limit,
    // since a large library takes longer than any fixed one on a slow machine; it is stopped when
    // it falls silent. A patch for the running game concerns a few bundles.
    const reporting = payload.action === "build-bundles" && !payload.scopeSource && !payload.scopeSources;
    let timeout = setTimeout(expire, reporting ? BUILD_SILENCE_LIMIT : 180000);
    workers.add(child);
    child.on("error", fail);
    child.stdin.on("error", fail);
    let pendingLine = "";
    job?.onCancel(() => fail(Object.assign(Error(i18n.t("downloads.jobs.canceled")), { canceled: true })));
    child.stderr.on("data", chunk => {
      const text = chunk.toString("utf8");
      stderr = (stderr + text).slice(-16384);
      if (reporting && !failed) { clearTimeout(timeout); timeout = setTimeout(expire, BUILD_SILENCE_LIMIT); }
      if (!job) return;
      const lines = (pendingLine + text).split(/\r?\n/);
      pendingLine = lines.pop();
      for (const line of lines) {
        // QAQR-PROGRESS <phase> <done> <total>, one per bundle; other lines are the worker's own output.
        const progress = /^QAQR-PROGRESS\t(\w+)\t(\d+)\t(\d+)$/.exec(line);
        if (progress) job.progress({ phase: `downloads.jobs.phases.${progress[1]}`, done: Number(progress[2]), total: Number(progress[3]) });
        else job.log(line);
      }
    });
    // The index of a full build lists every input of up to 4096 bundles.
    const outputLimit = (payload.action === "build-bundles" ? 64 : 8) * 1024 * 1024;
    child.stdout.on("data", chunk => { size += chunk.length; if (size > outputLimit) fail(Error(i18n.t("arknights.errors.tooLarge"))); else chunks.push(chunk); });
    child.on("close", code => {
      workers.delete(child);
      clearTimeout(timeout);
      if (failed) return;
      try {
        const output = Buffer.concat(chunks).toString("utf8");
        if (!output.trim()) {
          const missing = stderr.match(/ModuleNotFoundError: No module named ['"]([^'"]+)['"]/);
          throw Error(missing ? i18n.t("arknights.errors.workerDependencyMissing", { name: missing[1] }) : i18n.t("arknights.errors.workerExited", { code: code ?? "?" }));
        }
        const result = JSON.parse(output);
        if (code || !result.success) throw Error(result.error || i18n.t("arknights.errors.workerFailed"));
        resolve(result);
      } catch (error) { reject(error); }
    });
    child.stdin.end(JSON.stringify(payload));
  });
}
function resolveMod(characterName, modName) {
  const skins = require("../../characters/skins.cjs");
  characterName = skins.assertSafeAppearancePathSegment(characterName, i18n.t("backend.validation.characterName"));
  modName = skins.assertSafeAppearancePathSegment(modName, i18n.t("backend.validation.modName"));
  const modPath = directories.resolveExistingStandardModDirectory(characterName, modName, GAME);
  const resolved = typeof modPath === "string" ? modPath : modPath?.modPath || modPath?.path;
  if (!resolved || !fs.existsSync(resolved) || !files.inside(resolved, paths().library)) throw Error(i18n.t("arknights.errors.modMissing"));
  files.assertOutsideGame(resolved, paths().gamePath);
  return resolved;
}
const reloadMod = require("./reload.cjs").createModReloader({ paths, resolveMod, characterIds, sync, runNative: args => sourceComponent.runNative(args), runWorker });
const previewWorker = require("./preview-worker.cjs").createPreviewWorker({ executable: workerPath });
// An operator's original bundles can take seconds to index. Keep their listing in the
// same process for extraction, without holding up the Mods beside them.
const originalWorker = require("./preview-worker.cjs").createPreviewWorker({ executable: workerPath });
const modPreview = require("./preview.cjs").createModPreview({ paths, resolveMod,
  quality: quality.read,
  inspectMod: options => require("./appearance.cjs").previewTask("mod", options),
  inspectBundle: options => require("./appearance.cjs").previewTask("bundle", options),
  ask: (payload, priority) => (payload.gameCharacters ? originalWorker : previewWorker).request(payload, priority),
  gameVersion, characterIds, supported: () => supportsCapability("preview-serve-v1"),
  sections: characterName => require("../../characters/skins.cjs").getOfficialAppearanceSections(characterName, GAME),
  // The bundles enabled Mods replace, from the bindings the deployment uses.
  enabledBundles: previewBundles, runWorker, resourceNames: names,
  originalHD: () => settings.getGameById(GAME)?.arknightsOriginalHD === true });
// The parts in use, for the pages that show the game's own files.
function previewBundles(wanted) {
  const mods = [];
  const entries = enabledEntries();
  for (const entry of wanted ? require("./appearance.cjs").bundleCandidates(entries, wanted) : entries) {
    const [characterName, ...rest] = entry.name.split("/");
    const report = lastReports?.entries.get(entry.path);
    let groups;
    try {
      groups = (report ? selection.describeBundles(entry.path, report.identities.map(item => ({ ...item, ext: path.extname(item.path) })))
        : selection.available(entry.path, wanted).bundles).filter(item => !wanted || wanted.has(item.bundle));
    } catch { continue; }
    if (groups.length) mods.push({ characterName, modName: rest.join("/"), entry, groups, bundles: [...new Set(groups.map(item => item.bundle))] });
  }
  return mods;
}
// Queue the imported or converted Mod directly, even for a batch of many characters.
function scheduleCard(modPath) {
  setImmediate(() => {
    try {
      if (!supportsCapability("preview-serve-v1")) return;
      const { characterName: folder, modName } = layout.identify(paths().library, modPath);
      const characterName = require("../../characters/catalog.cjs").getCharacterMappingEntry(folder, GAME)?.displayName || folder;
      thumbnails.add({ path: modPath, characterName, modName });
    } catch { /* A later library sweep retries it. */ }
  });
}
// Enumerate Mod folders only. The worker classifies resources as each pending card is opened.
function cardMods(characterName) {
  const p = paths(), mods = [];
  if (!fs.existsSync(p.library)) return mods;
  const listings = new Map();
  const characters = characterName ? [directories.resolveCharacterEntry(characterName, GAME)].filter(Boolean) : directories.listCharacterDirectories(p.library, GAME, listings);
  for (const character of characters) {
    for (const entry of listings.get(character.characterRootPath) || layout.versions(character.characterRootPath)) {
      if (entry.isDirectory()) mods.push({ path: entry.path, characterName: character.displayName, modName: entry.modName });
    }
  }
  return mods;
}
const thumbnails = require("./thumbnails.cjs").createThumbnails({
  store: require("../../mods/store.cjs"), gallery: require("../../mods/preview-gallery.cjs"), preview: modPreview, jobs,
  listMods: cardMods, busy: () => processing,
  rendererPage: () => path.join(require("../../runtime/paths.cjs").mainDir, "../renderer/arknights-thumbnail.html"),
  notify: (characterName, modName, previewUrl) => require("../../desktop/notifications.cjs").notifyAllModWindowsChanged(characterName, { gameId: GAME, modName, success: true, previewUrl, previewImageId: require("../../mods/preview-gallery.cjs").CUSTOM, reason: "mod-preview-changed", resourcesChanged: false, galleryChanged: true })
});
const cursorService = require("./cursor.cjs").createCursorService({ getGamePath: () => paths().gamePath, getStateRoot: () => path.join(paths().root, "SystemCursor") });
const launchOptions = require("./launch-option.cjs");
const [windowService, mouseService, hdService] = ["window", "mouse", "originalHD"].map(name => launchOptions.createLaunchOption(name, {
  getGame: () => settings.getGameById(GAME),
  saveEnabled: enabled => settings.updateActiveGameConfig({ [launchOptions.OPTIONS[name].field]: enabled }, GAME),
  component: sourceComponent
}));
function stageFolder(library, directory, enable, scoped) {
  const target = filing.rename(directory, enable);
  if (target === directory) return null;
  const id = layout.identify(library, target);
  return { characterName: directories.resolveCharacterEntry(id.characterName, GAME, false)?.displayName || id.characterName, cleanName: id.modName, enable, current: directory, target, scoped };
}
// A preset or a queued toggle uses the same conflict rule as the interactive picker.
function stageToggle({ characterName, modName, enable, scoped = false }) {
  if (typeof enable !== "boolean") throw Error(i18n.t("arknights.errors.invalidPath"));
  const { library } = paths();
  const current = resolveMod(characterName, modName);
  if (enable) hidden.assertCharacterVisible(characterName, GAME);
  if (enable && files.inspect(current).bundles.length) throw Error(i18n.t("arknights.errors.convertFirst"));
  const switched = [];
  try {
    for (const directory of enable ? rivals(library, current) : []) switched.push(stageFolder(library, directory, false, scoped));
    const own = stageFolder(library, current, enable, scoped);
    if (own) switched.push(own);
  } catch (error) {
    undoRenames(switched);
    throw error;
  }
  return switched;
}
function undoRenames(staged) {
  for (const item of [...staged].reverse()) files.renameDirectory(item.target, item.current);
}
function failure(error) {
  return { success: false, error: error.message };
}
// One deployment and one live reload cover every staged rename. A failed
// deployment puts every folder back before the error reaches the caller.
async function commitToggles(staged, { preset = false } = {}) {
  try {
    // Validate the final set (including swaps), never a temporary mix of two presets.
    sync({ staged, recheck: preset });
    await reloadToggles(staged);
  } catch (error) {
    undoRenames(staged);
    try { sync(); } catch { /* Preserve the original error and the user's library state. */ }
    throw error;
  }
  for (const item of staged) {
    require("../../mods/conflicts.cjs").clearConflictCache(item.characterName, GAME);
    require("../../core/logger.cjs").logger.event("mod", `${item.enable ? "ON" : "OFF"} · ${item.characterName} / ${item.cleanName}`, {
      game: GAME, from: item.current, path: item.target, reload: item.reload
    }, item.reload?.reloadError ? "WARN" : "INFO");
  }
}
const reloadOf = staged => {
  const reload = staged.map(item => item.reload).filter(Boolean);
  return reload.find(item => item.reloadError) || reload.at(-1) || { autoReloaded: false };
};
async function reloadToggles(staged) {
  const reloads = new Map();
  for (const item of staged) if (item.autoReload) reloads.set(path.join(path.dirname(item.target), item.cleanName).toLowerCase(), item);
  const groups = [[...reloads.values()]];
  if (groups[0].length > 1 && !supportsMultiModReload()) groups.splice(0, 1, ...groups[0].map(item => [item]));
  while (groups.length) {
    const group = groups.shift();
    if (!group.length) continue;
    let reload;
    try { reload = await reloadMod({ mods: group.map(item => ({ characterName: item.characterName, modName: item.cleanName, delta: true })), optional: true, synced: true }); }
    catch (error) {
      if (group.some(item => item.scoped)) throw error;
      // An unsent combined patch changed nothing in the game; retry each Mod.
      if (group.length > 1 && !error.patchSent) { groups.unshift(...group.map(item => [item])); continue; }
      reload = { autoReloaded: false, reloadError: error.message };
    }
    for (const item of group) item.reload = reload;
  }
}
function supportsCapability(name) {
  try { return sourceComponent.packageInfo().manifest.capabilities?.includes(name) === true; }
  catch { return false; }
}
// The installed tools, by their program: a catalogue read by other tools is read again.
function toolsStamp() {
  try { return sourceComponent.packageInfo().manifest.files?.["ArknightsTools/ArknightsTools.exe"] || ""; }
  catch { return ""; }
}
function supportsMultiModReload() { return supportsCapability("multi-mod-reload-v1"); }
const notify = staged => {
  for (const item of staged) require("../../desktop/notifications.cjs").notifyCharacterListChanged(item.characterName, { gameId: GAME, modName: item.cleanName, reason: "toggle", resourcesChanged: false });
};
// The versions of `characterName` that were switched off to make room, for lists that show it.
const displacedBy = (staged, characterName, modName) => staged.filter(item => !item.enable && item.cleanName !== modName && item.characterName === characterName).map(item => item.cleanName);
async function toggleMod({ characterName, modName, enable, autoReload = true, batch = null }) {
  if (batch) return stageBatchToggle(batch, { characterName, modName, enable, autoReload });
  if (processing) return { success: false, error: i18n.t("arknights.errors.busy") };
  processing = true;
  try {
    const staged = stageToggle({ characterName, modName, enable });
    if (!staged.length) return { success: true, autoReloaded: false, alreadyInState: true };
    for (const item of staged) item.autoReload = autoReload;
    await commitToggles(staged);
    notify(staged);
    const displaced = displacedBy(staged, characterName, modName);
    return { success: true, persistRestored: false, ...reloadOf(staged), ...(displaced.length ? { displaced } : {}) };
  } catch (error) { return failure(error); }
  finally { finishProcessing(); }
}
// Several versions at once, in one deployment and one reload: what a page or an import asks to
// use, and what it gives back to the game. `expected` is what the page showed; a switch made
// since then is reported instead of being overwritten.
async function useVersions({ use = [], release = [], expected, approval } = {}, listed = []) {
  if (processing) return failure(Error(i18n.t("arknights.errors.busy")));
  processing = true;
  const staged = [];
  try {
    const named = value => value && typeof value.characterName === "string" && typeof value.modName === "string";
    if (![use, release, listed].every(list => Array.isArray(list) && list.length <= 5000 && list.every(named))) throw Error(i18n.t("arknights.errors.invalidPath"));
    const { library } = paths();
    const resolved = new Map();
    function folder(mod) {
      const id = mod.characterName + "/" + mod.modName;
      if (!resolved.has(id)) resolved.set(id, resolveMod(mod.characterName, mod.modName));
      return resolved.get(id);
    }
    if (expected) for (const mod of [...use, ...release, ...listed]) {
      const id = mod.characterName + "/" + mod.modName;
      if (Object.hasOwn(expected, id) && expected[id] !== !files.DISABLED.test(path.basename(folder(mod)))) throw Error(i18n.t("arknights.errors.partChanged"));
    }
    const plan = activationPlan(library, use.map(mod => {
      hidden.assertCharacterVisible(mod.characterName, GAME);
      const current = folder(mod);
      if (files.inspect(current).bundles.length) throw Error(i18n.t("arknights.errors.convertFirst"));
      return current;
    }));
    // No rename, deployment or reload before the user has confirmed this exact set.
    const disabled = new Set([...release.map(folder), ...plan.release]);
    for (const dir of plan.use) disabled.delete(dir);
    const conflicts = [...new Set([...plan.release, ...plan.skipped])].sort();
    if (conflicts.length || approval != null) {
      const stamp = crypto.createHash("sha256").update(JSON.stringify([plan.use, [...disabled].sort(), conflicts]
        .map(dirs => dirs.map(dir => [dir, filing.identity(dir)])))).digest("hex");
      if (approval != null && approval !== stamp) throw Error(i18n.t("arknights.errors.partChanged"));
      if (approval == null) return {
        success: false, approval: stamp,
        conflicts: conflicts.map(dir => layout.identify(library, dir)),
        error: i18n.t("arknights.parts.conflictTitle")
      };
    }
    try {
      for (const [dirs, enable] of [[disabled, false], [plan.use, true]]) for (const dir of dirs) {
        const change = stageFolder(library, dir, enable, true);
        if (change) staged.push(change);
      }
    } catch (error) {
      undoRenames(staged);
      throw error;
    }
    for (const item of staged) item.autoReload = true;
    if (staged.length) await commitToggles(staged);
    notify(staged);
    const { reloadError } = reloadOf(staged);
    return { success: true, changed: staged.map(item => ({ characterName: item.characterName, modName: item.cleanName, enabled: item.enable })),
      ...(plan.skipped.length ? { usedCount: plan.use.length } : {}), ...(reloadError ? { reloadError } : {}) };
  } catch (error) { return failure(error); }
  finally { finishProcessing(); }
}
// A pick only adds the selected layer. A release names either one layer or
// every version shown when the user asks for the game's original.
function usePart({ choice = null, others = [], expected, approval } = {}) {
  return useVersions({ use: choice ? [choice] : [], release: choice ? [] : others, expected, approval }, others);
}
// A preset is a whole set: what it does not name goes off.
async function applyPresetToggles(requests) {
  if (processing) return failure(Error(i18n.t("arknights.errors.busy")));
  processing = true;
  const staged = [];
  try {
    try {
      for (const request of [...requests].sort((a, b) => Number(a.enable) - Number(b.enable))) staged.push(...stageToggle(request));
    } catch (error) {
      undoRenames(staged);
      throw error;
    }
    await commitToggles(staged, { preset: true });
    return { success: true };
  } catch (error) { return failure(error); }
  finally { finishProcessing(); }
}
// The toggle queue stages renames while it walks a batch and holds the tools
// until commitToggleBatch runs, so launches and rebuilds never see half of it.
function stageBatchToggle(batch, request) {
  if (!batch.arknights) {
    if (processing) return { success: false, error: i18n.t("arknights.errors.busy") };
    processing = true;
    batch.arknights = [];
  }
  try {
    const staged = stageToggle(request);
    if (!staged.length) return { success: true, autoReloaded: false, alreadyInState: true };
    const displaced = displacedBy(staged, request.characterName, request.modName);
    const result = { success: true, persistRestored: false, ...(displaced.length ? { displaced } : {}) };
    for (const item of staged) batch.arknights.push({ ...item, autoReload: request.autoReload, request, result });
    return result;
  } catch (error) { return { success: false, error: error.message }; }
}
async function commitToggleBatch(batch) {
  const staged = batch.arknights || [];
  const requests = new Map(staged.map(item => [item.result, item.request]));
  const settle = (result, items) => Object.assign(result, reloadOf(items));
  try {
    if (!staged.length) return;
    try {
      await commitToggles(staged);
      for (const result of requests.keys()) settle(result, staged.filter(item => item.result === result));
    } catch (error) {
      if (requests.size === 1 || error.patchSent) throw error;
      // Every folder is back where it was; apply them one at a time to find the one that fails.
      for (const [result, request] of requests) {
        try {
          const again = stageToggle(request);
          for (const item of again) item.autoReload = request.autoReload;
          if (again.length) await commitToggles(again);
          settle(result, again);
        } catch (single) { Object.assign(result, failure(single)); }
      }
    }
  } catch (error) {
    for (const result of requests.keys()) Object.assign(result, failure(error));
  } finally {
    for (const item of staged) if (item.result.success) (batch.changed ||= []).push({ gameId: GAME, characterName: item.characterName, modName: item.cleanName });
    if (batch.arknights) finishProcessing();
  }
}
function finishProcessing() {
  processing = false;
  if (pendingSync) { pendingSync = false; onModsChanged(GAME); }
}
async function analyze({ characterName, modName }) {
  const source = resolveMod(characterName, modName);
  const { fingerprint, managed } = files.sourceSnapshot(source);
  const ids = characterIds(characterName);
  const result = await runWorker({ source, gamePath: paths().gamePath, characterIds: ids, ...managed });
  files.checkWorkerBindings(managed, result);
  if (files.fingerprint(source) !== fingerprint) throw Error(i18n.t("arknights.errors.changed"));
  const token = crypto.randomUUID();
  if (reports.size >= 16) reports.delete(reports.keys().next().value);
  reports.set(token, { source, fingerprint, characterName, modName, characterIds: ids, gamePath: paths().gamePath, at: Date.now(), result });
  const sections = require("../../characters/skins.cjs").getMergedAppearanceSectionDefinitions(characterName, GAME);
  const classify = require("./appearance.cjs").classifyResources;
  return { ...result, plans: result.plans.map(plan => ({ ...plan, appearanceSectionId: classify([plan], sections).sectionId })), sections: sections.map(section => ({ id: section.sectionId, name: section.nameZh || section.name })), token, collisions: files.inspect(source).collisions };
}
async function createCopy({ token, selectedIds }) {
  const report = reports.get(token);
  if (!report || Date.now() - report.at > 30 * 60 * 1000) throw Error(i18n.t("arknights.errors.changed"));
  if (report.result.kind === "bundle" && !Array.isArray(selectedIds)) throw Error(i18n.t("arknights.errors.selectionRequired"));
  if (selectedIds !== undefined && (!Array.isArray(selectedIds) || !selectedIds.length || selectedIds.some(id => !report.result.plans.some(plan => plan.id === id)))) throw Error(i18n.t("arknights.errors.selectionRequired"));
  const source = resolveMod(report.characterName, report.modName);
  if (source !== report.source || paths().gamePath !== report.gamePath) throw Error(i18n.t("arknights.errors.changed"));
  const { fingerprint, managed } = files.sourceSnapshot(source);
  if (fingerprint !== report.fingerprint) throw Error(i18n.t("arknights.errors.changed"));
  hidden.assertCharacterVisible(report.characterName, GAME);
  files.assertNoLinks(path.join(source, "tags.json"));
  const metadata = require("../../mods/metadata.cjs");
  const { tags, notes } = metadata.readModMetadataFromDir(source);
  // Only new copies use a verified shorter base. Existing directory identities
  // and user-supplied labels are never used as replacement path segments.
  const copyBase = layout.versionLabel(report.modName);
  const suffix = report.result.kind === "bundle" ? "PC" : "Repaired";
  const incoming = path.join(paths().library, layout.INCOMING, layout.isCategory(report.characterName) ? "copy" : report.characterName);
  const target = path.join(incoming, `DISABLED_${copyBase} (${suffix})`);
  if (fs.existsSync(target)) throw Error(i18n.t("arknights.errors.busy"));
  const stage = path.join(paths().root, `conversion-${crypto.randomUUID()}`);
  files.assertOutsideGame(stage, paths().gamePath);
  try {
    const result = await runWorker({ source, gamePath: report.gamePath, output: stage, selectedIds, characterIds: report.characterIds, ...managed });
    files.checkWorkerBindings(managed, result);
    if (files.fingerprint(source) !== report.fingerprint) throw Error(i18n.t("arknights.errors.changed"));
    if (result.baselineFingerprint !== report.result.baselineFingerprint || JSON.stringify(result.plans) !== JSON.stringify(report.result.plans)) throw Error(i18n.t("arknights.errors.changed"));
    files.assertLoadable(stage);
    // Keep author notes and licenses with the copy, outside deployed resources.
    for (const entry of fs.readdirSync(source, { recursive: true, withFileTypes: true })) {
      if (!entry.isFile() || !/^(?:readme|licen[cs]e|copying)(?:\.|$)/i.test(entry.name)) continue;
      const from = path.join(entry.parentPath, entry.name);
      files.assertNoLinks(from);
      const to = path.join(stage, path.relative(source, from));
      fs.mkdirSync(path.dirname(to), { recursive: true }); fs.copyFileSync(from, to);
    }
    const selected = result.plans.filter(plan => !selectedIds || selectedIds.includes(plan.id));
    const conversion = JSON.stringify({ schemaVersion: 1, kind: result.kind, plans: selected, warnings: result.warnings, sourceSha256: report.fingerprint });
    const appearances = require("../../characters/skins.cjs").getOfficialAppearanceSections(report.characterName, GAME);
    const scope = require("./appearance.cjs").classifyResources(selected, appearances);
    const store = require("../../mods/store.cjs");
    const copyMetadata = {};
    if (Array.isArray(tags) && tags.length) copyMetadata.tags = tags;
    if (typeof notes === "string" && notes.length) copyMetadata.notes = notes;
    store.transaction(() => {
      for (const file of files.storeBindings(stage)) fs.unlinkSync(path.join(stage, file.relative));
      store.set(store.owner(stage), "conversion", conversion);
      // The metadata reader merges author tags (on disk or archived) with the user's edits.
      if (Object.keys(copyMetadata).length) metadata.updateMetadata(stage, copyMetadata);
      require("../../mods/preview-gallery.cjs").copySelectedImage(source, stage);
      require("../../mods/appearance.cjs").writeModAppearanceSectionMetadata(stage, report.characterName, scope.sectionId, { gameId: GAME, source: "arknights-resources" });
      store.move(stage, target);
      fs.mkdirSync(incoming, { recursive: true });
      require("../../system/files.cjs").moveDirectoryWithFallback(stage, target);
    });
    const installedModDirs = [];
    // This is a user-requested repair/copy of a version already in the library.
    const first = await prepareImportedMod(target, installedModDirs, null);
    reports.delete(token);
    const filed = layout.identify(paths().library, first);
    require("../../desktop/notifications.cjs").notifyCharacterListChanged(filed.characterName, { gameId: GAME, reason: "arknights-copy" });
    return { success: true, ...filed, path: first, installedModDirs,
      count: result.written, scope, warnings: result.warnings };
  } finally {
    if (fs.existsSync(stage)) fs.rmSync(stage, { recursive: true, force: true });
  }
}
// On-demand only. Reuse a result until a file stamp or version order changes.
const groupedPreviews = new Map();
async function compareParts({ key, versions }, groupOnly = false) {
  const part = selection.selectionKey(key);
  if (!part || !Array.isArray(versions) || versions.length < 2 || versions.length > 64)
    throw Error(i18n.t("arknights.errors.invalidPath"));
  const { groupResources } = require("./resource-groups.cjs");
  const { library } = paths();
  const inputs = [], stamps = [];
  for (const { characterName, modName } of versions) {
    const modPath = resolveMod(characterName, modName);
    const { request, key: stamp } = await require("./appearance.cjs").previewTask("mod", { modPath, library, gamePath: "", version: "" });
    stamps.push(stamp);
    const group = groupResources(request.bindings).find(entry => entry.key === part);
    if (!group) throw Error(i18n.t("arknights.errors.changed"));
    inputs.push({ source: modPath, bindings: group.resources });
  }
  if (!groupOnly) return runWorker({ action: "compare-parts", versions: inputs });
  const kind = part.startsWith("avg/characters/") ? "story" : part.split("::")[1];
  if (!["illustration", "dynamic", "base", "battle", "story"].includes(kind)) return { success: true, groups: [] };
  const id = JSON.stringify([part, stamps]);
  if (!groupedPreviews.has(id)) {
    const job = runWorker({ action: "group-previews", versions: inputs, kind });
    groupedPreviews.set(id, job);
    job.catch(() => groupedPreviews.delete(id));
    if (groupedPreviews.size > 96) groupedPreviews.delete(groupedPreviews.keys().next().value);
  }
  return groupedPreviews.get(id);
}
// A version is renamed with its folder, so that the library reads the same in Explorer. What a
// folder cannot be called is only shown.
async function renameVersion({ characterName, modName, name }) {
  if (processing) throw Error(i18n.t("arknights.errors.busy"));
  processing = true;
  try {
    const store = require("../../mods/store.cjs");
    const current = resolveMod(characterName, modName), before = filing.clean(path.basename(current));
    const label = require("./placement.cjs").safeName(name);
    let target = current;
    if (label !== before) {
      const free = filing.availableName(path.dirname(current), label, new Set(), before);
      target = path.join(path.dirname(current), (files.DISABLED.test(path.basename(current)) ? layout.PREFIX : "") + free);
      const { library } = paths();
      store.transaction(() => {
        filing.moveRows(store.owner(current), store.owner(target));
        files.renameDirectory(current, target);
      });
      require("./settings-migration.cjs").follow([{ from: { characterName, modName }, to: { ...layout.identify(library, target), characterName } }]);
      modName = layout.identify(library, target).modName;
    }
    require("../../mods/metadata.cjs").updateMetadata(target, { displayName: name === filing.clean(path.basename(target)) ? "" : name });
    pendingSync = pendingSync || target !== current;
    return { success: true, newName: name, modName, newPath: target };
  } finally {
    finishProcessing();
    require("../../desktop/notifications.cjs").notifyAllModWindowsChanged(characterName, { gameId: GAME, modName, reason: "mod-label", resourcesChanged: false });
  }
}
// What the manager knows about one version, for its menu. With `notes` they are saved first.
function version({ characterName, modName, notes }) {
  const directory = resolveMod(characterName, modName);
  const metadata = require("../../mods/metadata.cjs"), store = require("../../mods/store.cjs");
  if (typeof notes === "string") {
    metadata.updateMetadata(directory, { notes: notes.slice(0, 4000) });
    require("../../desktop/notifications.cjs").notifyAllModWindowsChanged(characterName, { gameId: GAME, modName, reason: "mod-label", resourcesChanged: false });
  }
  const meta = metadata.readModMetadataFromDir(directory), owner = store.owner(directory);
  const read = field => { try { return JSON.parse(store.get(owner, field)); } catch { return null; } };
  return { success: true, notes: typeof meta.notes === "string" ? meta.notes : "", tags: Array.isArray(meta.tags) ? meta.tags.map(tag => tag?.name || tag).filter(tag => typeof tag === "string") : [],
    sourceUrl: require("../../mods/source-links.cjs").readSourceUrl(meta) || "", packageName: read(filing.ORIGIN)?.source || "", archiveInfo: read("archive-info") };
}
function registerIpc() {
  // Nothing waits for a worker once the manager is gone. A stopped build keeps its bundles.
  electron.app.on("will-quit", () => { for (const child of workers) child.kill(); previewWorker.stop(); originalWorker.stop(); });
  electron.ipcMain.handle("arknights:group-previews", async (_, args) => {
    try { return await compareParts(args, true); }
    catch (error) { return { success: false, error: error.message }; }
  });
  electron.ipcMain.handle("arknights:open-comparison", async (event, args) => {
    try { return await require("./comparison-window.cjs").openComparison(event.sender, args, modPreview, compareParts); }
    catch (error) { return { success: false, error: error.message }; }
  });
  electron.ipcMain.handle("arknights:quality", (_, args) => {
    try {
      if (args?.scope && processing) throw Error(i18n.t("arknights.errors.busy"));
      return quality.state(args);
    } catch (error) { return { success: false, error: error.message }; }
  });
  for (const [channel, service] of [["arknights:window-status", windowService], ["arknights:mouse-status", mouseService], ["arknights:hd-status", hdService]]) electron.ipcMain.handle(channel, async () => {
    try { return await service.status(); }
    catch (error) { return { success: false, error: error.message }; }
  });
  electron.ipcMain.handle("arknights:cursor-status", async () => {
    try { return await cursorService.status(); }
    catch (error) { return { success: false, error: error.message }; }
  });
  electron.ipcMain.handle("arknights:check-bindings", () => checkBindings());
  electron.ipcMain.handle("arknights:use-versions", (_, args) => useVersions(args || {}));
  electron.ipcMain.handle("arknights:version", (_, args) => {
    try { return version(args || {}); }
    catch (error) { return { success: false, error: error.message }; }
  });
  electron.ipcMain.handle("arknights:use-part", (_, args) => usePart(args || {}));
  // Previews only read, so they neither wait for nor hold the other operations.
  electron.ipcMain.handle("arknights:preview-open", async (_, source) => {
    try { return await modPreview.open(source || {}); }
    catch (error) { return { success: false, error: error.message }; }
  });
  electron.ipcMain.handle("arknights:preview-extract", async (_, args) => {
    try {
      const { results } = await modPreview.extract(args || {});
      // Local paths stay in this process.
      return { success: true, results: Object.fromEntries(Object.entries(results).map(([id, { directory: _directory, ...result }]) => [id, result])) };
    } catch (error) { return { success: false, error: error.message }; }
  });
  electron.ipcMain.handle("arknights:preview-still", async (_, args) => {
    try { return { success: true, ...(await modPreview.still(args || {})) }; }
    catch (error) { return { success: false, error: error.message }; }
  });
  // The operator pages warm the worker, and a Mod the pointer or the keyboard rests on is listed ahead.
  electron.ipcMain.handle("arknights:preview-warm", async (_event, source) => {
    if (!supportsCapability("preview-serve-v1")) return { success: false };
    if (!source) await modPreview.warm();
    if (source?.kind === "mod") await modPreview.open(source, { priority: "prefetch" }).catch(() => {});
    return { success: true };
  });
  electron.ipcMain.handle("arknights:preview-prioritize", (_, characterName) => {
    try {
      if (characterName?.modName && settings.getActiveGameScopeId() === GAME) {
        const { characterName: name, modName } = characterName;
        const dir = resolveMod(name, modName);
        if (supportsCapability("preview-serve-v1")) thumbnails.visible({ path: dir, characterName: name, modName });
        if (characterName.compact) return { success: true, url: require("../../mods/preview-gallery.cjs").cardUrl(dir) };
        const images = require("../../characters/images.cjs");
        return { success: true, url: images.getLocalImageUrl(images.findModPreviewImageFile(dir)) };
      }
      if (typeof characterName === "string" && characterName && supportsCapability("preview-serve-v1")) thumbnails.prioritize(characterName);
      return { success: true };
    } catch (error) { return { success: false, error: error.message }; }
  });
  // The only way a bundle outside the library reaches a preview: the user picks it here.
  electron.ipcMain.handle("arknights:preview-pick-file", async event => {
    try {
      const owner = electron.BrowserWindow.fromWebContents(event.sender);
      const picked = await electron.dialog.showOpenDialog(owner, { properties: ["openFile"], filters: [{ name: "AssetBundle", extensions: ["ab", "bundle", "unity3d"] }] });
      if (picked.canceled || !picked.filePaths[0]) return { success: false, canceled: true };
      return { success: true, token: modPreview.remember(picked.filePaths[0]), name: path.basename(picked.filePaths[0]) };
    } catch (error) { return { success: false, error: error.message }; }
  });
  for (const [channel, action] of Object.entries({
    "arknights:status": status,
    "arknights:sync": () => sync({ force: true }),
    "arknights:prepare-loader": prepareLoader,
    "arknights:reload-mod": reloadMod,
    "arknights:set-system-cursor": args => cursorService.setEnabled(args),
    "arknights:set-resizable-window": args => windowService.setEnabled(args),
    "arknights:set-mouse-coalescing": args => mouseService.setEnabled(args),
    "arknights:set-original-hd": args => hdService.setEnabled(args),
    "arknights:analyze": analyze,
    "arknights:create-copy": createCopy,
    "arknights:layout-backup": changeLayoutBackup
  })) electron.ipcMain.handle(channel, async (_, args) => {
    if (channel === "arknights:status") return status();
    if (processing) return { success: false, error: i18n.t("arknights.errors.busy") };
    processing = true;
    try { return await action(args || {}); }
    catch (error) { return { success: false, error: error.message }; }
    finally { finishProcessing(); }
  });
}

module.exports = { GAME, operatorCatalogue, paths, enabledEntries, generatedFingerprint, buildGeneration, validateLibrary, initialize, status, sync, onModsChanged, ready, tend, prepareImportedMod, describeVersions, prepareLoader, checkBindings, launch, runWorker, toolsStamp, toggleMod, renameVersion, useVersions, usePart, applyPresetToggles, commitToggleBatch, registerIpc, refreshCardPreviews: () => thumbnails.sweep(), requestCardPreview: thumbnails.visible };
