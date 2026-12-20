"use strict";

// Texture memory of a game's Mods: walks each Mod once, reads file headers only, and estimates what the
// referenced textures take on the GPU once loaded. Nothing here writes.
const fs = require("node:fs");
const path = require("node:path");
const formats = require("./formats.cjs");
const references = require("./references.cjs");
const { scriptsFor } = require("./entries.cjs");

const MiB = 1024 * 1024;
const PREVIEW = /^(preview|cover|thumb|thumbnail|icon|screenshot)/i;
const LARGE_EDGE = 8192;
const ROLE_LIMIT = 4096;
const UNCOMPRESSED_BYTES = 4 * MiB;
const MIN_MIP_EDGE = 64;

// Lists every file below a Mod with one directory read per folder. Folders starting with "." are skipped;
// those starting with "DISABLED" are kept but marked, since loaders skip them.
async function listFiles(root) {
  const files = [];
  const walk = async (dir, disabled, owner) => {
    let entries;
    try {
      entries = await fs.promises.readdir(dir, { withFileTypes: true });
    } catch {
      return;
    }
    const manifest = entries.find(entry => entry.isFile() && entry.name.toLowerCase() === "ef-vulkan.mod");
    if (manifest) owner = path.join(dir, manifest.name);
    for (const entry of entries) {
      if (entry.name.startsWith(".")) continue;
      const full = path.join(dir, entry.name);
      const off = disabled || /^disabled/i.test(entry.name);
      if (entry.isDirectory()) await walk(full, off, owner);
      else if (entry.isFile()) files.push({ path: full, disabled: off, owner });
    }
  };
  await walk(root, false);
  return files;
}

// Runs `task` over `items` with at most `limit` in flight.
async function eachLimited(items, limit, task) {
  let next = 0;
  const worker = async () => {
    while (next < items.length) {
      const index = next++;
      await task(items[index], index);
    }
  };
  await Promise.all(Array.from({ length: Math.min(limit, items.length) }, worker));
}

const roleOf = name => {
  const base = name.toLowerCase();
  if (/normal|(^|[_\-. ])n(rm)?([_\-. ]|$)/.test(base)) return "normal";
  if (/lightmap|material|(^|[_\-. ])(m|lm|orm|rma|spec|metal|rough|ao)([_\-. ]|$)/.test(base)) return "material";
  return "color";
};

// The three kinds of change the user can switch off. All are on unless switched off.
const STEPS = ["compress", "downscale", "mips"];
const normalizeSteps = steps => Object.fromEntries(STEPS.map(step => [step, steps?.[step] !== false]));
// One key per combination of steps, e.g. "101" for compress and mips without downscale.
const stepsKey = steps => STEPS.map(step => (normalizeSteps(steps)[step] ? "1" : "0")).join("");
const STEP_KEYS = Array.from({ length: 8 }, (_, bits) => STEPS.map((_, index) => ((bits >> (2 - index)) & 1 ? "1" : "0")).join(""));
const stepsOf = key => Object.fromEntries(STEPS.map((step, index) => [step, key[index] === "1"]));

// What the conversion should produce with the chosen steps, or why there is nothing to do.
function planTexture(info, role, steps) {
  const { compress, downscale: shrink, mips: addMips } = normalizeSteps(steps);
  if (info.kind !== "dds") return { reason: "notDds" };
  if (info.cube || info.arraySize > 1 || info.depth > 1) return { reason: "layered" };
  const format = formats.formatInfo(info.format);
  if (format.kind !== "color" && format.kind !== "bc") return { reason: "precision" };
  let target = info.format;
  if (compress && format.kind === "color" && format.channels >= 3) target = format.srgb ? "BC7_UNORM_SRGB" : "BC7_UNORM";
  else if (compress && format.kind === "color" && format.channels === 2) target = "BC5_UNORM";
  else if (compress && format.kind === "color" && format.channels === 1 && info.format === "R8_UNORM") target = "BC4_UNORM";
  const longEdge = Math.max(info.width, info.height);
  const downscale = shrink && (longEdge >= LARGE_EDGE || (role !== "color" && longEdge >= ROLE_LIMIT));
  const width = downscale ? Math.max(1, info.width >> 1) : info.width;
  const height = downscale ? Math.max(1, info.height >> 1) : info.height;
  const compressed = formats.formatInfo(target).block;
  if (compressed && (width % 4 || height % 4)) {
    if (format.kind === "bc") return { reason: "blockSize" };
    target = info.format;
  }
  const mips = addMips && info.mips <= 1 && Math.max(width, height) >= MIN_MIP_EDGE ? formats.fullChain(width, height) : Math.min(info.mips, formats.fullChain(width, height));
  if (target === info.format && width === info.width && height === info.height && mips === info.mips) return { reason: "nothingToDo" };
  return { format: target, width, height, mips };
}

