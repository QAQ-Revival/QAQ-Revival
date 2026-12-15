"use strict";

const path = require("path");
const crypto = require("crypto");
function normalizePersistBridgeRelativePath(value) {
  return String(value || "").replace(/[\/]+/g, "\\").split("\\").filter(Boolean).map(segment => segment.replace(/^DISABLED_/i, "")).join("\\");
}
function parseLocalPersistDeclarations(content) {
  const declarations = [];
  const seen = new Set();
  const lines = String(content || "").replace(/\r\n/g, "\n").split("\n");
  for (const line of lines) {
    const match = line.match(/^\s*global\s+persist\s+\$([A-Za-z_][A-Za-z0-9_]*)\s*(?:=\s*([^;]*?))?\s*(?:;.*)?$/i);
    if (!match) continue;
    const variableName = match[1];
    const normalizedName = variableName.toLowerCase();
    if (seen.has(normalizedName)) continue;
    seen.add(normalizedName);
    declarations.push({
      variableName,
      normalizedName,
      defaultValue: match[2] || "0"
    });
  }
  return declarations;
}
function buildPersistBridgeDescriptor(modsRoot, iniPath) {
  const canonicalRelativePath = normalizePersistBridgeRelativePath(path.relative(modsRoot, iniPath));
  const hash = crypto.createHash("sha1").update(canonicalRelativePath.toLowerCase()).digest("hex").slice(0, 12);
  return {
    hash,
    canonicalRelativePath,
    stateFileName: `qaqm_state_${hash}.ini`,
    namespace: `QAQM\\Persist\\Bridge_${hash}`
  };
}
function parseIniNamespace(content) {
  const match = String(content || "").match(/^\s*namespace\s*=\s*(.+?)\s*$/im);
  return match ? match[1].trim() : null;
}

module.exports = { parseLocalPersistDeclarations, parseIniNamespace, buildPersistBridgeDescriptor, normalizePersistBridgeRelativePath };
