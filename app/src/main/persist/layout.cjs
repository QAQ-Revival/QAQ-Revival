"use strict";

const path = require("path");
const fs = require("fs");
const preparedKeypressRoots = new Set();
const PERSIST_BRIDGE_STATE_FILE_REGEX = /^qaqm_state_.+\.ini$/i;
const PERSIST_ACTIVE_INCLUDE_FILE = "qaqm_persist_active.ini";
const QAQR_BRIDGE_DIR = "qaqm";
const QAQR_INCLUDER_FILE = "qaqm_includer.ini";
const QAQR_KEYPRESS_FILE = "qaqm_keypress.ini";
// Key bindings changed in QAQR; included after d3dx.ini, so they override its values.
const QAQR_HOTKEYS_FILE = "qaqm_hotkeys.ini";
const QAQR_HOTKEYS_SECTION = "IncludeHotkeys";
const PERSIST_BRIDGE_STATE_DIR = "cache";
function escapeRegExp(value) {
  return String(value || "").replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}
function ensureIncludeEntry(content, sectionName, includeTarget) {
  const normalized = String(content || "").replace(/\r\n/g, "\n");
  const includePattern = new RegExp(`^\\s*include\\s*=\\s*${escapeRegExp(includeTarget)}\\s*$`, "im");
  if (includePattern.test(normalized)) {
    return normalized.endsWith("\n") ? normalized : `${normalized}
`;
  }
  const trimmed = normalized.replace(/\s+$/, "");
  const block = `[${sectionName}]
include = ${includeTarget}
`;
  return trimmed ? `${trimmed}

${block}` : block;
}
function removeIncludeEntry(content, sectionName) {
  const lines = String(content || "").replace(/\r\n/g, "\n").split("\n"), kept = [];
  let skipping = false;
  for (const line of lines) {
    if (/^\s*\[.*\]\s*$/.test(line)) skipping = line.trim().toLowerCase() === `[${sectionName}]`.toLowerCase();
    if (!skipping) kept.push(line);
  }
  const text = kept.join("\n").replace(/\n{3,}/g, "\n\n").replace(/\s+$/, "");
  return text ? `${text}\n` : "";
}
function getQaqmBridgeDir(root) {
  return path.join(root, QAQR_BRIDGE_DIR);
}
function ensureQaqmBridgeDir(root) {
  const bridgeDir = getQaqmBridgeDir(root);
  if (!fs.existsSync(bridgeDir)) {
    fs.mkdirSync(bridgeDir, {
      recursive: true
    });
  }
  return bridgeDir;
}
function getQaqmBridgeFilePath(root, fileName) {
  return path.join(getQaqmBridgeDir(root), fileName);
}
function getPersistBridgeStateDir(root) {
  return path.join(getQaqmBridgeDir(root), PERSIST_BRIDGE_STATE_DIR);
}
function extractPersistBridgeStateFileName(value) {
  const segments = String(value || "").replace(/[\/]+/g, "\\").split("\\").filter(Boolean);
  const fileName = segments.length > 0 ? segments[segments.length - 1] : "";
  return PERSIST_BRIDGE_STATE_FILE_REGEX.test(fileName) ? fileName : "";
}
function getStateBridgeIncludeSectionName(fileName) {
  return `IncludePersistBridge_${String(fileName || "").replace(/\.ini$/i, "").replace(/[^A-Za-z0-9]+/g, "_")}`;
}
function writeFileIfChanged(filePath, content) {
  const normalized = String(content || "").replace(/\r\n/g, "\n");
  if (fs.existsSync(filePath)) {
    try {
      const existing = fs.readFileSync(filePath, "utf-8").replace(/\r\n/g, "\n");
      if (existing === normalized) {
        return false;
      }
    } catch (_) {}
  }
  fs.writeFileSync(filePath, normalized, "utf-8");
  return true;
}
module.exports = {
  escapeRegExp,
  ensureIncludeEntry,
  removeIncludeEntry,
  getQaqmBridgeDir,
  ensureQaqmBridgeDir,
  getQaqmBridgeFilePath,
  getPersistBridgeStateDir,
  extractPersistBridgeStateFileName,
  getStateBridgeIncludeSectionName,
  writeFileIfChanged,
  preparedKeypressRoots,
  PERSIST_BRIDGE_STATE_FILE_REGEX,
  PERSIST_ACTIVE_INCLUDE_FILE,
  QAQR_BRIDGE_DIR,
  QAQR_INCLUDER_FILE,
  QAQR_KEYPRESS_FILE,
  QAQR_HOTKEYS_FILE,
  QAQR_HOTKEYS_SECTION
};
