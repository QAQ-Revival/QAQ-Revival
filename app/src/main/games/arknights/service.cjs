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
    fs.mkdirSync(p.library, { recursive: true });
    if (!initializedLibraries.has(p.library)) {
      directories.ensureDefaultCharacterFolders(p.library, GAME);
      initializedLibraries.add(p.library);
    }
  } catch (error) { lastSync = { success: false, error: error.message }; }
}
function enabledEntries(extra = null) {
  const p = paths();
  validateLibrary(p.library);
  if (!fs.existsSync(p.library)) return [];
  const entries = [];
  const listings = new Map(), checkedRoots = new Set();
  for (const character of directories.listCharacterDirectories(p.library, GAME, listings)) {
    if (hidden.isCharacterHidden(character.displayName, GAME)) continue;
    files.assertNoLinks(character.characterRootPath, checkedRoots);
    const ids = characterIds(character.displayName);
    for (const mod of listings.get(character.characterRootPath) || fs.readdirSync(character.characterRootPath, { withFileTypes: true })) {
      if (!mod.isDirectory() || files.DISABLED.test(mod.name) || mod.name.startsWith(".")) continue;
      entries.push({ path: path.join(character.characterRootPath, mod.name), name: `${character.displayName}/${mod.name}`, characterIds: ids });
    }
  }
  if (extra && !entries.some(entry => entry.path === extra.path)) entries.push(extra);
  return entries.sort((a, b) => a.name.localeCompare(b.name, "zh-CN"));
}
function conflictApprovals(extra = []) {
  const key = crypto.createHash("sha256").update(path.resolve(paths().library).toLowerCase()).digest("hex");
  const stored = configStore.currentConfig.arknightsConflictApprovals?.[key];
  return { key, ids: [...new Set([...(Array.isArray(stored) ? stored : []), ...extra])] };
}
function sync({ force = false, changedModPath = "", confirmedConflictIds = [], staged, confirmed, recheck = false } = {}) {
  const p = paths();
  initialize();
  try {
    const entries = enabledEntries();
    const selectionChanges = staged && new Set();
    if (staged) {
      const choices = new Map(staged.map(item => [item.target.toLowerCase(), item.next]));
      for (const entry of entries) {
        const key = entry.path.toLowerCase();
        if (!choices.has(key)) continue;
        selectionChanges.add(entry.path);
        entry.bundleKeys = choices.get(key);
      }
    }
    const approvedConflictIds = conflictApprovals(confirmedConflictIds).ids;
    // Consecutive switches can reuse the other Mods' reports. A normal sync or launch
    // always checks the library again, including edits made outside the manager.
    const reuse = selectionChanges && !recheck && !pendingSync && lastReports?.library === p.library ? new Map(lastReports.entries) : null;
    if (reuse) for (const dir of selectionChanges) reuse.delete(dir);
    const plan = deployment.prepareDeployment(entries, { approvedConflictIds, reuse });
    if (confirmed) for (const conflict of plan.conflicts) if (confirmedConflictIds.includes(conflict.id)) confirmed.add(conflict.id);
    const signature = JSON.stringify([p.library, p.destination, approvedConflictIds, ...plan.planned.map(entry => [entry.path, ...[...entry.resources, ...entry.manifests].map(file => [file.relative, file.size, file.mtimeMs, file.ctimeMs])])]);
    lastReports = { library: p.library, entries: plan.reports, conflicts: plan.conflicts };
    if (!force && !changedModPath && lastSync?.success && signature === lastSignature && fs.existsSync(p.destination)) return lastSync;
    const { sources: _sources, approvedResourcePairs: _pairs, modOrder: _order, ...summary } = deployment.deploy({ ...p, entries, plan, force, changedModPath, approvedConflictIds, selectionChanges });
    lastSync = { success: true, ...summary };
    lastSignature = signature;
  } catch (error) {
    if (staged && error.conflicts) throw error;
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
function assertCanEnable(modPath, { characterName = "", confirmedConflictIds = [] } = {}) {
  characterName = directories.resolveCharacterEntry(characterName, GAME)?.displayName || characterName;
  deployment.planDeployment(enabledEntries({ path: modPath, name: (characterName ? characterName + "/" : "") + path.basename(modPath).replace(files.DISABLED, "") }), { approvedConflictIds: conflictApprovals(confirmedConflictIds).ids });
}
async function prepareImportedMod(modPath, installed = []) {
  const p = paths();
  validateLibrary(p.library);
  if (!files.inside(modPath, p.library)) throw Error(i18n.t("arknights.errors.invalidPath"));
  const report = files.inspect(modPath);
  if (report.kind === "unknown") throw Error(i18n.t("arknights.errors.noResources"));
  // Import into the normal QAQR library; only explicit enabling deploys resources.
  const destination = path.join(path.dirname(modPath), `DISABLED_${path.basename(modPath).replace(files.DISABLED, "")}`);
  if (destination !== modPath) files.renameDirectory(modPath, destination);
  const parts = require("./split.cjs").splitImported(destination);
  const first = installed.length;
  const folder = path.basename(path.dirname(destination));
  const infer = folder === "其他" || /^char_\d+_[a-z0-9]+$/i.test(folder);
  const importer = require("./import-pc.cjs");
  for (let item of parts) {
    const part = parts.length === 1 ? report : files.inspect(item);
    if (infer) {
      const name = require("./operators.cjs").operatorOf(part, id =>
        require("../../characters/catalog.cjs").getCharacterMappingEntry(id, GAME)?.displayName,
      bundle => require("../../ipc/characters.cjs").portraitOperator?.(bundle));
      if (name && !hidden.isCharacterHidden(name, GAME)) {
        const target = directories.resolveCanonicalCharacterInstallTarget(name, GAME);
        item = importer.relocate(item, target.characterPath, p.library);
      }
    }
    if (part.bundles.length) {
      const store = require("../../mods/store.cjs");
      const owner = store.owner(item);
      let issue;
      try {
        const converted = await importer.convert(item, { ...p, characterIds: characterIds(path.basename(path.dirname(item))), runWorker });
        if (converted?.unmatched) issue = i18n.t("arknights.errors.autoPartial", { count: converted.unmatched });
      } catch (error) {
        // An unreadable or unsupported AB remains a disabled, repairable import.
        issue = error.message;
      }
      store.set(owner, "arknights-import-issue", issue || null);
    }
    installed.push(item);
    scheduleCard(item);
  }
  return installed[first];
}
function status() {
  const p = paths();
  return { success: true, ...p, ...sourceComponent.state(), sync: lastSync, migrationError: configStore.currentConfig.arknightsMigrationError || "" };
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
// A check is redone when the game's bundles or the tools change; a build in between records its own result.
function bindingSignature(p) {
  return crypto.createHash("sha256").update(JSON.stringify([p.gamePath.toLowerCase(), gameVersion(p.gamePath), buildGeneration()])).digest("hex");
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
  const workerData = { ...p, dataRoot: getDataRoot(), entries, approvedConflictIds: conflictApprovals().ids, ...options };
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
  const current = { generation: buildGeneration(), gamePath: p.gamePath, gameVersion: gameVersion(p.gamePath) };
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
  enabledBundles: previewBundles });
function previewBundles(wanted) {
  const mods = [], owners = new Map(), overlapping = new Map();
  const entries = enabledEntries();
  const candidates = wanted ? require("./appearance.cjs").bundleCandidates(entries, wanted) : entries;
  for (const entry of candidates) {
    const [characterName, ...rest] = entry.name.split("/");
    const report = lastReports?.entries.get(entry.path);
    let groups;
    try {
      const bindings = report ? selection.describeBundles(entry.path, report.identities
        .map(item => ({ ...item, ext: path.extname(item.path) }))).filter(item => !wanted || wanted.has(item.bundle))
        : selection.available(entry.path, wanted).bundles;
      groups = bindings.filter(item => item.enabled);
    } catch { continue; }
    if (!groups.length) continue;
    mods.push({ characterName, modName: rest.join("/"), groups, bundles: [...new Set(groups.map(item => item.bundle))] });
    for (const group of groups) for (const target of group.targets) {
      const key = group.bundle + "/" + target;
      const previous = owners.get(key);
      if (previous && previous.name !== entry.name) {
        overlapping.set(previous.name, previous);
        overlapping.set(entry.name, entry);
      } else owners.set(key, entry);
    }
  }
  // Two Mods on one AB may target entirely different objects. Only compare actual
  // overlapping targets, reusing the deployment's byte-level decisions where possible.
  if (overlapping.size) {
    const conflicts = lastReports?.conflicts || deployment.findConflicts([...overlapping.values()]);
    for (const mod of mods) for (const group of mod.groups) {
      group.conflict = conflicts.some(item => item.bundle === group.bundle && group.targets.includes(item.hash) &&
        item.mods.includes(mod.characterName + "/" + mod.modName));
    }
  }
  return mods;
}
// Queue the imported or converted Mod directly, even for a batch of many characters.
function scheduleCard(modPath) {
  setImmediate(() => {
    try {
      if (!supportsCapability("preview-serve-v1")) return;
      const folder = path.basename(path.dirname(modPath));
      const characterName = require("../../characters/catalog.cjs").getCharacterMappingEntry(folder, GAME)?.displayName || folder;
      thumbnails.add({ path: modPath, characterName, modName: path.basename(modPath).replace(files.DISABLED, "") });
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
    let entries;
    try { entries = listings.get(character.characterRootPath) || fs.readdirSync(character.characterRootPath, { withFileTypes: true }); } catch { continue; }
    for (const entry of entries) {
      if (!entry.isDirectory() || entry.name.startsWith(".")) continue;
      mods.push({ path: path.join(character.characterRootPath, entry.name), characterName: character.displayName, modName: entry.name.replace(files.DISABLED, "") });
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
function stageToggle({ characterName, modName, enable, confirmedConflictIds = [], bundleKeys }) {
  if (typeof enable !== "boolean") throw Error(i18n.t("arknights.errors.invalidPath"));
  const current = resolveMod(characterName, modName);
  if (enable) hidden.assertCharacterVisible(characterName, GAME);
  const previous = selection.getSelection(current);
  const next = bundleKeys === undefined ? previous : selection.normalize(bundleKeys);
  const selectionChanged = JSON.stringify(previous) !== JSON.stringify(next);
  const cleanName = path.basename(current).replace(files.DISABLED, "");
  const target = path.join(path.dirname(current), enable ? cleanName : "DISABLED_" + cleanName);
  if (current === target && !selectionChanged) return null;
  if (current !== target) {
    if (fs.existsSync(target)) throw Error(i18n.t("arknights.errors.invalidPath"));
    files.renameDirectory(current, target);
  }
  return { characterName, cleanName, enable, current, target, confirmedConflictIds, previous, next, selectionChanged,
    scoped: bundleKeys !== undefined || previous !== null };
}
function undoRenames(staged) {
  for (const item of [...staged].reverse()) if (item.current !== item.target) files.renameDirectory(item.target, item.current);
}
function saveSelections(staged, field) {
  const changed = staged.filter(item => item.selectionChanged);
  if (!changed.length) return;
  require("../../mods/store.cjs").transaction(() => {
    for (const item of changed) selection.setSelection(item.target, item[field]);
  });
}
function failure(error) {
  return { success: false, error: error.message, ...(error.conflicts ? { conflicts: error.conflicts } : {}) };
}
// One deployment and one live reload cover every staged rename. A failed
// deployment puts every folder back before the error reaches the caller.
async function commitToggles(staged, { preset = false } = {}) {
  const confirmedConflictIds = [...new Set(staged.filter(item => item.enable).flatMap(item => item.confirmedConflictIds))];
  const previousApprovals = configStore.currentConfig.arknightsConflictApprovals;
  const confirmed = new Set();
  let savedApprovals = false;
  let savedSelections = false;
  try {
    // Validate the final set (including swaps), never a temporary mix of two presets.
    sync({ confirmedConflictIds, confirmed, staged, recheck: preset });
    saveSelections(staged, "next");
    savedSelections = true;
    if (confirmed.size) {
      const approvals = conflictApprovals(confirmed);
      configStore.currentConfig.arknightsConflictApprovals = { ...previousApprovals, [approvals.key]: approvals.ids };
      if (!configStore.saveConfig(configStore.currentConfig)) throw Error(i18n.t("arknights.errors.approvalSave"));
      savedApprovals = true;
    }
    await reloadToggles(staged);
  } catch (error) {
    if (previousApprovals === undefined) delete configStore.currentConfig.arknightsConflictApprovals;
    else configStore.currentConfig.arknightsConflictApprovals = previousApprovals;
    undoRenames(staged);
    if (savedSelections) saveSelections([...staged].reverse(), "previous");
    if (savedApprovals) configStore.saveConfig(configStore.currentConfig);
    // A conflict is rejected before any deployment or saved choice. Nothing to redeploy.
    if (!error.conflicts) {
      try { sync(); } catch { /* Preserve the original error and the user's library state. */ }
    }
    throw error;
  }
  for (const item of staged) {
    require("../../mods/conflicts.cjs").clearConflictCache(item.characterName, GAME);
    require("../../core/logger.cjs").logger.event("mod", `${item.enable ? "ON" : "OFF"} · ${item.characterName} / ${item.cleanName}`, {
      game: GAME, from: item.current, path: item.target, previous: item.previous, selection: item.next, reload: item.reload
    }, item.reload?.reloadError ? "WARN" : "INFO");
    Object.assign(item.result, { success: true, persistRestored: false, ...(item.reload || { autoReloaded: false }) });
  }
}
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
async function toggleMod({ characterName, modName, enable, autoReload = true, confirmedConflictIds = [], batch = null, bundleKeys }) {
  if (batch) return stageBatchToggle(batch, { characterName, modName, enable, autoReload, confirmedConflictIds, bundleKeys });
  if (processing) return { success: false, error: i18n.t("arknights.errors.busy") };
  processing = true;
  try {
    const staged = stageToggle({ characterName, modName, enable, confirmedConflictIds, bundleKeys });
    if (!staged) return { success: true, autoReloaded: false, alreadyInState: true };
    const result = {};
    await commitToggles([{ ...staged, autoReload, result }]);
    require("../../desktop/notifications.cjs").notifyCharacterListChanged(characterName, { gameId: GAME, modName: staged.cleanName, reason: "toggle", resourcesChanged: false });
    return result;
  } catch (error) { return failure(error); }
  finally { finishProcessing(); }
}
async function setBundles({ characterName, modName, keys, enable, autoReload = true, confirmedConflictIds = [] } = {}) {
  if (processing) return failure(Error(i18n.t("arknights.errors.busy")));
  try {
    if (typeof autoReload !== "boolean" || !Array.isArray(confirmedConflictIds) || confirmedConflictIds.some(id => typeof id !== "string")) throw Error(i18n.t("arknights.errors.invalidPath"));
    const next = selection.change(resolveMod(characterName, modName), keys, enable);
    const result = await toggleMod({ characterName, modName, enable: next.enabled, bundleKeys: next.bundleKeys, autoReload, confirmedConflictIds });
    return result.success ? { ...result, enabled: next.enabled, bundles: next.bundles } : result;
  } catch (error) { return failure(error); }
}
// One part of the game changes hands in a single deployment and reload: the
// chosen Mod takes it, the other Mods named give up only that part, and with
// no choice it goes back to the game. `expected` is what the page showed; a
// switch made since then is reported instead of being overwritten.
async function usePart({ key, choice = null, others = [], expected, confirmedConflictIds = [] } = {}) {
  if (processing) return failure(Error(i18n.t("arknights.errors.busy")));
  processing = true;
  const staged = [];
  try {
    const named = value => value && typeof value.characterName === "string" && typeof value.modName === "string";
    if (!Array.isArray(others) || others.length > 256 || !others.every(named) || (choice !== null && !named(choice)) ||
        !Array.isArray(confirmedConflictIds) || confirmedConflictIds.some(id => typeof id !== "string")) throw Error(i18n.t("arknights.errors.invalidPath"));
    const owners = new Map();
    for (const mod of [...others, ...(choice ? [choice] : [])]) {
      const id = mod.characterName + "/" + mod.modName;
      if (!owners.has(id)) owners.set(id, { characterName: mod.characterName, modName: mod.modName, directory: resolveMod(mod.characterName, mod.modName) });
    }
    if (expected) for (const [id, mod] of owners) {
      const active = selection.covering(selection.available(mod.directory).bundles, selection.selectionKey(key)).some(item => item.enabled);
      if (Object.hasOwn(expected, id) && expected[id] !== active) throw Error(i18n.t("arknights.errors.partChanged"));
    }
    const chosen = choice && owners.get(choice.characterName + "/" + choice.modName);
    const plan = selection.usePart([...owners.values()], key, chosen);
    try {
      for (const { characterName, modName, enable, bundleKeys } of plan) {
        const item = stageToggle({ characterName, modName, enable, bundleKeys, confirmedConflictIds });
        if (item) staged.push({ ...item, autoReload: true, result: {} });
      }
    } catch (error) {
      undoRenames(staged);
      throw error;
    }
    if (staged.length) await commitToggles(staged);
    for (const item of staged) require("../../desktop/notifications.cjs").notifyCharacterListChanged(item.characterName, { gameId: GAME, modName: item.cleanName, reason: "toggle", resourcesChanged: false });
    const reloadError = staged.map(item => item.result.reloadError).find(Boolean);
    return { success: true, changed: staged.map(item => ({ characterName: item.characterName, modName: item.cleanName, enabled: item.enable })), ...(reloadError ? { reloadError } : {}) };
  } catch (error) { return failure(error); }
  finally { finishProcessing(); }
}
async function applyPresetToggles(requests) {
  if (processing) return failure(Error(i18n.t("arknights.errors.busy")));
  processing = true;
  const staged = [];
  try {
    try {
      for (const request of requests) {
        const item = stageToggle({ ...request, confirmedConflictIds: [] });
        if (item) staged.push({ ...item, autoReload: false, result: {} });
      }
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
    if (!staged) return { success: true, autoReloaded: false, alreadyInState: true };
    const result = { success: true, persistRestored: false };
    batch.arknights.push({ ...staged, autoReload: request.autoReload, request, result });
    return result;
  } catch (error) { return { success: false, error: error.message }; }
}
async function commitToggleBatch(batch) {
  const staged = batch.arknights || [];
  try {
    if (!staged.length) return;
    try { await commitToggles(staged); }
    catch (error) {
      if (staged.length === 1 || error.patchSent) throw error;
      // Every folder is back where it was; apply them one at a time to find the one that fails.
      for (const item of staged) {
        try {
          const again = stageToggle(item.request);
          if (again) await commitToggles([{ ...again, autoReload: item.autoReload, result: item.result }]);
        } catch (single) { Object.assign(item.result, failure(single)); }
      }
    }
  } catch (error) {
    for (const item of staged) Object.assign(item.result, failure(error));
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
  const { tags, notes, importDisplayName } = metadata.readModMetadataFromDir(source);
  // Only new copies use a verified shorter base. Existing directory identities
  // and user-supplied labels are never used as replacement path segments.
  const copyBase = importDisplayName || report.modName;
  const suffix = report.result.kind === "bundle" ? "PC" : "Repaired";
  let target;
  for (let index = 0; index < 1000; index++) {
    const name = `${copyBase} (${suffix}${index ? ` ${index + 1}` : ""})`;
    const enabled = path.join(path.dirname(source), name);
    const disabled = path.join(path.dirname(source), `DISABLED_${name}`);
    if (!fs.existsSync(enabled) && !fs.existsSync(disabled)) { target = disabled; break; }
  }
  if (!target) throw Error(i18n.t("arknights.errors.tooLarge"));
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
      require("../../system/files.cjs").moveDirectoryWithFallback(stage, target);
    });
    const installedModDirs = require("./split.cjs").splitImported(target);
    reports.delete(token);
    for (const item of installedModDirs) scheduleCard(item);
    target = installedModDirs[0];
    require("../../desktop/notifications.cjs").notifyCharacterListChanged(report.characterName, { gameId: GAME, reason: "arknights-copy" });
    return { success: true, modName: path.basename(target).replace(/^DISABLED_/, ""), path: target, installedModDirs,
      count: result.written, scope, warnings: result.warnings };
  } finally {
    if (fs.existsSync(stage)) fs.rmSync(stage, { recursive: true, force: true });
  }
}
async function compareParts({ key, versions }) {
  const part = selection.selectionKey(key);
  if (!part || !Array.isArray(versions) || versions.length < 2 || versions.length > 64)
    throw Error(i18n.t("arknights.errors.invalidPath"));
  const { groupResources } = require("./resource-groups.cjs");
  const { library } = paths();
  const inputs = [];
  for (const { characterName, modName } of versions) {
    const modPath = resolveMod(characterName, modName);
    const { request } = await require("./appearance.cjs").previewTask("mod", { modPath, library, gamePath: "", version: "" });
    const group = groupResources(request.bindings).find(entry => entry.key === part);
    if (!group) throw Error(i18n.t("arknights.errors.changed"));
    inputs.push({ source: modPath, bindings: group.resources });
  }
  return runWorker({ action: "compare-parts", versions: inputs });
}
function registerIpc() {
  // Nothing waits for a worker once the manager is gone. A stopped build keeps its bundles.
  electron.app.on("will-quit", () => { for (const child of workers) child.kill(); previewWorker.stop(); originalWorker.stop(); });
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
  electron.ipcMain.handle("arknights:set-bundles", (_, args) => setBundles(args || {}));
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
    "arknights:create-copy": createCopy
  })) electron.ipcMain.handle(channel, async (_, args) => {
    if (channel === "arknights:status") return status();
    if (processing) return { success: false, error: i18n.t("arknights.errors.busy") };
    processing = true;
    try { return await action(args || {}); }
    catch (error) { return { success: false, error: error.message }; }
    finally { finishProcessing(); }
  });
}

module.exports = { GAME, paths, enabledEntries, generatedFingerprint, buildGeneration, validateLibrary, initialize, status, sync, onModsChanged, assertCanEnable, prepareImportedMod, prepareLoader, checkBindings, launch, runWorker, toolsStamp, toggleMod, setBundles, usePart, applyPresetToggles, commitToggleBatch, registerIpc, refreshCardPreviews: () => thumbnails.sweep(), requestCardPreview: thumbnails.visible };
