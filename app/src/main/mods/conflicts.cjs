"use strict";

module.exports = {
  registerIpc,
  clearConflictCache,
  detectConflictsForCharacter
};
const electron = require("electron");
const path = require("path");
const fs = require("fs");
const charactersDirectories = require("../characters/directories.cjs");
const charactersOrganization = require("../characters/organization.cjs");
const coreLogger = require("../core/logger.cjs");
const gamesSettings = require("../games/settings.cjs");
const modsIniFiles = require("./ini-files.cjs");
const pakFiles = require("../games/pak/files.cjs");
function extractScriptHashes(script) {
  try {
    const content = modsIniFiles.readScript(script);
    const lines = content.split(/\r?\n/);
    const hashes = [];
    const hashRegex = /^hash\s*=\s*([a-fA-F0-9]+)/i;
    for (const line of lines) {
      const trimmed = line.trim();
      if (trimmed.startsWith(";")) continue;
      const match = trimmed.match(hashRegex);
      if (match) {
        hashes.push(match[1].toLowerCase());
      }
    }
    return hashes;
  } catch (e) {
    return [];
  }
}
const PAK_ASSET = "pak:";
const conflictCache = new Map();
function clearConflictCache(characterName = null, gameId2 = gamesSettings.getActiveGameScopeId()) {
  if (!characterName) {
    conflictCache.clear();
    return;
  }
  const resolvedPath = charactersDirectories.resolveCharacterPath(characterName, gameId2);
  if (resolvedPath) {
    conflictCache.delete(resolvedPath);
    return;
  }
  const modsPath = gamesSettings.getModsPath();
  if (!modsPath) return;
  conflictCache.delete(path.join(modsPath, characterName));
}
function getConflictCacheSignature(charPath) {
  try {
    const modDirs = fs.readdirSync(charPath, {
      withFileTypes: true
    }).filter(d => d.isDirectory() && !d.name.startsWith("DISABLED_")).map(d => {
      const modPath = path.join(charPath, d.name);
      let mtimeMs = 0;
      try {
        mtimeMs = Math.floor(fs.statSync(modPath).mtimeMs || 0);
      } catch (_) {}
      return `${d.name}:${mtimeMs}`;
    }).sort((a, b) => a.localeCompare(b, "zh-CN"));
    return modDirs.join("|");
  } catch (_) {
    return "";
  }
}
function detectConflictsForCharacter(charPath, { includeDisabledNames } = {}) {
  const prospective = Array.isArray(includeDisabledNames);
  const selected = new Set(includeDisabledNames || []);
  const signature = getConflictCacheSignature(charPath);
  const cached = conflictCache.get(charPath);
  if (!prospective && cached && cached.signature === signature) {
    return cached.conflicts;
  }
  const modDirs = fs.readdirSync(charPath, {
    withFileTypes: true
  }).filter(d => d.isDirectory() && (!d.name.startsWith("DISABLED_") || selected.has(d.name.replace(/^DISABLED_/, ""))));
  const hashMap = new Map();
  for (const mod of modDirs) {
    const modPath = path.join(charPath, mod.name);
    // Scripts name the buffers they replace, Unreal packages the assets.
    const replaced = [...modsIniFiles.getModScripts(modPath).flatMap(extractScriptHashes), ...pakFiles.assets(modPath).map(id => PAK_ASSET + id)];
    for (const hash of replaced) {
      if (!hashMap.has(hash)) hashMap.set(hash, new Set());
      hashMap.get(hash).add(mod.name.replace(/^DISABLED_/, ""));
    }
  }
  const conflicts = [], packages = new Map();
  for (const [hash, mods] of hashMap) {
    if (mods.size < 2) continue;
    const conflict = { hash, mods: Array.from(mods) };
    // Two outfits of one character share dozens of assets. That is one conflict to decide on, with a count.
    if (hash.startsWith(PAK_ASSET)) {
      const together = packages.get(conflict.mods.join("/"));
      if (together) {
        together.assets += 1;
        continue;
      }
      conflict.assets = 1;
      packages.set(conflict.mods.join("/"), conflict);
    }
    conflicts.push(conflict);
  }
  if (!prospective) conflictCache.set(charPath, {
    signature,
    conflicts
  });
  return conflicts;
}
function registerIpc() {
  electron.ipcMain.handle("detect-mod-conflicts", async (_, characterName) => {
    try {
      const modsPath = gamesSettings.getModsPath();
      const gameId2 = gamesSettings.getActiveGameScopeId();
      if (!modsPath || !fs.existsSync(modsPath)) {
        return {
          success: true,
          conflicts: []
        };
      }
      charactersOrganization.organizeLegacyCharacterFoldersIfNeeded(gameId2);
      if (characterName) {
        const resolvedEntry = charactersDirectories.resolveCharacterEntry(characterName, gameId2);
        if (!resolvedEntry?.characterRootPath || !fs.existsSync(resolvedEntry.characterRootPath)) {
          return {
            success: true,
            conflicts: []
          };
        }
        const conflicts = detectConflictsForCharacter(resolvedEntry.characterRootPath);
        return {
          success: true,
          conflicts,
          characterName: resolvedEntry.displayName
        };
      }
      const allConflicts = {};
      const characterEntries = charactersDirectories.listCharacterDirectories(modsPath, gameId2);
      for (const entry of characterEntries) {
        const conflicts = detectConflictsForCharacter(entry.characterRootPath);
        if (conflicts.length > 0) {
          allConflicts[entry.displayName] = conflicts;
        }
      }
      return {
        success: true,
        conflicts: allConflicts
      };
    } catch (error) {
      coreLogger.logger.error("detect-mod-conflicts error:", error);
      return {
        error: error.message
      };
    }
  });
}
