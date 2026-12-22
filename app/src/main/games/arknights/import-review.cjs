"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { randomUUID } = require("node:crypto");
const store = require("../../mods/store.cjs");
const layout = require("./layout.cjs");
const filing = require("./filing.cjs");
const files = require("./files.cjs");
const { selectionKey, looseBinding } = require("./resource-groups.cjs");

// Only the new disabled copy created by filing.file may be discarded.
// Recheck both the folder identity and its contents after a user decision.
function discard(version, paths, fingerprint) {
  const dir = version.path, owner = store.owner(dir);
  if (layout.identify(paths.library, dir)?.enabled !== false ||
      store.get(owner, filing.FOLDER) !== filing.identity(dir) ||
      store.get(owner, filing.PART) !== version.key || files.fingerprint(dir) !== fingerprint) return false;
  files.assertNoLinks(dir);
  const stage = path.join(paths.root, "skipped-import-" + randomUUID());
  files.assertOutsideGame(stage, paths.gamePath);
  files.renameDirectory(dir, stage);
  try {
    store.transaction(() => {
      for (const table of ["preferences","archive"]) store.sql("DELETE FROM " + table + " WHERE owner=?").run(owner);
    });
  } catch (error) {
    files.renameDirectory(stage, dir);
    throw error;
  }
  fs.rmSync(stage, { recursive: true, force: true });
  layout.prune(paths.library, path.dirname(dir));
  return true;
}

function input(dir, bundle) {
  const inspected = files.inspect(dir);
  if (inspected.bundles.length || inspected.collisions.length || !inspected.identities.length) return null;
  const bindings = [];
  for (const row of inspected.identities) {
    const binding = row.bundle ? row : looseBinding(row.target);
    if (!binding || binding.bundle.toLowerCase() !== bundle.toLowerCase()) return null;
    bindings.push({ file: path.relative(dir, row.path).split(path.sep).join("/"), target: binding.target });
  }
  return { source: dir, bindings };
}

async function review(version, paths, ask, confirm) {
  const dir = version.path, key = selectionKey(version.key);
  if (!key || version.enabled || version.raw) return null;
  const [bundle, kind = bundle.startsWith("avg/characters/") ? "story" : "bundle"] = key.split("::");
  const incoming = input(dir, bundle);
  if (!incoming) return null;
  const folder = path.dirname(dir);
  const peers = [];
  for (const entry of fs.readdirSync(folder, { withFileTypes: true })) {
    if (!entry.isDirectory() || entry.name.startsWith(".")) continue;
    const peer = path.join(folder, entry.name);
    if (peer === dir || store.get(store.owner(peer), filing.PART) !== key) continue;
    const data = input(peer, bundle);
    if (data) peers.push(data);
  }
  peers.sort((a,b) => Number(files.DISABLED.test(path.basename(a.source))) - Number(files.DISABLED.test(path.basename(b.source))));
  const fingerprint = files.fingerprint(dir);
  const result = await ask({ action: "review-import", versions: [incoming, ...peers], bundle, kind, gamePath: paths.gamePath });
  if (result.status !== "identical" && result.status !== "similar") return null;
  const match = peers[result.index];
  if (!match && !result.origin) return null;
  const describe = directory => {
    const { characterName, modName } = layout.identify(paths.library, directory);
    return { characterName, modName, title: layout.versionLabel(modName) };
  };
  const item = describe(dir), prior = match && describe(match.source);
  if (result.status === "similar") {
    const keep = await confirm({ key, versions: prior ? [prior, item] : [item],
      title: item.characterName + " · " + layout.partLabel(item.modName),
      initial: prior ? [0,1] : [1,0] }, result.sizes);
    if (keep) return null;
  }
  if (match && !fs.existsSync(match.source)) return null;
  return discard(version, paths, fingerprint) ?
    { status: result.status, modName: item.modName, existing: prior?.modName || result.origin } : null;
}

module.exports = { review, discard };
