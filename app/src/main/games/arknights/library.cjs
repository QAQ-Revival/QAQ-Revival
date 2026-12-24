"use strict";

// The Arknights library, in the form characters/library.cjs asks every library in. It is the exception to the common
// rule that the folders decide the tabs; why is said there. Here a character is an operator or the folder of a category,
// and a Mod is a version of a part: its name is the path below the character (layout.cjs).
const path = require("node:path");
const layout = require("./layout.cjs");
const service = () => require("./service.cjs");

module.exports = {
  foldersDecide: false,
  modsBelowItem: false,
  assertUsable: modsPath => { service().validateLibrary(modsPath); },
  // An older library is brought over first (migration.cjs).
  ready: () => service().ready(),
  mods: layout.versions,
  modPath: layout.folderPath,
  findMod: layout.resolveMod,
  finder: modsPath => name => layout.characterRoot(modsPath, name),
  newRoot: layout.characterRoot,
  renamedRoot: (modsPath, _root, name) => path.join(layout.operatorBase(modsPath), name),
  // The roster also names the older folders for what is no operator. Those have categories now.
  skipsDefault: (_modsPath, name) => name === "UI" || layout.isCategory(name),
  inventory: layout.inventory,
  // The same where the caller cannot wait.
  snapshot: layout.snapshot,
  // A package is unpacked beside the library first. What it holds decides where it is filed (filing.cjs).
  incomingRoot: (modsPath, name) => path.join(modsPath, layout.INCOMING, name),
  modLabel: layout.versionLabel,
  // The part or item a Mod was the last of goes with it.
  modRemoved: (modsPath, modPath) => layout.prune(modsPath, path.dirname(modPath)),
  partCounts: async (modsPath, listings) => require("./part-counts.cjs").roster(modsPath, listings, await service().operatorCatalogue())
};
