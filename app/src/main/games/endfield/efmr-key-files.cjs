"use strict";

// Offline approximation of script/compiler/{recursive,entries,loader}.cpp. Only the runtime can tell
// whether the complete package compiled, including its non-key commands and expressions.
const fs = require("node:fs");
const path = require("node:path");

function read(file) {
  try {
    return fs.readFileSync(file, "utf8").replace(/^\uFEFF/gm, "");
  } catch {
    return "";
  }
}

// A part continues the last section of its entry. Keep the file that declared each section.
function readScript(text, parts = []) {
  const sections = [];
  let current = null, namespace = null;
  for (const chunk of [{ text }, ...parts]) {
    for (const raw of chunk.text.split(/\r?\n/)) {
      const line = raw.split(";", 1)[0].trim().toLowerCase();
      if (!line) continue;
      const header = /^\[(.+)\]$/.exec(line);
      if (header) {
        current = { name: header[1].trim(), lines: [] };
        if (chunk.file) current.file = chunk.file;
        sections.push(current);
        continue;
      }
      const equals = line.indexOf("=");
      if (equals < 1) continue;
      const key = line.slice(0, equals).trim(), value = line.slice(equals + 1).trim();
      if (current) current.lines.push([key, value]);
      else if (key === "namespace") namespace = value;
      else if (key === "condition" && /^(?:0+(?:\.0+)?|false|dx12|sli|stereo_active|stereo_available)$/.test(value))
        return { sections, namespace, disabled: true };
    }
  }
  return { sections, namespace };
}

const capabilities = new Set((
  "base-textures glow cutout translucent-draws rain material-state active-material discard skeleton spatial-identity " +
  "identity-config identity-only identity-components wide-identity identity-query identity-confirmed weighted-bones " +
  "quantized-shape-keys pose-status pose-dependencies pose-pass bind-correction shape-keys sparse-shape-keys " +
  "proportions proportion-controls menu menu-actions menu-input menu-state menu-palette menu-visuals screen-opener " +
  "entry-parts camera-fade follow-scale"
).split(" "));

const id = file => file.toLowerCase();
const relative = (root, file) => path.relative(root, file).split(path.sep).join("\\");
const sibling = (file, ext) => file.slice(0, -path.extname(file).length) + ext;

function child(directory, name) {
  if (!name || /^[\\/]|:/.test(name)) return null;
  const file = path.resolve(directory, name.replaceAll("\\", path.sep));
  return id(file).startsWith(id(directory) + path.sep) ? file : null;
}

// Resolve only files discovered in this package. Never publish a partial set of replacements.
function packageEntries(root, manifest, files) {
  const entries = [], seen = new Set(), required = new Set(), shared = new Set();
  let version = false;
  for (const raw of read(manifest).split(/\r?\n/)) {
    const line = raw.split(";", 1)[0].trim();
    if (!line) continue;
    const match = /^(\w+)\s*=\s*(.+)$/.exec(line);
    if (!match) return [];
    const field = match[1].toLowerCase(), value = match[2].trim();
    if (field === "version" && !version && value === "1") version = true;
    else if (field === "requires" && !required.has("base-textures")) {
      for (const feature of value.toLowerCase().split(/\s*,\s*/)) {
        if (!capabilities.has(feature) || required.has(feature)) return [];
        required.add(feature);
      }
    } else {
      const args = field === "proportion_read" ? value.split(/\s*,\s*/) : [value];
      const target = child(path.dirname(manifest), args[0]);
      if (!target) return [];
      const key = id(target);
      const source = files.get(field === "entry" ? sibling(key, ".efvk") : key);
      if (!source || source.owner !== manifest) return [];
      if (field === "proportion_read") {
        if (!/\.(ini|vkini)$/.test(key) || args.length < 3 || !/^(present$|commandlist|customshader)/i.test(args[1])) return [];
        shared.add(sibling(key, ".ini"));
        continue;
      }
      if (seen.has(key)) return [];
      seen.add(key);
      if (field === "entry" && key.endsWith(".ini")) entries.push({ file: source.file, parts: [], logical: key });
      else if (field === "part" && entries.length && key.endsWith(".efpart")) entries.at(-1).parts.push(source.file);
      else return [];
    }
  }
  if (!version || !required.has("base-textures") || (shared.size && !required.has("proportion-controls"))) return [];
  for (const entry of entries) {
    if (shared.has(entry.logical) || (entry.parts.length && !required.has("entry-parts"))) return [];
    const parts = entry.parts.map(file => ({ file: relative(root, file), text: read(file) }));
    if (parts.some(part => !part.text.replace(/;.*$/gm, "").trim() || /^\s*namespace\s*=/im.test(part.text))) return [];
    const text = read(entry.file);
    if (!text.replace(/;.*$/gm, "").trim()) return [];
    entry.parsed = readScript(text, parts);
    if (entry.parsed.disabled) continue;
    if (!entry.parsed.sections.length) return [];
    for (const section of entry.parsed.sections) {
      if (!section.name.startsWith("nativemenu")) continue;
      if (!required.has("menu")) return [];
      if (section.lines.some(([name]) => name === "active_shortcut") && !required.has("menu-input")) return [];
    }
  }
  return entries;
}

