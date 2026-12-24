"use strict";

const path = require("path");
const fs = require("node:fs");
function normalizeDisplayPath(value) {
  const normalized = String(value || "").trim().replace(/\//g, "\\");
  if (!normalized) return "";
  if (/^[a-z]:\\+$/i.test(normalized)) return `${normalized.slice(0, 2)}\\`;
  return normalized.replace(/\\+$/, "");
}
function getWindowsPathLeaf(value) {
  const normalized = normalizeDisplayPath(value);
  if (!normalized || /^[a-z]:\\$/i.test(normalized)) return "";
  const index = normalized.lastIndexOf("\\");
  return index >= 0 ? normalized.slice(index + 1) : normalized;
}
function getWindowsParentPath(value) {
  const normalized = normalizeDisplayPath(value);
  if (!normalized || /^[a-z]:\\$/i.test(normalized)) return "";
  const index = normalized.lastIndexOf("\\");
  if (index < 0) return "";
  if (index === 2 && /^[a-z]:/i.test(normalized)) return normalized.slice(0, 3);
  return normalizeDisplayPath(normalized.slice(0, index));
}
function resolveXxmiRootFromLauncherPath(launcherPath) {
  const launcher = normalizeDisplayPath(launcherPath);
  if (getWindowsPathLeaf(launcher).toLowerCase() !== "xxmi launcher.exe") return "";
  const binDir = getWindowsParentPath(launcher);
  if (getWindowsPathLeaf(binDir).toLowerCase() !== "bin") return "";
  const resourcesDir = getWindowsParentPath(binDir);
  if (getWindowsPathLeaf(resourcesDir).toLowerCase() !== "resources") return "";
  return getWindowsParentPath(resourcesDir);
}
const MANAGED_INSTALL_CONTENT_TYPES = new Set(["mod", "game-package-update", "fixer"]);
const IMPORTER_GAME_IDS = Object.freeze({
  GIMI: "genshin-impact",
  EFMI: "endfield",
  ZZMI: "zzz",
  WWMI: "wuthering-waves",
  SRMI: "honkai-star-rail"
});
function normalizeManagedInstallContentType(value) {
  const normalized = String(value || "").trim().toLowerCase();
  return MANAGED_INSTALL_CONTENT_TYPES.has(normalized) ? normalized : "mod";
}
function containsNameToken(value, token) {
  const escaped = String(token).replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return new RegExp(`(^|[\\s._-])${escaped}(?=$|[\\s._-])`, "i").test(value);
}
function inferManagedInstallFromName(sourcePath, activeGameId = "") {
  const fileName = path.basename(String(sourcePath || ""));
  const stem = fileName.replace(/\.(zip|rar|7z|exe)$/i, "");
  const fixerLike = /(^|[\s._-])fix(?:er|tool)?(?=$|[\s._-])/i.test(stem) || /修复(?:器|工具)?/i.test(stem);
  if (fixerLike) {
    return {
      contentType: "fixer",
      targetGameId: String(activeGameId || ""),
      importerName: ""
    };
  }
  for (const [importerName, gameId] of Object.entries(IMPORTER_GAME_IDS)) {
    if (!containsNameToken(stem, importerName)) continue;
    return {
      contentType: "game-package-update",
      targetGameId: gameId,
      importerName
    };
  }
  return {
    contentType: "mod",
    targetGameId: String(activeGameId || ""),
    importerName: ""
  };
}
function deriveGamePackageRootFromModsPath(modsPath) {
  const value = String(modsPath || "").trim();
  if (!value) return null;
  const resolved = path.resolve(value);
  if (path.basename(resolved).toLowerCase() !== "mods") return null;
  const parent = path.dirname(resolved);
  return parent && parent !== resolved ? parent : null;
}
function relativePathTouchesMods(relativePath) {
  return String(relativePath || "").replace(/\\/g, "/").split("/").filter(Boolean).some(segment => /^(?:mods|qaqm|qaqm_cache|d3dx_user\.ini|efmr-user\.ini|qaqm_state_.+\.ini)$/i.test(segment));
}
const BUNDLED_GAME_IMPORTERS = Object.freeze(["WWMI", "ZZMI", "EFMI", "SRMI", "GIMI"]);
module.exports = {
  getWindowsPathLeaf,
  resolveXxmiRootFromLauncherPath,
  normalizeManagedInstallContentType,
  inferManagedInstallFromName,
  deriveGamePackageRootFromModsPath,
  relativePathTouchesMods,
  IMPORTER_GAME_IDS,
  BUNDLED_GAME_IMPORTERS
};
