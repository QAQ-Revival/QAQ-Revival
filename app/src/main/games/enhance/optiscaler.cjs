"use strict";

// OptiScaler inside a game that has DLSS of its own: it takes the game's DLSS calls and answers them with DLSS or
// XeSS, and can run NVIDIA's DLSS 5 model over the result, before the interface is drawn.
//
// data/OptiScaler holds the shared XeSS library, the user's DLSS 5 model and one folder per game with its settings.
// How it reaches the game differs:
// - loader: EFMR's loader takes the DLL along, straight from the game's folder in data. Nothing is written beside
//   the game.
// - proxy: the game is started by its own launcher, so the DLL sits beside the executable under the name of a
//   system library the game loads. Only files placed here are ever replaced or removed.
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const i18n = require("../../../shared/i18n/core.cjs");
const { replaceFiles } = require("../../install/mi-forks.cjs");
const { inspectModel, MODEL } = require("./dlss-files.cjs");
const DLL = "OptiScaler.dll", FORWARDER = "nvngx.dll_dlssnr.dll", CONFIG = "OptiScaler.ini", PROXY = "winmm.dll", LOG = "OptiScaler.log";
const SOURCE = "https://github.com/Dagherbou/OptiScaler_DLSSNR";
// The model's own floor: an RTX 50 card and the first driver that runs it.
const MODEL_SERIES = 50, MODEL_DRIVER = 616.56;
const UPSCALERS = ["dlss", "xess"];
const LIMITS = { strength: [0, 1.5], colour: [0, 1], scale: [0.5, 1] };
const DEFAULTS = { upscaler: "dlss", neural: false, strength: 1, colour: 1, scale: 0.5 };
// The game does its own DLSS without help. OptiScaler goes in for anything else and comes out again after it.
const needed = ({ upscaler, neural }) => upscaler !== DEFAULTS.upscaler || neural;
const fail = (key, values) => Error(i18n.t(`backend.enhance.${key}`, values));
const hash = bytes => crypto.createHash("sha256").update(bytes).digest("hex");
const isFile = file => { try { return fs.statSync(file).isFile(); } catch { return false; } };
const fileHash = file => isFile(file) ? hash(fs.readFileSync(file)) : null;
const readText = file => { try { return fs.readFileSync(file, "utf8").replace(/^\uFEFF/, ""); } catch { return ""; } };

