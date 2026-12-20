"use strict";

// Game settings > Texture memory: scans the Mods of a game's loaders, compares the estimate with the graphics
// card, and runs backed-up conversions. The renderer names textures from the last scan; only those the scan
// judged convertible, inside a loader's Mod folder, are ever written.
const path = require("node:path");
const fs = require("node:fs");
const childProcess = require("node:child_process");
const electron = require("electron");
const i18n = require("../../shared/i18n/core.cjs");
const coreLogger = require("../core/logger.cjs");
const { getLoaderDataRoot } = require("../runtime/data-paths.cjs");
const definitions = require("../games/definitions.cjs");
const { scanLibrary, selectForRun } = require("../textures/scan.cjs");
const { createOptimizer } = require("../textures/optimize.cjs");
const { jobs } = require("../core/jobs.cjs");
const { createTexconvBackend } = require("../textures/texconv.cjs");
const { readGpuMemory, enumerate } = require("../textures/gpu-memory.cjs");
const { runtimeBackend } = require("../install/mi-forks.cjs");

const MAX_ITEMS = 500;
const scans = new Map();
const optimizers = new Map();
let gpuMemory = null;

// The conversion program shipped beside UnRAR.exe. It runs only when its checksum matches the pinned release.
const resolveBackend = () => createTexconvBackend({ executable: require("../overlay/helper-paths.cjs").resolveBundledHelperPath("texconv.exe") });

function optimizerFor(gameId) {
  if (!definitions.getGameLoaders(gameId).length) throw Error(i18n.t("settings.textures.errors.unknownGame"));
  if (!optimizers.has(gameId)) {
    optimizers.set(gameId, createOptimizer({ backupRoot: path.join(getLoaderDataRoot("Manager/TextureBackups"), gameId), backend: resolveBackend() }));
  }
  return optimizers.get(gameId);
}
const anyBusy = () => [...optimizers.values()].some(optimizer => optimizer.busy());

// Dedicated memory of the largest display adapter, from the driver's registry entry (exact past 4 GB).
function registryCapacity() {
  if (gpuMemory) return gpuMemory;
  const key = "HKLM\\SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";
  const query = value => new Promise(resolve => childProcess.execFile("reg", ["query", key, "/s", "/v", value], { windowsHide: true, timeout: 10000 }, (error, stdout) => resolve(error ? "" : String(stdout))));
  gpuMemory = Promise.all([query("HardwareInformation.qwMemorySize"), query("DriverDesc")]).then(([sizes, names]) => parseGpuMemory(sizes, names)).catch(() => null);
  return gpuMemory;
}
function parseGpuMemory(sizes, names) {
  const read = (text, pattern) => {
    const values = new Map();
    let current = null;
    for (const line of text.split(/\r?\n/)) {
      if (/^HKEY_/i.test(line)) current = line.trim().toLowerCase();
      const match = pattern.exec(line);
      if (match && current) values.set(current, match[1].trim());
    }
    return values;
  };
  const memory = read(sizes, /HardwareInformation\.qwMemorySize\s+REG_QWORD\s+(0x[0-9a-f]+)/i);
  const labels = read(names, /DriverDesc\s+REG_SZ\s+(.+)$/);
  let best = null;
  for (const [adapter, hex] of memory) {
    const bytes = Number(BigInt(hex));
    if (!best || bytes > best.bytes) best = { name: labels.get(adapter) || "", bytes };
  }
  return best;
}

// Read the configured importer once, and only for scans that encounter a Vulkan variant.
async function efmiBackend() {
  const { miRoot } = require("../install/xxmi.cjs").resolveInstallation("endfield") || {};
  if (!miRoot) return null;
  const bytes = await fs.promises.readFile(path.join(miRoot, "d3d11.dll"));
  return bytes.length ? runtimeBackend(bytes) : null;
}

// Every Mod of every loader the game shows, with whether it loads at the next launch.
function gameMods(gameId) {
  const loaders = require("../mods/loaders.cjs");
  const roots = [], mods = [];
  let backend;
  const readBackend = () => backend ??= efmiBackend().catch(() => null);
  for (const described of loaders.describe(gameId)) {
    const loader = definitions.getGameLoader(gameId, described.id);
    const root = loader && loaders.loaderModsRoot(gameId, loader);
    if (!root) continue;
    roots.push(root);
    const { modState } = loader;
    let characters = [];
    try {
      characters = fs.readdirSync(root, { withFileTypes: true }).filter(entry => entry.isDirectory() && !entry.name.startsWith("."));
    } catch { /* A loader without a Mod folder yet. */ }
    for (const character of characters) {
      let entries = [];
      try {
        entries = fs.readdirSync(path.join(root, character.name), { withFileTypes: true });
      } catch { continue; }
      for (const entry of entries) {
        if (!entry.isDirectory() || entry.name.startsWith(".")) continue;
        const dir = path.join(root, character.name, entry.name);
        const on = modState.kind === "marker-file" ? fs.existsSync(path.join(dir, modState.file)) : !entry.name.toUpperCase().startsWith(modState.prefix.toUpperCase());
        mods.push({ loader: loader.id, loaderLabel: loader.label, character: character.name, name: entry.name, dir,
          enabled: described.enabled && on, readBackend: loader.id === "efmi" ? readBackend : undefined });
      }
    }
  }
  return { roots, mods };
}