// The plan of a scanned texture with the chosen steps: { plan, saving, reason }. Only marked textures get one, and
// only those every configuration uses as a plain texture; `saving` is signed, since a mip chain costs about a third.
function planFor(texture, steps) {
  if (!texture.flags?.length) return { plan: null, saving: 0, reason: texture.reason || "nothingToDo" };
  const plan = planTexture(texture, texture.role, steps);
  if (plan.reason) return { plan: null, saving: 0, reason: plan.reason };
  const saving = texture.vram - formats.textureBytes(plan);
  return texture.blocked ? { plan: null, saving, reason: texture.blocked } : { plan, saving, reason: null };
}

// The scanned textures a run may convert, each with its plan worked out again here for the given steps.
// Anything the caller sends besides paths and steps is ignored.
function selectForRun(byPath, paths, steps) {
  const items = [];
  for (const file of new Set(Array.isArray(paths) ? paths : [])) {
    const texture = byPath.get(file);
    const { plan } = texture ? planFor(texture, steps) : {};
    if (plan) items.push({ path: texture.path, size: texture.size, mtimeMs: texture.mtimeMs, plan });
  }
  return items;
}

// Marks a texture worth a look and estimates what converting it would free.
function assess(info, role) {
  const flags = [];
  const longEdge = Math.max(info.width, info.height);
  const format = info.kind === "dds" ? formats.formatInfo(info.format) : null;
  if (longEdge >= LARGE_EDGE) flags.push("huge");
  if (info.kind === "dds" && info.mips <= 1 && longEdge >= MIN_MIP_EDGE) flags.push("noMips");
  if ((info.kind !== "dds" || format?.kind !== "bc") && info.vram >= UNCOMPRESSED_BYTES) flags.push("uncompressed");
  if (role !== "color" && longEdge >= ROLE_LIMIT && longEdge < LARGE_EDGE) flags.push("oversized");
  return flags;
}

// Estimated bytes once loaded. Images other than DDS are decoded to 4 bytes per pixel with no mip chain.
function estimate(info) {
  if (info.kind === "dds") return formats.textureBytes(info);
  return info.width * info.height * 4;
}

