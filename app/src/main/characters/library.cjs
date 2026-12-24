"use strict";

// How a game's Mods folder is read and written. There is one rule: tabs, kinds, items and Mods, and the folders on
// disk decide what they are (shelves.cjs).
//
// ARKNIGHTS IS THE ONE EXCEPTION, on purpose; do not bring it under the rule. Its tabs and sections are worked out
// from the game files a Mod replaces, by the same rules as in AMR, its app for phones. One portrait is shown by many
// stories and belongs to each of them, and an operator's Mods are told apart by part: no folder can say that. Its
// folders only keep the files and never decide what a page shows (games/arknights/layout.cjs, placement.cjs).
//
// All that differs about its folders is behind games/arknights/library.cjs, which answers the questions `shelved`
// answers here. Code that works with a library asks libraryOf(gameId) and never which game it is.
const fs = require("node:fs");
const path = require("node:path");
const shelves = require("./shelves.cjs");
const arknights = require("../games/arknights/library.cjs");

async function mapBatches(rows, visit) {
  const result = [];
  for (let i = 0; i < rows.length; i += 32) {
    result.push(...await Promise.all(rows.slice(i, i + 32).map(visit)));
    if (i + 32 < rows.length) await new Promise(resolve => setImmediate(resolve));
  }
  return result;
}
const shelved = {
  // The folders decide the tabs: they can be sorted, tidied, and items moved between them.
  foldersDecide: true,
  // Whether Mods lie right below the folder of an item, so that its own time tells when they changed.
  modsBelowItem: true,
  assertUsable() {},
  // The Mods of an item, as directory entries that also know their `path` and `modName`.
  mods: root => fs.readdirSync(root, { withFileTypes: true }).filter(entry => entry.isDirectory())
    .map(entry => Object.assign(entry, { path: path.join(root, entry.name), modName: entry.name.replace(/^DISABLED_/i, "") })),
  // The folder of a Mod by its name, which may carry the DISABLED_ prefix, and the one there is, switched on or off.
  modPath: (root, name) => path.join(root, name),
  findMod(root, name) {
    for (const enabled of [true, false]) {
      const folderName = (enabled ? "" : "DISABLED_") + name, modPath = path.join(root, folderName);
      if (fs.existsSync(modPath)) return { charPath: root, modPath, folderName, enabled };
    }
    return null;
  },
  finder: shelves.finder,
  newRoot: shelves.newRoot,
  renamedRoot: (_modsPath, root, name) => path.join(path.dirname(root), name),
  // In a sorted library the names of tabs in the game's roster are no items.
  skipsDefault: (modsPath, name) => shelves.isShelved(modsPath) && shelves.isLoose(name),
  // Every item with what lies in it. Large libraries are read by the native reader, off the main thread.
  async inventory(modsPath) {
    const { isLegacyCharacterContainerName } = require("./organization.cjs");
    const characters = shelves.items(modsPath).filter(entry => !isLegacyCharacterContainerName(entry.name));
    const native = await require("./inventory.cjs").scanFolders(characters.map(entry => entry.root));
    if (native) return { characters, listings: native };
    const listings = new Map();
    await mapBatches(characters, async ({ root }) => {
      listings.set(root, await fs.promises.readdir(root, { withFileTypes: true }).catch(() => []));
    });
    return { characters, listings };
  },
  overview: shelves.overview
};
const libraryOf = gameId => gameId === "arknights" ? arknights : shelved;
module.exports = { libraryOf, mapBatches };
