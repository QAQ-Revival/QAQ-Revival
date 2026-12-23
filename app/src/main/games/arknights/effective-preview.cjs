"use strict";

const fs = require("node:fs");
const path = require("node:path");
const deployment = require("./deployment.cjs");
const files = require("./files.cjs");
const { logicalKey } = require("./resource-groups.cjs");
const i18n = require("../../../shared/i18n/core.cjs");

// Use the same loader projection and scoped builder as a live reload. Both the
// input projection and output are private to this preview, never the live game.
async function buildPreview({ paths, runWorker, directory, bundle, entries, quality, originalHD }) {
  const { library, gamePath } = paths();
  if (!bundle || logicalKey(bundle) !== bundle || !entries.length) throw Error(i18n.t("arknights.preview.errors.invalid"));
  const target = path.join(directory, path.basename(bundle));
  files.assertOutsideGame(target, gamePath);
  if (fs.existsSync(target)) return target;
  fs.mkdirSync(directory, { recursive: true });
  const temp = fs.mkdtempSync(path.join(directory, "build-"));
  try {
    const source = path.join(temp, "Resources"), output = path.join(temp, "out");
    const scopeSource = path.join(temp, "scope");
    fs.mkdirSync(scopeSource);
    deployment.deploy({ library, gamePath, destination: source, entries });
    const built = await runWorker({
      action: "build-bundles", source, gamePath, output, scopeSource, affectedBundles: [bundle],
      characterIds: [...new Set(entries.flatMap(entry => entry.characterIds || []))],
      quality, originalHD, hashStore: null
    });
    const row = built.bundles?.find(entry => logicalKey(entry.logical) === bundle);
    if (!row?.replacement) throw Error(i18n.t("arknights.preview.errors.missing"));
    const file = path.resolve(output, row.replacement);
    if (!files.inside(file, output)) throw Error(i18n.t("arknights.preview.errors.invalid"));
    files.assertNoLinks(file);
    files.renameDirectory(file, target);
    return target;
  } finally {
    fs.rmSync(temp, { force: true, recursive: true });
  }
}

// Listing an operator uses full logical paths, whereas the worker indexes
// an isolated bundle by its basename. Preserve the viewer's original item IDs.
function indexItems(items) {
  const identities = new Map(), occurrences = new Map();
  for (const item of items) {
    const key = JSON.stringify([item.kind, item.name, item.role, item.type]);
    const nth = occurrences.get(key) || 0;
    occurrences.set(key, nth + 1);
    identities.set(item.id, key + nth);
  }
  return identities;
}

function mapItems(original, built) {
  const next = new Map(Array.from(indexItems(built), ([id, name]) => [name, id]));
  return new Map(Array.from(indexItems(original), ([id, name]) => [id, next.get(name)]));
}

// A summon skin uses the owning operator's outfit suffix. Resolve it by the
// operator code, never by the position of an item in a prefab or a name list.
function memberLabels(items, { operators, sections, index }) {
  const { tokens = {}, enemies = {} } = index?.names || {};
  const ids = Object.keys(operators);
  return items.map(item => {
    if (item.kind !== "spine") return item;
    const stem = (item.subject || item.name || "").toLowerCase().replace(/^(front|back|build)_/, "");
    let title = tokens[stem] || enemies[stem];
    const skin = /^token_\d+_([a-z0-9]+)_.+_([a-z0-9]+)[#@](\d+)$/.exec(stem);
    if (skin) {
      const owner = ids.find(id => id.endsWith("_" + skin[1]));
      const suffix = "_" + skin[2] + "_" + skin[3];
      const match = sections[operators[owner]]?.find(row => row.aliases?.some(alias =>
        alias.toLowerCase().replace(/[#@]/g, "_").endsWith(suffix)));
      title = match?.nameZh || match?.name || title;
    } else if (!title && /^(token|trap)_\d+_/.test(stem)) {
      const prefix = stem.split("_", 2).join("_") + "_";
      const matches = new Set(Object.keys(tokens).filter(id => id.startsWith(prefix)).map(id => tokens[id]));
      if (matches.size === 1) title = [...matches][0];
    }
    return title ? { ...item, title } : item;
  });
}

module.exports = { buildPreview, mapItems, memberLabels };
