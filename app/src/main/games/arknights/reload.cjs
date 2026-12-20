"use strict";

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const files = require("./files.cjs");
const selection = require("./bundle-selection.cjs");
const i18n = require("../../../shared/i18n/core.cjs");

const modId = directory => crypto.createHash("sha256").update(directory).digest("hex").slice(0, 20);
const samePath = (a, b) => path.resolve(a).toLowerCase() === path.resolve(b).toLowerCase();

// Scope files tell the worker which ABs to revisit. It always takes their actual inputs
// from the complete, filtered deployment (including other Mods sharing the same AB).
function selectedSnapshot(source) {
  const keys = selection.getSelection(source);
  const report = files.DISABLED.test(path.basename(source)) ? null : files.assertLoadable(source, undefined, keys);
  const records = report ? [...report.resources, ...report.manifests] : [];
  const fingerprint = JSON.stringify([keys, ...records.map(file => [file.relative, file.size, file.mtimeMs, file.ctimeMs])]);
  return { fingerprint, report };
}
function patchScope(scope, index, destination, directory, affected) {
  const prefix = scope.id + "/";
  const previous = new Map();
  for (const bundle of index.bundles) for (const input of bundle.inputs || []) {
    if (input.startsWith(prefix)) previous.set(input.slice(prefix.length).toLowerCase(), bundle.logical);
  }
  if (!scope.projected) {
    for (const logical of previous.values()) affected.add(logical);
    return scope.source;
  }
  const added = new Map();
  const items = scope.report?.identities || [];
  for (const item of items) {
    const relative = path.relative(scope.source, item.path).split(path.sep).join("/");
    const live = previous.get(relative.toLowerCase());
    if (scope.delta && live && selection.logicalKey(live) === item.bundle) {
      previous.delete(relative.toLowerCase());
      continue;
    }
    if (!added.has(item.bundle)) added.set(item.bundle, { relative, target: item.target });
  }
  // Use the live index for removals, even if this was the last resource or an update
  // relocated the original AB. No unselected resource participates in the new scope.
  for (const logical of previous.values()) affected.add(logical);
  if (!added.size) return null;
  const deployed = path.join(destination, scope.id);
  if (added.has("") || items.every(item => added.has(item.bundle))) return deployed;
  // When another AB of the same collection stayed active, only the additions need scope
  // discovery. One representative file per AB lets the worker resolve moved assets.
  fs.mkdirSync(directory, { recursive: true });
  const resources = [];
  for (const [bundle, { relative, target }] of added) {
    const source = path.join(deployed, relative);
    files.assertNoLinks(source);
    const file = resources.length + path.extname(source);
    fs.copyFileSync(source, path.join(directory, file));
    resources.push({ file, target, bundle });
  }
  fs.writeFileSync(path.join(directory, files.RESOURCE_MANIFEST), JSON.stringify({ schemaVersion: 1, resources }));
  return directory;
}

