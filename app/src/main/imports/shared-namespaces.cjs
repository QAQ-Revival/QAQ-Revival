"use strict";

const fs = require("node:fs");
const path = require("node:path");
const i18n = require("../../shared/i18n/core.cjs");
const { readScript, selectScripts } = require("../mods/ini-files.cjs");
const id = file => path.resolve(file).toLowerCase();
const sibling = (file, ext) => file.slice(0, -path.extname(file).length) + ext;
const skipped = name => name.startsWith(".") || /^disabled/i.test(name);
const manifestName = "ef-vulkan.mod";
const isScriptEntry = name => /\.(?:ini|vkini)$/i.test(name) || name.toLowerCase() === manifestName;

function inside(file, dir) {
  const relative = path.relative(dir, file);
  return relative !== ".." && !relative.startsWith(".." + path.sep) && !path.isAbsolute(relative);
}
function codeLines(text) {
  return text.split(/\r?\n/).map(line => line.split(";", 1)[0].trim()).filter(Boolean);
}
function declaredNamespace(lines) {
  for (const line of lines) {
    if (line.startsWith("[")) break;
    const match = /^namespace\s*=\s*(.+)$/i.exec(line);
    if (match) return match[1].trim().toLowerCase();
  }
  return "";
}
function references(lines) {
  const result = new Set();
  for (const line of lines) {
    if (/^(?:filename|include|include_recursive|namespace)\s*=/i.test(line)) continue;
    for (const match of line.matchAll(/(?:^|[^\w\\])(?:\$|CommandList|CustomShader|Resource|Preset|TextureOverride|ShaderOverride|ShaderRegex)\\([^\s=!<>&|+*/%(),;\[\]]+)/gi)) {
      const part = match[1], end = part.lastIndexOf("\\");
      if (end > 0 && end < part.length - 1) result.add(part.slice(0, end).toLowerCase());
    }
  }
  return result;
}

// Index only real, enabled paths. A dependency may point up a directory, but
// neither an absolute path nor a link can bring outside files into the copy.
function inventory(root) {
  const files = new Map(), packages = new Map(), legacy = [];
  function walk(dir, owner) {
    const entries = fs.readdirSync(dir, { withFileTypes: true });
    const manifest = entries.find(e => e.isFile() && e.name.toLowerCase() === manifestName);
    if (manifest) {
      owner = path.join(dir, manifest.name);
      packages.set(owner, []);
    }
    for (const entry of entries) {
      if (skipped(entry.name) || entry.isSymbolicLink()) continue;
      const file = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(file, owner);
      else if (entry.isFile()) {
        files.set(id(file), file);
        if (/\.(ini|vkini)$/i.test(file)) legacy.push(file);
        if (owner && /\.(efvk|efpart|ini|vkini)$/i.test(file)) packages.get(owner).push(file);
      }
    }
  }
  if (!fs.lstatSync(root).isSymbolicLink()) walk(root, null);
  return { files, packages, legacy };
}
function relativeFile(dir, value) {
  const name = value.trim().replace(/^"(.*)"$/, "$1");
  if (!name || /^[\\/]|:/.test(name)) return null;
  return path.resolve(dir, name.replaceAll("\\", path.sep));
}

// A manifest is indivisible. Keep every declared entry, in-order parts and
// shared proportion script, but never pick up stray native files by extension.
function nativePackage(manifest, members, read) {
  const folder = path.dirname(manifest), shared = [], seen = new Set();
  const available = new Map(members.map(file => [id(file), file]));
  const requires = new Set();
  let version = false;
  for (const line of codeLines(read(manifest))) {
    const match = /^(\w+)\s*=\s*(.+)$/.exec(line);
    if (!match) return null;
    const field = match[1].toLowerCase(), value = match[2].trim();
    if (field === "version" && !version && value === "1") version = true;
    else if (field === "requires" && !requires.size) {
      for (const feature of value.toLowerCase().split(/\s*,\s*/)) requires.add(feature);
    } else if (field === "entry" || field === "part" || field === "proportion_read") {
      const target = relativeFile(folder, field === "proportion_read" ? value.split(",")[0] : value);
      if (!target || !inside(target, folder)) return null;
      if (field === "proportion_read") {
        if (!/\.(ini|vkini)$/i.test(target) || !available.has(id(target))) return null;
        shared.push(available.get(id(target)));
      } else {
        if (seen.has(id(target))) return null;
        seen.add(id(target));
        if (field === "part" && (!/\.efpart$/i.test(target) || !available.has(id(target)) ||
            !read(available.get(id(target))).trim() || /^\s*namespace\s*=/im.test(read(available.get(id(target)))))) return null;
      }
    } else return null;
  }
  if (!version || !requires.has("base-textures") || (shared.length && !requires.has("proportion-controls"))) return null;
  const entries = selectScripts([manifest, ...members]).filter(entry => /\.efvk$/i.test(entry.file));
  if (!entries.length || entries.some(entry => !read(entry.file).trim() || entry.parts.length && !requires.has("entry-parts"))) return null;
  return { manifest, entries, shared };
}

