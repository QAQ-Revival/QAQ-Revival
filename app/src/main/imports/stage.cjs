"use strict";

const fs = require("node:fs");
const path = require("node:path");
const store = require("../mods/store.cjs");
const { isPathInsideDirectory } = require("../system/paths.cjs");
const { sidecar } = require("../persist/migration.cjs");
const i18n = require("../../shared/i18n/core.cjs");

// Keep extraction on the destination volume, one level above the Mods library.
// Only publish a completed package. Never clean up a path supplied by the caller.
function create(mods) {
  fs.mkdirSync(path.dirname(mods), { recursive: true });
  const root = fs.mkdtempSync(path.join(path.dirname(mods), ".qaqr-import-"));
  const payload = path.join(root, "package");
  return { payload, close: () => fs.rmSync(root, { recursive: true, force: true }) };
}
function checkDestination(target) {
  const name = path.basename(target).replace(/^DISABLED_/i, "");
  if ([name, "DISABLED_" + name].some(n => fs.existsSync(path.join(path.dirname(target), n)))) {
    throw Error(i18n.t("backend.ipc.mods.targetNameExists", { newName: name }));
  }
}
function publish(payload, destination, { gameId, characterName, loader = "" } = {}) {
  const target = loader ? require("./target.cjs").resolve(gameId, loader) : null;
  if (target && (!target.root || !isPathInsideDirectory(destination, target.root))) {
    throw Error(i18n.t("backend.imports.batch.modsDirectoryUnresolved"));
  }
  checkDestination(destination);
  const st = fs.lstatSync(payload);
  if (st.isSymbolicLink()) throw Error("Linked Mod package");
  const files = [];
  if (st.isDirectory()) {
    function scan(dir) {
      for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
        const file = path.join(dir, e.name);
        if (e.isSymbolicLink()) throw Error("Linked Mod resource: " + e.name);
        if (e.isDirectory()) scan(file);
        else if (sidecar.test(e.name) && !/\.bak$/i.test(e.name)) files.push(file);
      }
    }
    scan(payload);
    // An explicitly selected primary is already routed to its real folder.
    // The parked service would strip DISABLED_ and choose another name.
    if (gameId && characterName && (!target || target.companion)) {
      const name = path.basename(destination);
      const adopted = require("../mods/loaders.cjs").adoptImported(gameId, characterName, payload, name, loader);
      if (adopted) return {
        modMode: adopted.loader.id,
        framework: adopted.loader.id,
        modName: adopted.name,
        targetPath: adopted.path
      };
    }
  }
  if (target?.companion) require("./target.cjs").reject(target, payload);
  if (files.length) {
    const owner = store.owner(destination);
    store.transaction(() => {
      for (const file of files) {
        const rel = path.relative(payload, file).replaceAll("\\", "/");
        const bytes = fs.readFileSync(file);
        if (/\.qaqm-persistbak$/i.test(file) && !fs.existsSync(file.replace(/\.qaqm-persistbak$/i, ""))) {
          throw Error(i18n.t("backend.persistManager.missingSource", { file: rel }));
        }
        const hash = store.archive(owner, rel, bytes);
        if (!store.loadBytes(hash).equals(bytes)) throw Error("Backup verification failed");
        if (rel === ".qaqr-preview.json" && !store.get(owner, "selection")) {
          const state = JSON.parse(bytes);
          if (state.version === 1 && typeof state.image === "string") store.set(owner, "selection", state.image);
        }
      }
    });
    // These are private staging copies. Neither the source nor an installed
    // script is ever replaced with the contents of a backup.
    for (const file of files) fs.unlinkSync(file);
  }
  fs.mkdirSync(path.dirname(destination), { recursive: true });
  const publishFolder = gameId === "arknights" && st.isDirectory() ?
    require("../games/arknights/files.cjs").renameDirectory : fs.renameSync;
  const rule = gameId === "arknights" && st.isDirectory() && require("./arknights-labels.cjs").importRule(payload, destination);
  if (rule) {
    const field = require("../mods/arknights-import-labels.cjs").FIELD;
    const owner = store.owner(destination);
    store.transaction(() => {
      if (store.get(owner, field) == null) store.set(owner, field, JSON.stringify(rule));
      publishFolder(payload, destination);
    });
  } else publishFolder(payload, destination);
  if (target?.other) return {
    modMode: loader, framework: loader, modName: path.basename(destination).replace(/^DISABLED_/i, ""), targetPath: destination
  };
}
async function copyPackage(source, target, mods, options) {
  const stage = create(mods);
  try {
    await fs.promises.cp(source, stage.payload, { recursive: true, verbatimSymlinks: true });
    return publish(stage.payload, target, options);
  } finally { stage.close(); }
}
module.exports = { create, checkDestination, publish, copyPackage };