// `mods` puts several Mods into one patch; that needs a worker with the
// multi-mod-reload-v1 capability. `synced` skips a deployment the caller just ran.
function createModReloader({ paths, resolveMod, characterIds, sync, runNative, runWorker }) {
  return async function reloadMod({ characterName, modName, mods, optional = false, synced = false }) {
    const targets = mods || [{ characterName, modName }];
    if (!targets.length) throw Error(i18n.t("arknights.errors.modMissing"));
    const p = paths();
    const running = await runNative(["--status"]);
    if (!running.running) {
      if (optional) return { success: true, autoReloaded: false };
      throw Error(i18n.t("arknights.errors.reloadNotRunning"));
    }
    const manifest = path.join(p.bundleRoot, "manifest.tsv");
    files.assertOutsideGame(p.bundleRoot, p.gamePath);
    if (!fs.existsSync(path.join(p.bundleRoot, ".qaqr-generated")) || !fs.existsSync(manifest)) throw Error(i18n.t("arknights.errors.reloadUnavailable"));
    let runtime;
    try { runtime = await runNative(["--runtime-status", "--manifest", manifest]); }
    catch { throw Error(i18n.t("arknights.errors.reloadUnavailable")); }
    if (runtime.protocol === 1) throw Error(i18n.t("arknights.errors.reloadUnsupported"));
    if (runtime.protocol !== 2 || !Number.isSafeInteger(runtime.pid) || runtime.pid < 1 || !samePath(runtime.manifest, manifest)) throw Error(i18n.t("arknights.errors.reloadUnavailable"));
    const reloadRoot = path.join(p.bundleRoot, "reloads");
    let indexDirectory = p.bundleRoot;
    if (runtime.lastPatch) {
      if (!files.inside(runtime.lastPatch, reloadRoot) || path.basename(runtime.lastPatch) !== "manifest.tsv") throw Error(i18n.t("arknights.errors.invalidManifest"));
      indexDirectory = path.dirname(runtime.lastPatch);
    }
    files.assertNoLinks(indexDirectory);
    const index = JSON.parse(fs.readFileSync(path.join(indexDirectory, "bundle-index.json"), "utf8"));
    if (index.schemaVersion !== 1 || !Array.isArray(index.bundles) || index.bundles.length > 4096) throw Error(i18n.t("arknights.errors.reloadUnavailable"));
    const scopes = targets.map(target => {
      const source = resolveMod(target.characterName, target.modName);
      const delta = synced && target.delta === true;
      const projected = delta || files.DISABLED.test(path.basename(source)) || selection.getSelection(source) !== null;
      return { source, id: modId(path.join(path.dirname(source), path.basename(source).replace(files.DISABLED, ""))),
        projected, delta, ...(projected ? selectedSnapshot(source) : files.sourceSnapshot(source)), characterIds: characterIds(target.characterName) };
    });
    // A Mod the launch left out stays out of patches to bundles it shares, unless it is the one reloaded.
    const skippedMods = (Array.isArray(index.skippedMods) ? index.skippedMods : []).filter(item => !scopes.some(scope => scope.id === item?.mod));
    const excludeMods = skippedMods.map(item => item.mod).filter(id => typeof id === "string");
    if (!synced) sync({ changedModPath: scopes.length === 1 ? scopes[0].source : "" });
    const output = path.join(reloadRoot, crypto.randomUUID());
    const temporary = output + ".scope";
    files.assertOutsideGame(output, p.gamePath);
    files.assertOutsideGame(temporary, p.gamePath);
    let sent = false;
    try {
      const affected = new Set(), sources = [], bindings = [];
      for (const item of scopes) {
        const source = patchScope(item, index, p.destination, path.join(temporary, item.id), affected);
        if (source) { sources.push(source); bindings.push(item.managed || null); }
      }
      if (!sources.length) {
        if (!affected.size) return { success: true, autoReloaded: false, bundleCount: 0 };
        // A removal-only patch needs a scope directory but no new inputs.
        fs.mkdirSync(temporary, { recursive: true });
        sources.push(temporary);
      }
      const affectedBundles = [...affected];
      const scope = sources.length === 1 ? { scopeSource: sources[0] } : { scopeSources: sources };
      // Preserve positional alignment, including Mods whose bindings are entirely on disk.
      if (bindings.some(Boolean)) scope.scopeBindings = bindings;
      const built = await runWorker({ action: "build-bundles", source: p.destination, gamePath: p.gamePath, output, ...scope, affectedBundles, ...(excludeMods.length ? { excludeMods } : {}), characterIds: [...new Set(scopes.flatMap(item => item.characterIds))] });
      files.checkWorkerBindings(scope.scopeBindings, built);
      if (scopes.some(item => (item.projected ? selectedSnapshot(item.source).fingerprint : files.fingerprint(item.source)) !== item.fingerprint) || !samePath(paths().bundleRoot, p.bundleRoot) || paths().gamePath !== p.gamePath || paths().library !== p.library) throw Error(i18n.t("arknights.errors.changed"));
      const touched = new Set([...built.bundles, ...built.removedBundles].map(bundle => bundle.logical.toLowerCase()));
      const next = { schemaVersion: 1, bundles: [...index.bundles.filter(bundle => !touched.has(bundle.logical.toLowerCase())), ...built.bundles], skippedMods };
      fs.writeFileSync(path.join(output, "bundle-index.json"), JSON.stringify(next));
      const patch = path.join(output, "manifest.tsv");
      let accepted;
      sent = true;
      try { accepted = await runNative(["--reload", "--manifest", patch, "--pid", String(runtime.pid)]); }
      catch (error) {
        // A lost reply is recoverable: the live runtime identifies its last
        // accepted immutable patch, including the corresponding resource index.
        const check = await runNative(["--runtime-status", "--manifest", manifest]).catch(() => null);
        if (check?.pid !== runtime.pid || !check.lastPatch || !samePath(check.lastPatch, patch)) throw error;
        accepted = check;
      }
      if (accepted.protocol !== 2 || accepted.pid !== runtime.pid || !accepted.lastPatch || !samePath(accepted.lastPatch, patch)) throw Error(i18n.t("arknights.errors.reloadUnavailable"));
      return { success: true, autoReloaded: true, bundleCount: touched.size, refreshRequired: true };
    } catch (error) {
      if (sent) error.patchSent = true;
      throw error;
    } finally {
      if (fs.existsSync(temporary)) {
        try {
          files.assertNoLinks(temporary);
          fs.rmSync(temporary, { recursive: true, force: true });
        } catch { /* A locked scope can be dropped with reloads on launch. Never undo an accepted patch. */ }
      }
      // Once sent, a patch may be live even if its reply was lost. Keep its
      // immutable files until the next launch prepares a fresh bundle tree.
      if (!sent && fs.existsSync(output)) {
        files.assertNoLinks(output);
        if (!files.inside(output, reloadRoot) || samePath(output, reloadRoot)) throw Error(i18n.t("arknights.errors.invalidPath"));
        fs.rmSync(output, { recursive: true, force: true });
      }
    }
  };
}

module.exports = { createModReloader, modId };