function scriptsFor(root, loader, read) {
  const { files, packages, legacy } = inventory(root);
  const scripts = new Map(), replaced = new Set();
  const native = !loader || loader === "efmr";
  if (native) for (const [manifest, members] of packages) {
    const group = nativePackage(manifest, members, read);
    if (!group) continue;
    for (const entry of group.entries) {
      entry.group = group;
      scripts.set(id(entry.file), entry);
      replaced.add(id(entry.logical));
    }
  }
  for (const file of legacy) {
    if (!native && loader !== "efmi" && /\.vkini$/i.test(file)) continue;
    const logical = id(sibling(file, ".ini"));
    if (native && (replaced.has(logical) || /\.ini$/i.test(file) && files.has(sibling(logical, ".vkini")))) continue;
    // EFMI can switch between DX11 and the Vulkan bridge. Preserve both
    // legacy variants of a referenced controller on that loader.
    scripts.set(id(file), { file, logical: file, parts: [] });
  }
  return { files, scripts };
}

// A manifest outside a selected subfolder can still own its scripts.
// Splitting that package would strand its native entry or duplicate a part.
function assertSeparateEntry(root, dir, loader) {
  if (loader !== "efmr" || !root || !dir || !inside(dir, root) || id(root) === id(dir)) return;
  const member = path.resolve(dir);
  if (fs.existsSync(path.join(member, manifestName))) return;
  for (let folder = path.dirname(member); inside(folder, root); folder = path.dirname(folder)) {
    const manifest = path.join(folder, manifestName);
    if (fs.lstatSync(manifest, { throwIfNoEntry: false })?.isFile()) {
      for (const line of codeLines(fs.readFileSync(manifest, "utf8"))) {
        const match = /^(entry|part|proportion_read)\s*=\s*(.+)$/i.exec(line);
        if (!match) continue;
        const file = relativeFile(folder, match[1].toLowerCase() === "proportion_read" ? match[2].split(",")[0] : match[2]);
        if (file && inside(file, member)) throw Error("ef-vulkan.mod · " + path.basename(member) + " → " +
          i18n.t("characters.import.singleMod"));
      }
      break;
    }
    if (id(folder) === id(root)) break;
  }
}

function findSharedNamespaceFiles(root, modDirs, { loader = "" } = {}) {
  root = path.resolve(root);
  const dirs = modDirs.map(dir => path.resolve(dir));
  if (loader === "eff" || dirs.some(dir => id(dir) === id(root))) return { files: [], users: [] };
  const texts = new Map();
  const read = file => {
    if (!texts.has(file)) {
      const raw = fs.readFileSync(file);
      texts.set(file, raw.toString(raw[0] === 0xff && raw[1] === 0xfe ? "utf16le" : "utf8").replace(/^\uFEFF/, ""));
    }
    return texts.get(file);
  };
  const { files, scripts } = scriptsFor(root, loader, read);
  const owners = new Map(), providers = new Map(), local = new Set();
  for (const entry of scripts.values()) {
    const index = dirs.findIndex(dir => inside(entry.file, dir));
    entry.lines = codeLines(readScript(entry, read));
    const namespace = declaredNamespace(entry.lines);
    if (index >= 0) {
      owners.set(entry, index);
      if (namespace) local.add(namespace);
    } else if (namespace) {
      if (!providers.has(namespace)) providers.set(namespace, []);
      providers.get(namespace).push(entry);
    }
  }
  const wanted = new Set(), users = new Set(), included = new Set();
  const logical = new Map();
  for (const entry of scripts.values()) {
    const key = id(sibling(entry.logical, ".ini"));
    if (!logical.has(key)) logical.set(key, []);
    logical.get(key).push(entry);
  }
  function collect(lines, user) {
    for (const name of references(lines)) {
      if (local.has(name) || !providers.has(name)) continue;
      if (user !== undefined) users.add(user);
      for (const entry of providers.get(name)) wanted.add(entry);
    }
  }
  function asset(base, value, field = "") {
    const target = relativeFile(base, value);
    if (!target || !inside(target, root)) return;
    if (field === "include_recursive") {
      for (const entry of scripts.values()) if (inside(entry.file, target)) wanted.add(entry);
      return;
    }
    if (field === "include" && /\.(?:vkini|ini)$/i.test(target)) {
      for (const entry of logical.get(id(sibling(target, ".ini"))) || []) wanted.add(entry);
      return;
    }
    const file = files.get(id(target));
    if (!file || included.has(file) || dirs.some(dir => inside(file, dir))) return;
    const script = scripts.get(id(file));
    if (script) { wanted.add(script); return; }
    included.add(file);
    if (/\.(?:hlsl|hlsli|fx|fxh)$/i.test(file)) {
      for (const match of read(file).matchAll(/^\s*#\s*include\s+"([^"]+)"/gim)) asset(path.dirname(file), match[1]);
    }
  }
  for (const [entry, index] of owners) collect(entry.lines, index);
  // Set iteration also visits the dependencies added by each controller.
  for (const entry of wanted) {
    if (owners.has(entry)) continue;
    included.add(entry.file);
    if (entry.group) {
      included.add(entry.group.manifest);
      for (const other of entry.group.entries) wanted.add(other);
      for (const part of entry.parts) included.add(part);
      for (const shared of entry.group.shared) asset(path.dirname(shared), path.basename(shared));
    }
    collect(entry.lines);
    // .efpart inherits the entry's resource directory, not its own.
    for (const line of entry.lines) {
      const match = /^(filename|include|include_recursive|vs|hs|ds|gs|ps|cs)\s*=\s*(.+)$/i.exec(line);
      if (match) asset(path.dirname(entry.file), match[2], match[1].toLowerCase());
    }
  }
  return { files: [...included].map(file => path.relative(root, file)).sort(), users: [...users].sort((a,b) => a-b) };
}
module.exports = { findSharedNamespaceFiles, isScriptEntry, assertSeparateEntry };