const view = texture => ({
  path: texture.path,
  relative: texture.relative,
  loaderLabel: texture.loaderLabel,
  character: texture.character,
  mod: texture.mod,
  modEnabled: texture.modEnabled,
  kind: texture.kind,
  width: texture.width,
  height: texture.height,
  mips: texture.mips,
  format: texture.format,
  vram: texture.vram,
  counted: texture.counted,
  flags: texture.flags,
  saving: texture.saving,
  plan: texture.plan,
  reason: texture.reason,
  // { plan, saving, reason } for each combination of steps, keyed like "101" (compress, downscale, mips).
  plans: texture.plans
});

async function scan({ gameId, scope }) {
  const optimizer = optimizerFor(gameId);
  const { roots, mods } = gameMods(gameId);
  const [result, gpu, backend, runs] = await Promise.all([
    scanLibrary({ mods, scope: scope === "all" ? "all" : "enabled" }),
    readGpuMemory({
      enumerate,
      activeDevices: async () => (await electron.app.getGPUInfo("basic")).gpuDevice || [],
      registry: registryCapacity
    }),
    optimizer.status(),
    optimizer.listRuns()
  ]);
  scans.set(gameId, { roots, byPath: new Map(result.textures.map(texture => [texture.path, texture])) });
  coreLogger.logger.info(`[Textures] Scanned ${gameId}: ${result.textures.length} files in ${result.durationMs} ms`);
  const flagged = result.textures.filter(texture => texture.flags.length)
    .sort((a, b) => !!b.plan - !!a.plan || b.saving - a.saving || b.vram - a.vram);
  return {
    scope: result.scope,
    durationMs: result.durationMs,
    totals: result.totals,
    problems: result.problems,
    byCharacter: result.byCharacter.slice(0, 12),
    byMod: result.byMod.slice(0, 12),
    items: flagged.slice(0, MAX_ITEMS).map(view),
    truncated: Math.max(0, flagged.length - MAX_ITEMS),
    gpu,
    backend,
    runs
  };
}

async function optimize(event, { gameId, paths, steps }) {
  if (anyBusy()) throw Error(i18n.t("settings.textures.errors.busy"));
  const last = scans.get(gameId);
  if (!last) throw Error(i18n.t("settings.textures.errors.rescan"));
  // Plans are worked out again from the scan with the page's switches; none is taken from the request.
  const items = selectForRun(last.byPath, paths, steps);
  if (!items.length) throw Error(i18n.t("settings.textures.errors.nothingSelected"));
  const send = progress => {
    if (!event.sender.isDestroyed?.()) event.sender.send("textures:progress", { gameId, ...progress });
  };
  // Listed in the task list, where it can also be stopped; each file it reaches is a log line.
  const optimizer = optimizerFor(gameId);
  const job = jobs.start({ kind: "texture-convert", title: "downloads.jobs.kinds.textureConvert", cancel: () => optimizer.cancel() });
  try {
    const result = await optimizer.run({
      items, roots: last.roots, onProgress: progress => {
        send(progress);
        job.progress({ phase: "downloads.jobs.phases.convert", done: progress.done, total: progress.total });
        if (progress.current) job.log(progress.current);
      }
    });
    job.succeed();
    scans.delete(gameId);
    coreLogger.logger.info(`[Textures] Converted ${result.replaced} files for ${gameId} (run ${result.runId})`);
    return { result, runs: await optimizerFor(gameId).listRuns() };
  } catch (error) {
    scans.delete(gameId);
    if (error.canceled) {
      job.canceled();
      throw Error(i18n.t("settings.textures.errors.canceled"));
    }
    const key = `settings.textures.errors.${error.rolledBack ? "rolledBack" : "rollbackFailed"}`;
    const message = i18n.t(key, { reason: errorText(error.message) });
    job.fail(message);
    throw Error(message);
  }
}

const KNOWN_ERRORS = ["noBackend", "unavailable", "missing", "checksum", "timeout", "busy", "outputMismatch", "backupVerify"];
const errorText = message => KNOWN_ERRORS.includes(message) ? i18n.t(`settings.textures.errors.${message}`) : message;

function registerIpc() {
  const handle = (channel, action) => electron.ipcMain.handle(channel, async (event, payload) => {
    try {
      return { success: true, ...(await action(payload, event)) };
    } catch (error) {
      coreLogger.logger.warn(`[Textures] ${channel} failed:`, error?.message || error);
      return { success: false, error: errorText(error?.message || String(error)) };
    }
  });
  handle("textures:scan", payload => scan(payload || {}));
  handle("textures:optimize", (payload, event) => optimize(event, payload || {}));
  handle("textures:cancel", () => ({ canceled: [...optimizers.values()].some(optimizer => optimizer.cancel()) }));
  handle("textures:restore", async ({ gameId, runId } = {}) => {
    if (anyBusy()) throw Error("busy");
    const job = jobs.start({ kind: "texture-restore", title: "downloads.jobs.kinds.textureRestore" });
    let result;
    try {
      result = await optimizerFor(gameId).restore(runId);
      job.succeed();
    } catch (error) {
      job.fail(errorText(error?.message || String(error)));
      throw error;
    }
    scans.delete(gameId);
    return { result, runs: await optimizerFor(gameId).listRuns() };
  });
  handle("textures:discard", async ({ gameId, runId } = {}) => {
    await optimizerFor(gameId).discard(runId);
    return { runs: await optimizerFor(gameId).listRuns() };
  });
}

module.exports = { registerIpc, parseGpuMemory };