function readIni(text) {
  const values = {};
  let section = "";
  for (const line of text.split(/\r?\n/)) {
    const head = /^\s*\[([^\]]+)\]/.exec(line), entry = /^\s*([^;#=\s][^=]*?)\s*=\s*(.*?)\s*$/.exec(line);
    if (head) section = head[1];
    else if (entry) values[`${section}.${entry[1]}`] = entry[2];
  }
  return values;
}
// Sets keys and leaves every other line, so what the user changed in OptiScaler's own menu stays.
function writeIni(text, changes) {
  const lines = text ? text.split(/\r?\n/) : [];
  for (const [name, value] of Object.entries(changes)) {
    const [section, key] = name.split(/\.(.*)/s);
    let start = lines.findIndex(line => line.trim().toLowerCase() === `[${section.toLowerCase()}]`);
    if (start < 0) {
      if (lines.length && lines.at(-1).trim()) lines.push("");
      start = lines.push(`[${section}]`) - 1;
    }
    let end = start + 1;
    while (end < lines.length && !/^\s*\[/.test(lines[end])) end++;
    const at = lines.findIndex((line, index) => index > start && index < end && line.split("=")[0].trim().toLowerCase() === key.toLowerCase() && line.includes("="));
    if (at >= 0) lines[at] = `${key}=${value}`;
    else {
      while (end > start + 1 && !lines[end - 1].trim()) end--;
      lines.splice(end, 0, `${key}=${value}`);
    }
  }
  return lines.join("\r\n").replace(/(?:\r\n)*$/, "\r\n");
}
function options(text) {
  const ini = readIni(text);
  const number = (key, fallback) => { const value = Number(ini[key]); return ini[key] && Number.isFinite(value) ? value : fallback; };
  return {
    upscaler: /^xess/i.test(ini["Upscalers.Dx12Upscaler"] || "") ? "xess" : "dlss",
    neural: /^true$/i.test(ini["DlssNr.Enabled"] || ""),
    strength: number("DlssNr.TransferStrength", DEFAULTS.strength),
    colour: number("DlssNr.ColourStrength", DEFAULTS.colour),
    scale: number("DlssNr.WorkingScale", DEFAULTS.scale)
  };
}
// Every key QAQR owns. The menu and its swapchain hooks stay off: they would sit between the game, its frame
// generation and the HDR output of the Mod loader.
function configuration(settings, { libraries, log }) {
  const { upscaler, neural } = settings;
  return {
    "Upscalers.Dx11Upscaler": upscaler === "xess" ? "xess_12" : neural ? "dlss_12" : "dlss",
    "Upscalers.Dx12Upscaler": upscaler,
    "Upscalers.VulkanUpscaler": upscaler,
    "Libraries.OptiDllPath": libraries,
    "Menu.OverlayMenu": "false",
    "Hotfix.CheckForUpdate": "false",
    "Log.LogToFile": "true",
    "Log.LogLevel": "2",
    "Log.LogFileName": log,
    "DlssNr.Enabled": String(neural),
    "DlssNr.AutoCapture": "false",
    "DlssNr.TransferStrength": String(settings.strength),
    "DlssNr.ColourStrength": String(settings.colour),
    "DlssNr.WorkingScale": String(settings.scale)
  };
}
// What the last launch did, in OptiScaler's own words.
function lastRun(file) {
  let stat;
  try { stat = fs.statSync(file); } catch { return null; }
  const text = readText(file);
  const failed = /(?:nvngx\S*dlssnr\.dll[^\r\n]*(?:missing|not found|would not load)|DLSS-NR[^\r\n]*(?:unavailable|not possible|failed)[^\r\n]*)/i.exec(text)?.[0];
  return {
    time: stat.mtimeMs,
    upscaler: /Creating (?:new )?(XeSS|DLSS)\b[^\r\n]*(?:upscaler|feature)/i.exec(text)?.[1].toLowerCase() || null,
    neural: /DLSS-NR (?:Vulkan: )?running/i.test(text) ? "on" : failed ? "failed" : "off",
    detail: failed ? failed.slice(0, 200) : null
  };
}

function createOptiScalerService({ root, packageDirectory, hosts, signature, notifyChanged = () => {} }) {
  let busy = false;
  const model = path.join(root, "model", MODEL), libraries = path.join(root, "libraries");
  const folder = gameId => path.join(root, "games", gameId);
  const stateFile = gameId => path.join(folder(gameId), "state.json");
  const state = gameId => { try { return JSON.parse(readText(stateFile(gameId))); } catch { return {}; } };
  const saveState = (gameId, value) => replaceFiles(folder(gameId), [{ relative: "state.json", bytes: Buffer.from(JSON.stringify(value, null, 2) + "\n") }]);
  function bundle() {
    const directory = packageDirectory();
    const manifest = JSON.parse(readText(path.join(directory, "component.json")));
    if (manifest.source !== SOURCE || !/^[a-f0-9]{40}$/.test(manifest.sourceCommit || "")) throw fail("packageMissing");
    for (const name of [DLL, FORWARDER, "libraries/libxess.dll"]) if (!manifest.files?.[name] || !isFile(path.join(directory, name))) throw fail("packageMissing");
    return { directory, manifest };
  }
  const packaged = () => { try { return bundle(); } catch { return null; } };
  function modelInfo() {
    if (!isFile(model)) return null;
    try { return JSON.parse(readText(model + ".json")); } catch { return { version: null }; }
  }
  // The configuration in use: beside the game while it is placed there, since OptiScaler saves its own changes to it.
  function configFile(gameId) {
    const target = hosts[gameId].kind === "proxy" && state(gameId).placed && hosts[gameId].directory();
    return target && isFile(path.join(target, CONFIG)) ? path.join(target, CONFIG) : path.join(folder(gameId), CONFIG);
  }
  function settings(gameId) {
    const saved = { ...DEFAULTS, ...(isFile(configFile(gameId)) ? options(readText(configFile(gameId))) : {}) };
    return state(gameId).enabled === true ? saved : { ...saved, upscaler: DEFAULTS.upscaler, neural: false };
  }
  function status(gameId, gpu) {
    const host = hosts[gameId];
    if (!host) return { available: false };
    const source = packaged(), held = modelInfo();
    const blocked = !source ? "packageMissing" : host.ready() ? null : host.reason;
    return {
      available: true, kind: host.kind, enabled: state(gameId).enabled === true, blocked, settings: settings(gameId),
      version: source?.manifest.version || null, build: source?.manifest.sourceCommit.slice(0, 12) || null,
      model: held ? { path: model, version: held.version } : null,
      // Why DLSS 5 cannot run, in the order a user can do something about it.
      neuralBlocked: gpu?.series < MODEL_SERIES ? "card" : gpu?.driver && Number(gpu.driver) < MODEL_DRIVER ? "driver" : held ? null : "model",
      lastRun: lastRun(path.join(folder(gameId), LOG)), folder: folder(gameId)
    };
  }
  const isModel = file => {
    if (!isFile(file) || !isFile(model)) return false;
    const a = fs.statSync(file, { bigint: true }), b = fs.statSync(model, { bigint: true });
    return a.ino === b.ino && a.dev === b.dev || a.size === b.size && fileHash(file) === fileHash(model);
  };
  // The model is 160 MB. A second name for the same file costs nothing where the disk allows one.
  function linkModel(directory) {
    const target = path.join(directory, MODEL);
    if (!isFile(model) || isModel(target)) return;
    fs.rmSync(target, { force: true });
    try { fs.linkSync(model, target); } catch { fs.copyFileSync(model, target); }
  }
  function copyChanged(plans) {
    for (const { from, to, digest } of plans) if (fileHash(to) !== digest) replaceFiles(path.dirname(to), [{ relative: path.basename(to), bytes: fs.readFileSync(from) }]);
  }
  // Brings the files of an enabled game up to the package and the current settings.
  function prepare(gameId, next = settings(gameId)) {
    const { directory, manifest } = bundle(), host = hosts[gameId], home = folder(gameId);
    const from = name => ({ from: path.join(directory, name), digest: manifest.files[name] });
    copyChanged([{ ...from("libraries/libxess.dll"), to: path.join(libraries, "libxess.dll") }]);
    const text = writeIni(readText(configFile(gameId)), configuration(next, { libraries, log: path.join(home, LOG) }));
    fs.mkdirSync(home, { recursive: true });
    if (host.kind === "loader") {
      copyChanged([{ ...from(DLL), to: path.join(home, DLL) }, { ...from(FORWARDER), to: path.join(home, FORWARDER) }]);
      replaceFiles(home, [{ relative: CONFIG, bytes: Buffer.from(text) }]);
      if (next.neural) linkModel(home);
      return path.join(home, DLL);
    }
    const target = host.directory(), record = state(gameId);
    // Name to the hashes QAQR wrote under it.
    const placed = record.placed?.directory === target ? { ...record.placed.files } : {};
    // A file that is not one QAQR wrote there belongs to something else, also when it took the place of ours.
    const held = {};
    for (const name of [PROXY, FORWARDER, MODEL]) {
      const file = path.join(target, name);
      if (!isFile(file)) continue;
      held[name] = name === MODEL && isModel(file) ? modelInfo().sha256 : fileHash(file);
      if (!placed[name]?.includes(held[name])) throw fail("foreignFile", { name, path: target });
    }
    if (isFile(path.join(target, CONFIG)) && !record.placed) throw fail("foreignFile", { name: CONFIG, path: target });
    if (record.placed && record.placed.directory !== target) unplace(gameId);
    const wanted = { [PROXY]: from(DLL), [FORWARDER]: from(FORWARDER) };
    // Recorded before anything is written, with what is there now, so an interrupted placement can still be taken back.
    const expect = (name, digest) => { placed[name] = [...new Set([digest, held[name]].filter(Boolean))]; };
    for (const [name, item] of Object.entries(wanted)) expect(name, item.digest);
    if (next.neural && isFile(model)) expect(MODEL, modelInfo().sha256);
    saveState(gameId, { ...record, placed: { directory: target, files: placed } });
    copyChanged(Object.entries(wanted).map(([name, item]) => ({ ...item, to: path.join(target, name) })));
    if (next.neural) linkModel(target);
    replaceFiles(target, [{ relative: CONFIG, bytes: Buffer.from(text) }]);
    return null;
  }
  // Takes back what was placed beside the game. The settings come home; a file changed since is not ours to delete.
  function unplace(gameId) {
    const record = state(gameId);
    if (!record.placed) return;
    const { directory, files } = record.placed;
    const config = path.join(directory, CONFIG);
    if (isFile(config)) {
      replaceFiles(folder(gameId), [{ relative: CONFIG, bytes: fs.readFileSync(config) }]);
      fs.rmSync(config);
    }
    for (const [name, digests] of Object.entries(files)) {
      const file = path.join(directory, name);
      if (isFile(file) && digests.includes(fileHash(file))) fs.rmSync(file);
    }
    delete record.placed;
    saveState(gameId, record);
  }
  async function locked(action) {
    if (busy) throw fail("busy");
    busy = true;
    try { return await action(); } finally { busy = false; notifyChanged(); }
  }
  function hostOf(gameId) {
    if (!hosts[gameId]) throw fail("unsupported");
    return hosts[gameId];
  }
  function release(gameId) {
    unplace(gameId);
    saveState(gameId, { ...state(gameId), enabled: false });
  }
  const setOptions = (gameId, change, gpu) => locked(async () => {
    const host = hostOf(gameId), next = { ...settings(gameId) };
    for (const [name, value] of Object.entries(change || {})) {
      const [low, high] = LIMITS[name] || [];
      if (name === "upscaler" ? !UPSCALERS.includes(value) : name === "neural" ? typeof value !== "boolean" : low === undefined || typeof value !== "number" || !(value >= low && value <= high)) throw fail("invalidValue");
      next[name] = value;
    }
    if (change.neural) {
      const blocked = status(gameId, gpu).neuralBlocked;
      if (blocked) throw fail(`neural.${blocked}`, { driver: MODEL_DRIVER });
    }
    const enabled = state(gameId).enabled === true, wanted = needed(next);
    if (wanted && !enabled && !host.ready()) throw fail(host.reason);
    // DLLs of a running game cannot be replaced, and it would not notice them either.
    if (enabled !== wanted || enabled && change.neural) await host.assertStopped();
    if (wanted && host.ready()) {
      prepare(gameId, next);
      if (!enabled) saveState(gameId, { ...state(gameId), enabled: true });
      return;
    }
    if (enabled && !wanted) release(gameId);
    const home = folder(gameId);
    replaceFiles(home, [{ relative: CONFIG, bytes: Buffer.from(writeIni(readText(configFile(gameId)), configuration(next, { libraries, log: path.join(home, LOG) }))) }]);
  });
  const importModel = file => locked(async () => {
    const checked = await inspectModel(file, signature ? { signature } : {});
    if (!checked.ok) throw fail(`model.${checked.reason}`);
    fs.mkdirSync(path.dirname(model), { recursive: true });
    const bytes = fs.readFileSync(file);
    replaceFiles(path.dirname(model), [{ relative: MODEL, bytes }, { relative: MODEL + ".json", bytes: Buffer.from(JSON.stringify({ version: checked.version, sha256: hash(bytes) }) + "\n") }]);
  });
  // Before a launch: the DLLs the loader takes along. A game that does not need OptiScaler gets none.
  function prepareLaunch(gameId) {
    if (!hosts[gameId] || state(gameId).enabled !== true) return [];
    if (!needed(settings(gameId))) { release(gameId); return []; }
    const dll = prepare(gameId);
    return dll ? [dll] : [];
  }
  return { status, setOptions, importModel, prepareLaunch, model };
}

module.exports = { createOptiScalerService, readIni, writeIni, lastRun };