// mods: [{ loader, loaderLabel, character, name, dir, enabled }] for every Mod of the game, whatever the scope.
// Configuration files of every Mod are read so a texture shared with a Mod that is off is still judged by all uses.
async function scanLibrary({ mods, scope = "enabled", concurrency = 16, now = Date.now }) {
  const started = now();
  const inScope = mod => scope === "all" || mod.enabled;
  const configs = new Map(), images = [];
  let configCount = 0;
  const loaders = new Set(mods.filter(inScope).map(mod => mod.loader));
  await eachLimited(mods, Math.min(concurrency, 8), async mod => {
    if (!loaders.has(mod.loader)) return;
    const files = await listFiles(mod.dir);
    const { parsed, hasConfig, uncertain } = await scriptsFor(mod, files);
    if (!configs.has(mod.loader)) configs.set(mod.loader, []);
    for (const config of parsed) {
      config.active = inScope(mod);
      config.enabled = mod.enabled;
      config.uncertain ||= uncertain;
      configs.get(mod.loader).push(config);
    }
    configCount += parsed.length;
    if (!inScope(mod)) return;
    for (const file of files) if (formats.kindOf(file.path)) images.push({ ...file, mod, hasConfig, uncertain });
  });
  // Equal namespaces in different loaders never share a resource graph.
  const verdicts = new Map();
  for (const [id, group] of configs) verdicts.set(id, references.judgeTextures(group));
  const textures = [], problems = { unreadable: 0, malformed: 0, unsupported: 0 };
  await eachLimited(images, concurrency, async image => {
    let stat, info;
    try {
      stat = await fs.promises.stat(image.path);
      info = await formats.readHeader(image.path, stat.size);
    } catch {
      problems.unreadable += 1;
      return;
    }
    if (info.error && !info.width) {
      if (info.error === "malformed" || info.error === "notDds") problems.malformed += 1;
      else problems.unsupported += 1;
      return;
    }
    const verdict = verdicts.get(image.mod.loader).get(path.resolve(image.path).toLowerCase());
    const name = path.basename(image.path);
    // A Mod without any configuration is counted whole, its preview pictures aside.
    const counted = !image.disabled && (verdict ? verdict.active : !image.hasConfig && !PREVIEW.test(name));
    const role = roleOf(path.basename(name, path.extname(name)));
    const vram = info.error ? 0 : estimate(info);
    const entry = {
      path: image.path,
      relative: path.relative(image.mod.dir, image.path),
      loader: image.mod.loader,
      loaderLabel: image.mod.loaderLabel,
      character: image.mod.character,
      mod: image.mod.name,
      modEnabled: image.mod.enabled,
      kind: info.kind,
      width: info.width,
      height: info.height,
      mips: info.mips || 1,
      format: info.format || (info.kind === "dds" ? null : "RGBA8"),
      cube: !!info.cube,
      arraySize: info.arraySize || 1,
      depth: info.depth || 1,
      size: stat.size,
      mtimeMs: stat.mtimeMs,
      counted,
      role,
      vram,
      flags: [],
      saving: 0,
      plan: null,
      reason: null
    };
    if (info.error) {
      entry.reason = info.error;
      problems[info.error === "truncated" ? "malformed" : "unsupported"] += 1;
    } else {
      entry.flags = assess({ ...info, vram }, role);
      entry.blocked = image.uncertain ? "uncertain" : !counted || !verdict ? "unreferenced" : verdict.eligible ? null : verdict.reason;
      // Every combination of steps, so the page can follow its switches without another scan.
      if (entry.flags.length) entry.plans = Object.fromEntries(STEP_KEYS.map(key => [key, planFor(entry, stepsOf(key))]));
      Object.assign(entry, planFor(entry));
    }
    textures.push(entry);
  });
  textures.sort((a, b) => b.vram - a.vram || a.path.localeCompare(b.path));
  return { ...summarize(textures, problems), scope, durationMs: now() - started, configCount };
}

function summarize(textures, problems) {
  const totals = { files: textures.length, counted: 0, vram: 0, disk: 0, uncounted: 0, uncountedDisk: 0, flagged: 0, saving: 0, optimizable: 0 };
  const byCharacter = new Map(), byMod = new Map();
  for (const texture of textures) {
    totals.disk += texture.size;
    if (texture.counted) {
      totals.counted += 1;
      totals.vram += texture.vram;
      const character = byCharacter.get(texture.character) || { character: texture.character, vram: 0, files: 0 };
      character.vram += texture.vram;
      character.files += 1;
      byCharacter.set(texture.character, character);
      const modKey = `${texture.loader}\u0000${texture.character}\u0000${texture.mod}`;
      const mod = byMod.get(modKey) || { loader: texture.loader, loaderLabel: texture.loaderLabel, character: texture.character, mod: texture.mod, vram: 0, files: 0 };
      mod.vram += texture.vram;
      mod.files += 1;
      byMod.set(modKey, mod);
    } else {
      totals.uncounted += 1;
      totals.uncountedDisk += texture.size;
    }
    if (texture.flags.length) totals.flagged += 1;
    if (texture.plan) {
      totals.optimizable += 1;
      totals.saving += texture.saving;
    }
  }
  const ranked = map => [...map.values()].sort((a, b) => b.vram - a.vram);
  return { totals, problems, byCharacter: ranked(byCharacter), byMod: ranked(byMod), textures };
}

module.exports = { scanLibrary, planTexture, planFor, selectForRun, normalizeSteps, stepsKey, STEPS, assess, estimate, roleOf, listFiles, summarize, LARGE_EDGE, ROLE_LIMIT, UNCOMPRESSED_BYTES };