function *keyFiles(root) {
  root = path.resolve(root);
  const main = readScript(read(path.join(root, "d3dx.ini")));
  const patterns = main.sections.filter(section => section.name === "include").flatMap(section => section.lines)
    .filter(([field, value]) => field === "exclude_recursive" && value)
    .map(([, glob]) => glob);
  const skip = name => /^(disabled|\.)/i.test(name) || patterns.some(pattern => path.matchesGlob(id(name), pattern));
  const scripts = new Map(), visited = [], loaded = new Set();
  function scan(directory, native) {
    if (!directory || visited.some(parent => id(directory) === parent || id(directory).startsWith(parent + path.sep))) return;
    visited.push(id(directory));
    const files = new Map(), manifests = [];
    function walk(folder, owner = null) {
      let entries;
      try {
        entries = fs.readdirSync(folder, { withFileTypes: true });
      } catch {
        return;
      }
      const manifest = native && entries.find(entry => entry.isFile() && id(entry.name) === "ef-vulkan.mod" && !skip(entry.name));
      if (manifest) {
        owner = path.join(folder, manifest.name);
        manifests.push(owner);
      }
      for (const entry of entries) {
        if (!entry.isFile()) continue;
        const ext = id(path.extname(entry.name));
        if (ext !== ".ini" && ext !== ".vkini" && !(native && (ext === ".efpart" || ext === ".efvk"))) continue;
        if (skip(entry.name) || (ext === ".efvk" && skip(sibling(entry.name, ".ini")))) continue;
        const file = path.join(folder, entry.name);
        files.set(id(file), { file, owner });
      }
      for (const entry of entries) if (entry.isDirectory() && !skip(entry.name)) walk(path.join(folder, entry.name), owner);
    }
    walk(directory);
    for (const key of files.keys()) {
      if (key.endsWith(".vkini")) files.delete(sibling(key, ".ini"));
    }
    for (const manifest of manifests) {
      for (const entry of packageEntries(root, manifest, files)) {
        files.delete(sibling(entry.logical, ".vkini"));
        files.set(entry.logical, entry);
      }
    }
    for (const [key, entry] of files) {
      if (/\.(ini|vkini)$/.test(key) && !scripts.has(key)) scripts.set(key, entry);
    }
  }

  // Explicit includes can name files excluded from a recursive scan. Keep them under the EFMR root,
  // and resolve a logical name through the already selected package before looking for a legacy file.
  function existing(file) {
    if (!file) return null;
    try {
      const actual = fs.realpathSync.native(file);
      return child(root, path.relative(root, actual)) ? file : null;
    } catch {
      return null;
    }
  }
  const includes = parsed => parsed.sections.filter(section => section.name.startsWith("include")).flatMap(section => section.lines);
  const configured = includes(main).filter(([key]) => key === "include_recursive").map(([, value]) => value);
  for (const name of configured.length ? configured : ["Mods"]) scan(existing(child(root, name)), true);
  scan(existing(path.join(root, "Core", "EFMI")), false);

  function *visit({ file, parsed }, depth) {
    if (depth > 48 || loaded.has(id(file))) return;
    loaded.add(id(file));
    const native = !!parsed;
    parsed ||= readScript(read(file));
    if (parsed.disabled) return;
    for (const [key, value] of includes(parsed)) {
      if (!value || /^[\\/]|:/.test(value)) continue;
      const target = path.resolve(path.dirname(file), value.replaceAll("\\", path.sep));
      if (!id(target).startsWith(id(root) + path.sep)) continue;
      if (key === "include_recursive" && depth >= 0) scan(existing(target), true);
      if (key !== "include" || !/\.(ini|vkini)$/i.test(target)) continue;
      const logical = sibling(id(target), ".ini");
      const selected = scripts.get(logical);
      if (selected?.parsed) yield* visit(selected, depth + 1);
      else {
        const legacy = existing(sibling(target, ".vkini")) || existing(target);
        if (legacy) yield* visit({ file: legacy }, depth + 1);
      }
    }
    if (depth >= 0) yield { file: relative(root, file), parsed, native };
  }
  yield* visit({ file: path.join(root, "d3dx.ini"), parsed: main }, -1);
  for (const entry of scripts.values()) yield* visit(entry, 0);
}

module.exports = { readScript, keyFiles };
