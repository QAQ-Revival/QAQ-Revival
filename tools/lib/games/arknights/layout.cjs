"use strict";

// The Arknights library on disk: 干员/<operator>/<part>/<version>, and for everything else
// <category>/<item>[/<part>]/<version>. Only a version's folder can carry the DISABLED_ prefix,
// so several versions contributing different resources can be enabled together.
//
// The rest of the manager addresses a Mod by a character and a Mod name. Here the character is an
// operator or the folder of another category, and the Mod name is the path below it, its levels
// joined by a mark no folder may contain, so that it stays a single path segment to everyone else.
const fs = require("node:fs");
const path = require("node:path");
const { CATEGORIES, SEPARATOR, isCategoryFolder: isCategory } = require("../../shared/arknights-library.mjs");

const MARKER = ".qaqr-layout.json";
const VERSION = 2;
// Imports are unpacked here before they are filed; see filing.cjs.
const INCOMING = ".qaqr-incoming";
// Folders of the older layout wait here while they are filed; see migration.cjs.
const PENDING = ".qaqr-legacy";
const PREFIX = "DISABLED_";
const DISABLED = /^(?:DISABLED_|DISABLE_)/i;
const operators = CATEGORIES.operators.folder;
const byFolder = new Map(Object.values(CATEGORIES).map(category => [category.folder, category]));

const operatorBase = library => path.join(library, operators);
// The folder that stands for a character: an operator's own, or a category's.
const characterRoot = (library, name) => isCategory(name) ? path.join(library, name) : path.join(library, operators, name);
const depthOf = root => byFolder.get(path.basename(root))?.depth && path.basename(path.dirname(root)) !== operators
  ? byFolder.get(path.basename(root)).depth : CATEGORIES.operators.depth;

// One version, listed the way a directory entry is. `name` carries the prefix as the folder does.
class Version {
  constructor(directory, levels, folder) {
    this.path = path.join(directory, folder);
    this.enabled = !DISABLED.test(folder);
    this.modName = [...levels, folder.replace(DISABLED, "")].join(SEPARATOR);
    this.name = (this.enabled ? "" : PREFIX) + this.modName;
  }
  isDirectory() { return true; }
  isFile() { return false; }
  isSymbolicLink() { return false; }
}
const shown = entry => entry.isDirectory() && !entry.name.startsWith(".");
const read = directory => {
  try { return fs.readdirSync(directory, { withFileTypes: true }); }
  catch (error) { if (error.code === "ENOENT" || error.code === "ENOTDIR") return []; throw error; }
};

function versions(root, depth = depthOf(root)) {
  const found = [];
  (function visit(directory, levels) {
    for (const entry of read(directory)) {
      if (!shown(entry)) continue;
      if (levels.length + 1 === depth) found.push(new Version(directory, levels, entry.name));
      else visit(path.join(directory, entry.name), [...levels, entry.name]);
    }
  })(root, []);
  return found;
}

// Every folder a character stands for, as directory entries with the place of each.
function characterFolders(library) {
  const own = read(operatorBase(library)).filter(shown).map(entry => ({ name: entry.name, root: path.join(library, operators, entry.name) }));
  const rest = read(library).filter(entry => shown(entry) && isCategory(entry.name)).map(entry => ({ name: entry.name, root: path.join(library, entry.name) }));
  return [...own, ...rest].map(entry => ({ ...entry, isDirectory: () => true, isFile: () => false, isSymbolicLink: () => false }));
}

function state(library) {
  try { return JSON.parse(fs.readFileSync(path.join(library, MARKER), "utf8")); } catch { return null; }
}
const current = library => { const mark = state(library); return mark?.version === VERSION && !mark.state; };
module.exports = { current, characterFolders, versions };
