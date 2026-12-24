"use strict";

// An import can target a primary loader that isn't running. Resolve its own
// root before choosing names, checking conflicts, or creating staging folders.
const fs = require("node:fs");
const path = require("node:path");
const i18n = require("../../shared/i18n/core.cjs");
const { getGameLoader, currentPrimaryLoader } = require("../games/definitions.cjs");
const settings = require("../games/settings.cjs");
const loaders = require("../mods/loaders.cjs");
const { isSameResolvedPath } = require("../system/paths.cjs");
const directories = require("../characters/directories.cjs");
const hidden = require("../characters/hidden.cjs");

function unavailable() { throw Error(i18n.t("backend.games.launch.loaderUnavailable")); }
function resolve(gameId, loader = "") {
  if (loader == null) loader = "";
  if (typeof loader !== "string") unavailable();
  const current = currentPrimaryLoader(settings.getGameById(gameId) || { id: gameId });
  const definition = loader ? getGameLoader(gameId, loader) : null;
  if (loader && !definition) unavailable();
  const other = !!loader && loader !== current?.id;
  const companion = other && !definition.primary;
  if (companion && !loaders.describe(gameId).some(item => item.id === loader)) unavailable();
  const root = other ? loaders.loaderModsRoot(gameId, definition) : settings.getModsPath(gameId);
  if (other && (!root || isSameResolvedPath(root, settings.getModsPath(gameId)))) throw Error(i18n.t("backend.imports.batch.modsDirectoryUnresolved"));
  return { gameId, loader, id: loader || current?.id || "", root, other, companion, definition };
}

function character(target, name) {
  if (!target.other) return directories.resolveCanonicalCharacterInstallTarget(name, target.gameId);
  const { characterName } = directories.resolveCanonicalCharacterInstallTarget(name, target.gameId, { ensure: false });
  hidden.assertCharacterVisible(characterName, target.gameId);
  return { characterName, characterPath: loaders.itemFolder(target.gameId, target.root, characterName) };
}

function reject(target, file) {
  throw Error(path.basename(file) + " · " + i18n.t("backend.imports.batch.loaderRejected", { loader: target.definition.label }));
}

// The adoption service is a mutating operation. For grouped imports inspect
// every member first, using EFF's own parser and marker conventions.
function checkMembers(target, members) {
  if (!target.companion) return;
  for (const file of members) {
    if (target.id !== "eff" || !fs.lstatSync(file).isDirectory()) reject(target, file);
    const { parseModIni, findMods } = require("../games/endfield/eff.cjs");
    const { file: marker, disabledSuffixes } = target.definition.modState;
    const manifest = [marker, "DISABLED_" + marker, ...disabledSuffixes.map(suffix => marker + suffix)]
      .map(name => path.join(file, name)).find(name => fs.lstatSync(name, { throwIfNoEntry: false })?.isFile());
    const accepted = manifest ? parseModIni(fs.readFileSync(manifest, "utf8")).format !== null
      : findMods(file).some(mod => mod.format !== null);
    if (!accepted) reject(target, file);
  }
}
module.exports = { resolve, character, checkMembers, reject };
