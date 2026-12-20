"use strict";

// The scan already knows the files in each Mod. Select logical scripts from
// that inventory, never follow a path from a manifest to another directory.
const fs = require("node:fs");
const path = require("node:path");
const { readScript } = require("../mods/ini-files.cjs");
const { parseConfig } = require("./references.cjs");
const key = file => path.resolve(file).toLowerCase();
const logical = file => key(file).replace(/\.(vkini|efvk)$/, ".ini");
const manifestName = "ef-vulkan.mod";
const isManifest = file => path.basename(file).toLowerCase() === manifestName;
const isConfig = file => /\.(ini|vkini|efvk|efpart)$/i.test(file) || isManifest(file);
// Same manifest vocabulary as EFMR's script/compiler/entries.cpp. Unsupported
// requirements reject the entire package, keeping the legacy scripts together.
const supported = new Set((
  "base-textures glow cutout translucent-draws rain material-state active-material discard skeleton spatial-identity " +
  "identity-config identity-only identity-components wide-identity identity-query identity-confirmed weighted-bones " +
  "quantized-shape-keys pose-status pose-dependencies pose-pass bind-correction shape-keys sparse-shape-keys " +
  "proportions proportion-controls menu menu-actions menu-input menu-state menu-palette menu-visuals screen-opener " +
  "entry-parts camera-fade follow-scale"
).split(" "));

function nativeEntries(manifest, text, files) {
  const entries = [], seen = new Set(), requires = new Set(), shared = new Set();
  const dir = path.dirname(manifest);
  let version = false;
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.split(";", 1)[0].trim();
    if (!line) continue;
    const match = /^(\w+)\s*=\s*(.+)$/.exec(line);
    if (!match) return null;
    const field = match[1].toLowerCase(), value = match[2].trim();
    if (field === "version" && !version && value === "1") version = true;
    else if (field === "requires" && !requires.size) {
      for (const feature of value.toLowerCase().split(/\s*,\s*/)) {
        if (!supported.has(feature) || requires.has(feature)) return null;
        requires.add(feature);
      }
    } else {
      const [name, section, variable] = field === "proportion_read" ? value.split(/\s*,\s*/) : [value];
      if (!name || /^[\\/]|:/.test(name)) return null;
      const target = key(path.resolve(dir, name.replaceAll("\\", path.sep)));
      if (field === "entry" && !target.endsWith(".ini")) return null;
      const member = files.get(field === "entry" ? target.slice(0, -4) + ".efvk" : target);
      if (member?.owner !== manifest) return null;
      if (field === "proportion_read") {
        if (!/\.(vkini|ini)$/.test(target) || !variable || !/^(present$|commandlist|customshader)/i.test(section)) return null;
        shared.add(logical(target));
        continue;
      }
      if (seen.has(target)) return null;
      seen.add(target);
      if (field === "entry") entries.push({ file: member.path, parts: [] });
      else if (field === "part" && entries.length && target.endsWith(".efpart")) entries.at(-1).parts.push(member.path);
      else return null;
    }
  }
  if (!version || !requires.has("base-textures") || !entries.length || (shared.size && !requires.has("proportion-controls"))) return null;
  if (entries.some(entry => shared.has(logical(entry.file)) || (entry.parts.length && !requires.has("entry-parts")))) return null;
  return entries;
}

async function scriptsFor(mod, listed) {
  const files = new Map(), selected = new Map(), native = mod.loader === "efmr";
  let backend = mod.backend;
  const configs = listed.filter(item => isConfig(item.path));
  let uncertain = false;
  for (const item of configs) {
    if (item.disabled) continue;
    files.set(key(item.path), item);
    if (/\.ini$/i.test(item.path)) selected.set(logical(item.path), { file: item.path, parts: [] });
  }
  for (const [id, item] of files) {
    if (!id.endsWith(".vkini")) continue;
    if (mod.loader === "efmi" && backend === undefined) backend = await mod.readBackend?.() ?? null;
    if (native || backend === "vulkan") {
      files.delete(logical(id));
      selected.set(logical(id), { file: item.path, parts: [] });
    } else if (mod.loader === "efmi" && backend !== "dx11") {
      // The runtime determines whether the Vulkan variant wins. Neither
      // alternative can prove an ordinary sampled use without that evidence.
      selected.delete(logical(id));
      uncertain = true;
    }
  }

  async function read(file) {
    const bytes = await fs.promises.readFile(file);
    const text = bytes.toString(bytes[0] === 255 && bytes[1] === 254 ? "utf16le" : "utf8");
    if (text.includes("\uFFFD") || text.includes("\0")) throw Error("encoding");
    return text.replace(/^\uFEFF/gm, "");
  }
  if (native) for (const item of files.values()) {
    if (!isManifest(item.path)) continue;
    try {
      const entries = nativeEntries(item.path, await read(item.path), files);
      if (!entries) continue;
      const assembled = [];
      for (const entry of entries) {
        const chunks = new Map();
        for (const file of [entry.file, ...entry.parts]) {
          const text = await read(file);
          if (!text.replace(/;.*$/gm, "").trim() || (file !== entry.file && /^\s*namespace\s*=/im.test(text))) throw Error("invalid member");
          chunks.set(file, text);
        }
        // Parts continue the preceding section, including its namespace and
        // its directory. They never form independent resource scopes.
        const text = readScript(entry, file => chunks.get(file));
        if (!/^\s*\[.+\]/m.test(text)) throw Error("empty entry");
        assembled.push({ ...entry, text });
      }
      for (const entry of assembled) selected.set(logical(entry.file), entry);
    } catch { uncertain = true; }
  }

  const parsed = [];
  for (const entry of selected.values()) {
    try {
      const config = parseConfig(entry.text ?? await read(entry.file), entry.file, { native });
      if (!config.disabled) parsed.push(config);
    } catch { uncertain = true; }
  }
  return { parsed, hasConfig: configs.length > 0, uncertain };
}

module.exports = { scriptsFor };
