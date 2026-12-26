"use strict";

// A display-only override tied to the exact tags document. User metadata
// remains the final authority. Nothing here renames a package or a resource.
const path = require("node:path");
const FIELD = "arknights-import-labels";
const LOCAL = "20261114-local";
const COLLECTION = "20261025";
const DEFAULT_NOTE = "从本地 arknights 资源目录转换；按当前 PC 资源绑定。";
const sha = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
const equal = (left, right) => JSON.stringify(left) === JSON.stringify(right);
const folderName = dir => path.basename(dir).replace(/^DISABLED?_/i, "");

function knownBatch(author) {
  const q = author?.qaqm;
  return q?.classificationSource === "arknights-resources" && [COLLECTION, LOCAL].includes(q.batchId);
}

function shortName(name) {
  return name.replace(/（本地导入(?:·(待支持|待转换|AB原图备选|方案[AB]))?）$/u,
    (_, detail) => detail ? "（" + detail + "）" : "");
}

function matchesConversion(conversion, resources) {
  if (!Array.isArray(conversion?.plans) || !resources?.length) return false;
  const selected = conversion.selectedIds ? new Set(conversion.selectedIds) : null;
  const paths = new Set();
  const signature = (file, bundle, target) => JSON.stringify([file, bundle, target]).toLowerCase();
  for (const item of conversion.plans) {
    if (selected && !selected.has(item.id)) continue;
    if (!item.target || !item.bundle || !item.resource || !sha(item.sha256)) return false;
    paths.add(signature(item.target, item.bundle, item.resource));
  }
  // Retired resources are allowed. Every currently bound item must be accounted for.
  return resources.every(item => paths.has(signature(item.file, item.bundle, item.target)));
}

function archiveTags(q, source, ownership, conversion) {
  if (!source || source.schemaVersion !== 1 || source.batch !== q.batchId ||
      ownership?.batch !== q.batchId || !ownership.groupId || !conversion?.groupId ||
      !Array.isArray(source.groupIds) || !source.groupIds.includes(ownership.groupId) ||
      !source.groupIds.includes(conversion.groupId) || !sha(q.resourceFingerprint) ||
      q.resourceFingerprint !== source.resourceFingerprint || q.resourceFingerprint !== conversion.resourceFingerprint ||
      !sha(q.canonicalResourcesSha256) || q.canonicalResourcesSha256 !== source.canonicalResourcesSha256 ||
      !Array.isArray(source.sourceArchives) || !source.sourceArchives.length ||
      !source.sourceArchives.every(name => typeof name === "string" && name)) return null;
  return [...new Set(source.sourceArchives.map(name => path.win32.basename(name)))];
}

// The two historic importers used different templates. Never infer an
// import from the title, an archive extension, a date, or note text alone.
function decide({ author, metadata = {}, name, sourceHash, source, ownership, conversion,
  resources, pending = false, originalName }) {
  if (!knownBatch(author) || !sha(sourceHash)) return null;
  const q = author.qaqm;
  const local = q.batchId === LOCAL;
  const pendingIssue = local && pending && q.migrationStatus === "pending" && sha(q.sourceSha256) && q.sourceFile;
  if (!pendingIssue && !matchesConversion(conversion, resources)) return null;
  let generated;
  if (!local) {
    generated = archiveTags(q, source, ownership, conversion);
  } else if (pendingIssue) {
    generated = ["本地导入", q.sourceFile.startsWith("voice_cn/") ? "语音" : "待转换"];
  } else if (q.recoveredConcatenatedBundle === true && [1, 2].includes(q.segment) &&
      conversion.success && Array.isArray(conversion.selectedIds)) {
    generated = ["本地导入", "剧情立绘"];
  } else if (conversion.schemaVersion === 1 && conversion.kind === "bundle" &&
      typeof conversion.sourceRoot === "string" && path.win32.basename(conversion.sourceRoot).toLowerCase() === "arknights" &&
      q.appearanceAssignedAt && q.arknightsScope) {
    generated = ["本地导入", "2026-11-14"];
  }
  if (!generated) return null;
  const result = { version: 1, sourceHash };
  const untouched = field => !Object.hasOwn(metadata, field);
  if (untouched("tags") && equal(author.tags, generated)) result.hideTags = true;
  if (local && untouched("notes") && (author.notes === DEFAULT_NOTE ||
      (pendingIssue && q.importIssue && author.notes === q.importIssue))) result.hideNotes = true;
  // Only an exact historical install record can vouch for the original name.
  // Keep variants, status and anything needed to distinguish sibling Mods.
  if (local && originalName === name && !Object.hasOwn(author, "displayName") && untouched("displayName")) {
    const title = shortName(name);
    if (title && name !== title) {
      result.name = name;
      result.displayName = title;
    }
  }
  return result.hideTags || result.hideNotes || result.displayName ? result : null;
}

function present(author, hash, name, rule) {
  if (!rule || rule.version !== 1 || rule.sourceHash !== hash || !knownBatch(author)) return {};
  const values = {};
  if (rule.hideTags) values.tags = [];
  if (rule.hideNotes) values.notes = "";
  if (author.qaqm.batchId === LOCAL && rule.name === name && !Object.hasOwn(author, "displayName")) {
    const title = shortName(name);
    if (title && title !== name && title === rule.displayName) values.importDisplayName = title;
    else if (rule.collision === true) values.importNameConflict = true;
  }
  return values;
}

module.exports = { FIELD, LOCAL, COLLECTION, knownBatch, decide, present, folderName };
