"use strict";

const fs = require("node:fs");
const path = require("node:path");

// Splitting a collection into separate Mods can leave out an INI that declares `namespace = X`
// (in a parent folder, or in a sibling folder that is not imported) while the sub-Mods refer to
// `$\X\...` or `CommandList\X\...`. Namespaces are global to the loader, so one installed copy
// keeps every reference valid wherever it sits; a copy inside each sub-Mod would declare X again
// as soon as two of them are enabled. The loader skips names starting with DISABLED, and so does this.

function skipped(name) {
  return name.startsWith(".") || /^disabled/i.test(name);
}
function inside(file, dir) {
  const relative = path.relative(dir, file);
  return !relative || (!relative.startsWith("..") && !path.isAbsolute(relative));
}
function listInis(dir, files = []) {
  let entries;
  try {
    entries = fs.readdirSync(dir, { withFileTypes: true });
  } catch {
    return files;
  }
  for (const entry of entries) {
    if (skipped(entry.name) || entry.isSymbolicLink()) continue;
    const file = path.join(dir, entry.name);
    if (entry.isDirectory()) listInis(file, files);
    else if (entry.isFile() && /\.ini$/i.test(entry.name)) files.push(file);
  }
  return files;
}
function codeLines(text) {
  return text.split(/\r?\n/).map(line => line.trim()).filter(line => line && !line.startsWith(";"));
}
// The loader reads `namespace` only before the first section.
function declaredNamespace(text) {
  for (const line of codeLines(text)) {
    if (line.startsWith("[")) return "";
    const match = /^namespace\s*=\s*(.+)$/i.exec(line);
    if (match) return match[1].trim();
  }
  return "";
}
// `$\A\B\x` names x in namespace A\B, so the part after the namespace must be a single name.
function refersTo(text, namespace) {
  const needle = "\\" + namespace.toLowerCase() + "\\";
  return codeLines(text).some(line => {
    const lower = line.toLowerCase();
    for (let at = lower.indexOf(needle); at >= 0; at = lower.indexOf(needle, at + 1)) {
      const name = /^[^\s=!<>&|+\-*/%(),]*/.exec(lower.slice(at + needle.length))[0];
      if (name && !name.includes("\\")) return true;
    }
    return false;
  });
}
// Files the INI loads by a path relative to its own folder.
function referencedFiles(ini, text) {
  const files = [];
  for (const line of codeLines(text)) {
    const match = /^filename\s*=\s*(.+)$/i.exec(line);
    if (!match) continue;
    const file = path.resolve(path.dirname(ini), match[1].trim().replace(/^"(.*)"$/, "$1"));
    try {
      if (fs.statSync(file).isFile()) files.push(file);
    } catch { /* The loader reports a missing resource itself. */ }
  }
  return files;
}
/**
 * Find the namespace INIs under `root` that lie outside every Mod folder in `modDirs` and that
 * those Mods (or the found INIs themselves) refer to.
 * Returns `files`: paths relative to `root` (the INIs and the files they load from inside `root`),
 * and `users`: indexes into `modDirs` of the Mods that refer to them directly.
 */
function findSharedNamespaceFiles(root, modDirs) {
  root = path.resolve(root);
  const dirs = modDirs.map(dir => path.resolve(dir));
  const owned = file => dirs.some(dir => inside(file, dir));
  const texts = new Map();
  const read = file => {
    if (!texts.has(file)) {
      try {
        texts.set(file, fs.readFileSync(file, "utf8"));
      } catch {
        texts.set(file, "");
      }
    }
    return texts.get(file);
  };
  const providers = listInis(root).filter(file => !owned(file)).map(file => ({ file, namespace: declaredNamespace(read(file)) })).filter(provider => provider.namespace);
  if (!providers.length) return { files: [], users: [] };
  const needed = [];
  const collect = text => {
    let used = false;
    for (const provider of providers) {
      if (!refersTo(text, provider.namespace)) continue;
      used = true;
      if (!needed.includes(provider)) needed.push(provider);
    }
    return used;
  };
  const users = [];
  dirs.forEach((dir, index) => {
    let used = false;
    for (const file of listInis(dir)) used = collect(read(file)) || used;
    if (used) users.push(index);
  });
  // A shared INI may in turn use another shared namespace.
  for (let index = 0; index < needed.length; index++) collect(read(needed[index].file));
  const files = new Set();
  for (const { file } of needed) {
    files.add(file);
    for (const asset of referencedFiles(file, read(file))) {
      if (inside(asset, root) && !owned(asset)) files.add(asset);
    }
  }
  return { files: [...files].map(file => path.relative(root, file)).sort(), users };
}
module.exports = { findSharedNamespaceFiles };
