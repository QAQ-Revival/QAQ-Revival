"use strict";

const i18n = require("../../shared/i18n/core.cjs");
module.exports = {
  exportArchive,
  listIniBackupsForMod,
  restoreIniBackupForMod
};
const path = require("path");
const fs = require("fs");
const crypto = require("crypto");
const charactersDirectories = require("../characters/directories.cjs");
const store = require("./store.cjs");
const Zip = require("adm-zip");
const { WUWA_FIX_GAME_ID } = require("../games/definitions.cjs");
const gamesSettings = require("../games/settings.cjs");
const systemPaths = require("../system/paths.cjs");
const QAQR_INI_BACKUP_PATTERN = /\.qaqm-inibak-(\d{8}-\d{6}(?:-(?:\d{2}|\d{3}-[0-9a-f]{6}))?(?:-\d{2})?)$/i;
const WUWA_INDEPENDENT_BACKUP_PATTERN = /^(.*)_(\d{4}-\d{2}-\d{2} \d{2}-\d{2}-\d{2}(?:\.\d{3})?)\.BAK$/i;
const WUWA_INDEPENDENT_STAMP_PREFIX = "wuwa-independent:";
function qaqmStampSortKey(stamp) {
  const match = String(stamp || "").match(/^(\d{4})(\d{2})(\d{2})-(\d{2})(\d{2})(\d{2})(.*)$/i);
  if (!match) return String(stamp || "");
  return `${match[1]}-${match[2]}-${match[3]} ${match[4]}-${match[5]}-${match[6]}${match[7]}`;
}
function formatQaqmBackupStamp(stamp) {
  const match = String(stamp || "").match(/^(\d{4})(\d{2})(\d{2})-(\d{2})(\d{2})(\d{2})(?:-(\d{2})|-(\d{3})-[0-9a-f]{6})?(?:-\d{2})?$/i);
  if (!match) return String(stamp || i18n.t("backend.mods.backups.unknownTime"));
  const base = `${match[1]}-${match[2]}-${match[3]} ${match[4]}:${match[5]}:${match[6]}`;
  if (match[8]) return `${base}.${match[8]}`;
  if (match[7]) return i18n.t("backend.mods.backups.numberedBackup", {
    base,
    count: Number(match[7]) + 1
  });
  return base;
}
function parseFixBackupFileName(fileName, {
  includeWuwaIndependent = false
} = {}) {
  const name = String(fileName || "");
  if (/\.qaqm-persistbak$/i.test(name)) return {
    format: "template", stamp: "template", sortKey: "", originalName: name
  };
  const qaqmMatch = name.match(QAQR_INI_BACKUP_PATTERN);
  if (qaqmMatch) {
    return {
      format: "qaqm",
      stamp: qaqmMatch[1],
      groupKey: qaqmMatch[1],
      timestamp: qaqmMatch[1],
      sortKey: qaqmStampSortKey(qaqmMatch[1]),
      originalName: name.replace(QAQR_INI_BACKUP_PATTERN, "")
    };
  }
  if (!includeWuwaIndependent) return null;
  const independentMatch = name.match(WUWA_INDEPENDENT_BACKUP_PATTERN);
  if (!independentMatch || !independentMatch[1]) return null;
  const timestamp = independentMatch[2];
  const groupKey = timestamp.slice(0, 16);
  return {
    format: "wuwa-independent",
    stamp: `${WUWA_INDEPENDENT_STAMP_PREFIX}${groupKey}`,
    groupKey,
    timestamp,
    sortKey: timestamp,
    originalName: independentMatch[1]
  };
}
function formatFixBackupLabel(backup) {
  if (backup?.format === "wuwa-independent") {
    const match = String(backup.groupKey || "").match(/^(\d{4})-(\d{2})-(\d{2}) (\d{2})-(\d{2})$/);
    if (match) return i18n.t("backend.mods.backups.independentBackupLabel", {
      datePart: match[1],
      datePart2: match[2],
      datePart3: match[3],
      datePart4: match[4],
      datePart5: match[5]
    });
  }
  if (backup.format === "template") return i18n.t("backend.persistManager.templates");
  return formatQaqmBackupStamp(backup?.stamp);
}
function normalizedOriginalPath(filePath) {
  const value = String(filePath || "");
  return process.platform === "win32" ? value.toLowerCase() : value;
}
function buildFixBackupRestorePlan(backups, selectedStamp) {
  const selected = backups.filter(backup => backup.stamp === selectedStamp);
  if (selected.length === 0) return null;
  const format = selected[0].format;
  if (format !== "wuwa-independent") {
    return {
      format,
      restoreBackups: selected,
      cleanupBackups: selected
    };
  }
  const targetGroupKey = selected[0].groupKey;
  const cleanupBackups = backups.filter(backup => backup.format === format && backup.groupKey >= targetGroupKey);
  const earliestByFile = new Map();
  for (const backup of cleanupBackups) {
    const key = normalizedOriginalPath(backup.originalPath);
    const current = earliestByFile.get(key);
    if (!current || backup.timestamp < current.timestamp) earliestByFile.set(key, backup);
  }
  return {
    format,
    restoreBackups: Array.from(earliestByFile.values()),
    cleanupBackups
  };
}
function resolveModDirectory(characterName, modName) {
  const gameId2 = gamesSettings.getActiveGameScopeId();
  const modsPath = gamesSettings.getModsPath(gameId2);
  if (!modsPath || !fs.existsSync(modsPath)) {
    throw new Error(i18n.t("backend.mods.backups.modsPathMissing"));
  }
  const resolved = charactersDirectories.resolveExistingStandardModDirectory(characterName, modName, gameId2);
  if (!resolved?.modPath || !fs.existsSync(resolved.modPath)) {
    throw new Error(i18n.t("backend.mods.backups.modDirectoryMissing", {
      modName
    }));
  }
  return resolved.modPath;
}
function collectFixBackupFilesForMod(modDir) {
  const backups = [];
  const errors = [];
  const includeWuwaIndependent = gamesSettings.getActiveGameScopeId() === WUWA_FIX_GAME_ID;
  function walk(dir) {
    let entries;
    try {
      entries = fs.readdirSync(dir, {
        withFileTypes: true
      });
    } catch (error) {
      const relativeDir = path.relative(modDir, dir).replace(/\\/g, "/") || ".";
      errors.push(`${relativeDir}: ${error?.message || error}`);
      return;
    }
    for (const entry of entries) {
      const fullPath = path.join(dir, entry.name);
      if (entry.isDirectory()) {
        walk(fullPath);
        continue;
      }
      if (!entry.isFile()) continue;
      const parsed = parseFixBackupFileName(entry.name, {
        includeWuwaIndependent
      });
      if (!parsed) continue;
      const originalPath = path.join(dir, parsed.originalName);
      if (!systemPaths.isPathInsideDirectory(originalPath, modDir) || !systemPaths.isPathInsideDirectory(fullPath, modDir)) continue;
      const relative = path.relative(modDir, fullPath).replaceAll("\\", "/");
      const hash = store.archive(store.owner(modDir), relative, fs.readFileSync(fullPath));
      if (!store.loadBytes(hash)) throw Error("Backup missing");
    }
  }
  store.transaction(() => walk(modDir));
  const seen = new Set();
  for (const { name, hash } of store.sql("SELECT * FROM archive WHERE owner=? ORDER BY created").all(store.owner(modDir))) {
    const parsed = parseFixBackupFileName(path.basename(name), { includeWuwaIndependent });
    if (!parsed) continue;
    const relativePath = path.join(path.dirname(name), parsed.originalName).replaceAll("\\", "/");
    const originalPath = path.resolve(modDir, relativePath);
    if (!systemPaths.isPathInsideDirectory(originalPath, modDir)) continue;
    const duplicate = seen.has(name);
    seen.add(name);
    backups.push({ ...parsed, hash, originalPath, relativePath,
      stamp: duplicate ? parsed.stamp + "-" + hash.slice(0, 12) : parsed.stamp });
  }
  return {
    backups,
    errors
  };
}
function listIniBackupsForMod(characterName, modName) {
  const modDir = resolveModDirectory(characterName, modName);
  const scan = collectFixBackupFilesForMod(modDir);
  if (scan.errors.length > 0) {
    throw new Error(i18n.t("backend.mods.backups.backupDirectoryReadFailed", {
      path: scan.errors.slice(0, 3).join("；")
    }));
  }
  const grouped = new Map();
  for (const backup of scan.backups) {
    if (!grouped.has(backup.stamp)) {
      grouped.set(backup.stamp, {
        stamp: backup.stamp,
        format: backup.format,
        sortKey: backup.sortKey,
        label: formatFixBackupLabel(backup),
        fileCount: 0
      });
    }
    grouped.get(backup.stamp).fileCount++;
  }
  return Array.from(grouped.values()).sort((a, b) => b.sortKey.localeCompare(a.sortKey));
}
function restoreIniBackupForMod(characterName, modName, stamp) {
  const modDir = resolveModDirectory(characterName, modName);
  const selectedStamp = String(stamp || "");
  const scan = collectFixBackupFilesForMod(modDir);
  if (scan.errors.length > 0) {
    throw new Error(i18n.t("backend.mods.backups.backupScanIncomplete", {
      path: scan.errors.slice(0, 3).join("；")
    }));
  }
  const plan = buildFixBackupRestorePlan(scan.backups, selectedStamp);
  if (!plan) throw new Error(i18n.t("backend.mods.backups.backupDateMissing"));
  return exportArchive(plan.restoreBackups);
}
function exportArchive(entries) {
  const archive = new Zip();
  const paths = new Set();
  for (const item of entries) {
    const name = item.relativePath.replaceAll("\\", "/");
    if (name.split("/").some(part => !part || part === ".." || part === "." || part.includes(":"))) throw Error("Invalid archive path");
    const unique = paths.has(name.toLowerCase()) ? item.hash + "/" + name : name;
    paths.add(unique.toLowerCase());
    archive.addFile(unique, store.loadBytes(item.hash));
  }
  const output = path.join(store.directory(), "Recovery");
  fs.mkdirSync(output, { recursive: true });
  const file = path.join(output, "Mod-" + crypto.randomUUID() + ".zip");
  const bytes = archive.toBuffer();
  fs.writeFileSync(file, bytes, { flag: "wx" });
  if (!fs.readFileSync(file).equals(bytes)) throw Error("Recovery ZIP verification failed");
  require("electron").shell.showItemInFolder(file);
  return { success: true, restoredCount: entries.length, file, snapshotDeleted: false };
}
