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
const { CATEGORIES, SEPARATOR, isCategoryFolder: isCategory } = require("../../../shared/arknights-library.mjs");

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

// The versions of every character, and for upkeep.cjs the folders above them with what lies in
// each. What lies beside an operator's parts, such as a cover, is listed with the versions.
function collector(library) {
  const characters = characterFolders(library);
  const listings = new Map(characters.map(entry => [entry.root, []])), containers = [];
  const roots = characters.map(({ name, root }) => ({ path: root, name, depth: depthOf(root) }));
  const open = new Map();
  for (const root of roots) {
    const container = { directory: root.path, name: root.name, level: 0, children: [] };
    containers.push(container);
    open.set(root, [container]);
  }
  function visit(root, level, kind, name) {
    const stack = open.get(root);
    stack.length = level;
    const parent = stack[level - 1];
    const entry = { name, isDirectory: () => kind === "D", isFile: () => kind === "F", isSymbolicLink: () => kind === "X" };
    parent.children.push(entry);
    if (level === 1 && kind === "F") listings.get(root.path).push(entry);
    if (kind !== "D" || name.startsWith(".")) return;
    const levels = stack.slice(1).map(container => container.folder);
    if (level === root.depth) { listings.get(root.path).push(new Version(parent.directory, levels, name)); return; }
    const container = { directory: path.join(parent.directory, name), folder: name, name: root.name, level, children: [] };
    containers.push(container);
    stack.push(container);
  }
  return { roots, visit, result: { characters, listings, containers } };
}
function walkTree(roots, visit) {
  for (const root of roots) (function descend(directory, level) {
    for (const entry of read(directory)) {
      visit(root, level, entry.isDirectory() ? "D" : entry.isFile() ? "F" : "X", entry.name);
      if (level < root.depth && shown(entry)) descend(path.join(directory, entry.name), level + 1);
    }
  })(root.path, 1);
}
async function inventory(library) {
  const { roots, visit, result } = collector(library);
  if (!(await native().scanTree(roots, visit))) walkTree(roots, visit);
  return result;
}
// The same where the caller cannot wait, such as a switch that is about to deploy.
function snapshot(library) {
  const { roots, visit, result } = collector(library);
  if (!native().scanTreeSync(roots, visit)) walkTree(roots, visit);
  return result;
}
// Every version in the library.
const allVersions = library => [...snapshot(library).listings.values()].flat().filter(entry => entry.isDirectory());
const native = () => require("../../characters/inventory.cjs");

// A Mod name below its character's folder. `name` may carry the prefix.
function folderPath(root, name) {
  const levels = name.replace(DISABLED, "").split(SEPARATOR);
  if (DISABLED.test(name)) levels.push(PREFIX + levels.pop());
  return path.join(root, ...levels);
}
function resolveMod(root, modName) {
  for (const enabled of [true, false]) {
    const modPath = folderPath(root, (enabled ? "" : PREFIX) + modName);
    if (fs.existsSync(modPath)) return { charPath: root, modPath, folderName: path.basename(modPath), enabled };
  }
  return null;
}
// The character and Mod name of a version's folder; null for any other place.
function identify(library, directory) {
  const levels = path.relative(library, directory).split(path.sep);
  if (!levels[0] || levels[0] === ".." || path.isAbsolute(levels[0])) return null;
  const own = levels[0] === operators;
  if (!own && !isCategory(levels[0])) return null;
  const characterName = own ? levels[1] : levels[0];
  const rest = levels.slice(own ? 2 : 1);
  if (rest.length !== (own ? CATEGORIES.operators.depth : byFolder.get(levels[0]).depth)) return null;
  const folder = rest.pop();
  return { characterName, modName: [...rest, folder.replace(DISABLED, "")].join(SEPARATOR), enabled: !DISABLED.test(folder) };
}
// What a version is called beside the others of its part, and the part it is of.
const versionLabel = modName => modName.split(SEPARATOR).at(-1);
const partLabel = modName => modName.split(SEPARATOR).slice(0, -1).join(" · ");
// Every version of the item a version belongs to.
function itemVersions(library, directory) {
  const levels = path.relative(library, directory).split(path.sep);
  return versions(path.join(library, ...levels.slice(0, 2)), levels.length - 2);
}
// The folder that holds all versions of the part a version is of.
const partFolder = directory => path.dirname(directory);

// A part or an item nothing is left of has no folder, nor has one that is no category. An operator's
// own folder and a category's stay.
function prune(library, directory) {
  for (let at = directory; ;) {
    const levels = path.relative(library, at).split(path.sep);
    if (!levels[0] || levels[0] === ".." || path.isAbsolute(levels[0]) || levels.length < (levels[0] === operators ? 3 : isCategory(levels[0]) ? 2 : 1)) return;
    try { fs.rmdirSync(at); } catch { return; }
    at = path.dirname(at);
  }
}

function state(library) {
  try { return JSON.parse(fs.readFileSync(path.join(library, MARKER), "utf8")); } catch { return null; }
}
const current = library => { const mark = state(library); return mark?.version === VERSION && !mark.state; };
// "filing" while an older library is being brought over; see migration.cjs.
function mark(library, state) {
  const file = path.join(library, MARKER);
  fs.writeFileSync(file + ".new", JSON.stringify({ version: VERSION, ...(state ? { state } : {}) }));
  fs.renameSync(file + ".new", file);
}

module.exports = { MARKER, VERSION, INCOMING, PENDING, PREFIX, DISABLED, SEPARATOR, operators, isCategory, operatorBase, characterRoot, depthOf,
  versions, characterFolders, inventory, snapshot, allVersions, folderPath, resolveMod, identify, itemVersions, versionLabel, partLabel, partFolder, prune, state, current, mark };
