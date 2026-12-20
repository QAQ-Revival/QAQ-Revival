"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { randomUUID } = require("node:crypto");
const store = require("../../mods/store.cjs");
const files = require("./files.cjs");
const split = require("./split.cjs");
const { t } = require("../../../shared/i18n/core.cjs");

// Only freshly imported, disabled items from a catch-all folder may be
// redirected. An explicit character choice always takes precedence.
function relocate(source, destination, library) {
  if (!destination || path.dirname(source) === destination) return source;
  if (path.dirname(destination) !== library || !files.DISABLED.test(path.basename(source))) throw Error(t("arknights.errors.invalidPath"));
  files.assertNoLinks(destination);
  fs.mkdirSync(destination, { recursive: true });
  const name = split.cleanName(path.basename(source));
  for (let i = 1; i <= 1000; i++) {
    const title = i === 1 ? name : name + " (" + i + ")";
    const target = path.join(destination, "DISABLED_" + title);
    if (fs.existsSync(target) || fs.existsSync(path.join(destination, title)) || split.occupied(store.database(), store.owner(target))) continue;
    let moved = false;
    try {
      store.transaction(() => {
        store.move(source, target);
        files.renameDirectory(source, target);
        moved = true;
      });
      return target;
    } catch (error) {
      if (moved) files.renameDirectory(target, source);
      throw error;
    }
  }
  throw Error(t("arknights.errors.tooLarge"));
}

// Run the normal analyzer and exporter against the same PC baseline. Keep
// the original AB outside Mods and retain the Mod's identity and metadata.
async function convert(source, { root, gamePath, characterIds, runWorker }) {
  const input = files.inspect(source);
  if (!input.bundles.length) return;
  if (!files.DISABLED.test(path.basename(source)) || input.bundles.length !== 1 || input.manifests.length || input.identities.length)
    throw Error(t("arknights.errors.splitUnbound"));
  if (!gamePath || !fs.existsSync(gamePath)) throw Error(t("arknights.preview.errors.noGame"));
  const raw = input.bundles[0];
  const fingerprint = files.fingerprint(source);
  const request = { source, gamePath, characterIds };
  const analysis = await runWorker(request);
  const plans = analysis.plans.filter(plan => plan.matched && plan.bundle && plan.comparison !== "identical");
  if (analysis.kind !== "bundle" || !plans.length || !analysis.baselineFingerprint ||
      new Set(plans.map(plan => plan.bundle)).size !== 1) throw Error(t("arknights.errors.autoMatch"));
  const selectedIds = plans.map(plan => plan.id);
  const id = randomUUID();
  const stage = path.join(root, "conversion-" + id);
  const original = path.join(root, "OriginalBundles", id, raw.name);
  files.assertOutsideGame(stage, gamePath);
  files.assertOutsideGame(original, gamePath);
  if (files.inside(original, source) || fs.existsSync(stage)) throw Error(t("arknights.errors.invalidPath"));
  try {
    const result = await runWorker({ ...request, output: stage, selectedIds });
    if (result.written !== plans.length || result.baselineFingerprint !== analysis.baselineFingerprint ||
        JSON.stringify(result.plans) !== JSON.stringify(analysis.plans) || files.fingerprint(source) !== fingerprint)
      throw Error(t("arknights.errors.changed"));
    const inspected = files.assertLoadable(stage);
    if (inspected.identities.length !== plans.length || inspected.identities.some(item => !item.bundle))
      throw Error(t("arknights.errors.invalidManifest"));
    const destination = path.join(source, "resources");
    const output = path.join(stage, "resources");
    if (fs.existsSync(destination) || !inspected.resources.every(file => files.inside(file.path, output)))
      throw Error(t("arknights.errors.changed"));
    fs.mkdirSync(path.dirname(original), { recursive: true });
    const owner = store.owner(source);
    let saved = false, moved = false;
    try {
      store.transaction(() => {
        files.storeBindings(stage, { ownerRoot: source });
        store.set(owner, "conversion", JSON.stringify({ schemaVersion: 1, kind: "bundle", plans,
          warnings: result.warnings, sourceSha256: fingerprint, original: path.relative(root, original) }));
        fs.renameSync(raw.path, original);
        saved = true;
        files.renameDirectory(output, destination);
        moved = true;
        files.assertLoadable(source);
      });
    } catch (error) {
      if (moved) files.renameDirectory(destination, output);
      if (saved) fs.renameSync(original, raw.path);
      throw error;
    }
    return { original, count: plans.length, unmatched: result.plans.filter(plan => !plan.matched).length };
  } finally {
    if (fs.existsSync(stage)) fs.rmSync(stage, { recursive: true, force: true });
  }
}

module.exports = { convert, relocate };
