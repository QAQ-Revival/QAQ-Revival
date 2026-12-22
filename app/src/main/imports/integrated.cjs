"use strict";

const i18n = require("../../shared/i18n/core.cjs");
module.exports = {
  isLikelyIntegratedModsRoot,
  findIntegratedModsDir,
  getIntegratedModsPackageStats,
  moveIntegratedModsToCurrentMods,
  installIntegratedModsPackageIfPresent
};
const path = require("path");
const fs = require("fs");
const charactersCatalog = require("../characters/catalog.cjs");
const charactersDirectories = require("../characters/directories.cjs");
const charactersHidden = require("../characters/hidden.cjs");
const charactersOrganization = require("../characters/organization.cjs");
const coreLogger = require("../core/logger.cjs");
const desktopNotifications = require("../desktop/notifications.cjs");
const gamesSettings = require("../games/settings.cjs");
const modsAppearance = require("../mods/appearance.cjs");
const stage = require("./stage.cjs");
const importTargets = require("./target.cjs");
const modsConflicts = require("../mods/conflicts.cjs");
const systemFiles = require("../system/files.cjs");
const systemPaths = require("../system/paths.cjs");
const systemWindows = require("../system/windows.cjs");
function isLikelyIntegratedModsRoot(modsDir, {
  allowNamelessRoot = true,
  gameId: gameId2 = gamesSettings.getActiveGameScopeId()
} = {}) {
  if (!modsDir || !fs.existsSync(modsDir)) return false;
  try {
    if (!fs.statSync(modsDir).isDirectory()) return false;
    const characterDirs = fs.readdirSync(modsDir, {
      withFileTypes: true
    }).filter(entry => entry.isDirectory() && !entry.name.startsWith("."));
    if (characterDirs.length === 0) return false;
    for (const characterDir of characterDirs) {
      if (allowNamelessRoot && !charactersOrganization.getKnownCharacterDisplayName(characterDir.name, gameId2)) {
        continue;
      }
      const characterPath = path.join(modsDir, characterDir.name);
      const modDirs = fs.readdirSync(characterPath, {
        withFileTypes: true
      }).filter(entry => entry.isDirectory() && !entry.name.startsWith("."));
      if (modDirs.some(entry => systemFiles.directoryHasAnyFile(path.join(characterPath, entry.name)))) {
        return true;
      }
    }
  } catch (_) {
    return false;
  }
  return false;
}
function findIntegratedModsDir(sourceRoot, maxDepth = 3) {
  if (!sourceRoot || !fs.existsSync(sourceRoot)) return null;
  if (isLikelyIntegratedModsRoot(sourceRoot, {
    allowNamelessRoot: true
  })) return sourceRoot;
  const queue = [{
    dirPath: sourceRoot,
    depth: 0
  }];
  const visited = new Set();
  while (queue.length > 0) {
    const current = queue.shift();
    let resolved;
    try {
      resolved = path.resolve(current.dirPath);
      const key = process.platform === "win32" ? resolved.toLowerCase() : resolved;
      if (visited.has(key)) continue;
      visited.add(key);
      if (!fs.statSync(resolved).isDirectory()) continue;
    } catch (_) {
      continue;
    }
    if (path.basename(resolved).toLowerCase() === "mods" && isLikelyIntegratedModsRoot(resolved, {
      allowNamelessRoot: false
    })) {
      return resolved;
    }
    if (current.depth >= maxDepth) continue;
    let children = [];
    try {
      children = fs.readdirSync(resolved, {
        withFileTypes: true
      }).filter(entry => entry.isDirectory() && !entry.name.startsWith("."));
    } catch (_) {
      continue;
    }
    children.sort((left, right) => {
      const leftIsMods = left.name.toLowerCase() === "mods";
      const rightIsMods = right.name.toLowerCase() === "mods";
      if (leftIsMods !== rightIsMods) return leftIsMods ? -1 : 1;
      return left.name.localeCompare(right.name, "zh");
    });
    for (const child of children) {
      queue.push({
        dirPath: path.join(resolved, child.name),
        depth: current.depth + 1
      });
    }
  }
  return null;
}
function getIntegratedModsPackageStats(sourceRoot) {
  const sourceModsDir = findIntegratedModsDir(sourceRoot);
  if (!sourceModsDir) return null;
  try {
    const characterDirs = fs.readdirSync(sourceModsDir, {
      withFileTypes: true
    }).filter(entry => entry.isDirectory() && !entry.name.startsWith("."));
    let modCount = 0;
    let totalItems = 0;
    const affectedCharacters = [];
    for (const characterDir of characterDirs) {
      const sourceCharacterDir = path.join(sourceModsDir, characterDir.name);
      const childEntries = fs.readdirSync(sourceCharacterDir, {
        withFileTypes: true
      });
      let characterHasContent = false;
      for (const entry of childEntries) {
        if (entry.name.startsWith(".")) continue;
        const sourcePath = path.join(sourceCharacterDir, entry.name);
        if (entry.isDirectory() && systemFiles.directoryHasAnyFile(sourcePath)) {
          modCount++;
          totalItems++;
          characterHasContent = true;
        } else if (entry.isFile()) {
          totalItems++;
          characterHasContent = true;
        }
      }
      if (characterHasContent) affectedCharacters.push(characterDir.name);
    }
    return {
      sourceModsDir,
      characterCount: affectedCharacters.length,
      modCount,
      totalItems: Math.max(totalItems, modCount),
      affectedCharacters
    };
  } catch (_) {
    return null;
  }
}
async function buildIntegratedCopyPlan(sourceModsDir, targetModsDir, gameId2 = gamesSettings.getActiveGameScopeId()) {
  const sourceEntries = await fs.promises.readdir(sourceModsDir, {
    withFileTypes: true
  });
  const characterDirs = sourceEntries.filter(entry => entry.isDirectory() && !entry.name.startsWith("."));
  const plan = [];
  const affectedCharacters = new Set();
  for (const characterDir of characterDirs) {
    const canonicalCharacterName = charactersDirectories.getCanonicalCharacterConfigKey(characterDir.name, gameId2);
    const sourceCharacterDir = path.join(sourceModsDir, characterDir.name);
    // Arknights packages are unpacked beside the library and filed by what they hold.
    const targetCharacterDir = gameId2 === "arknights" ? path.join(targetModsDir, require("../games/arknights/layout.cjs").INCOMING, canonicalCharacterName) : path.join(targetModsDir, canonicalCharacterName);
    const childEntries = await fs.promises.readdir(sourceCharacterDir, {
      withFileTypes: true
    });
    let characterHasContent = false;
    for (const entry of childEntries) {
      if (entry.name.startsWith(".")) continue;
      const sourcePath = path.join(sourceCharacterDir, entry.name);
      const targetName = entry.isDirectory() && (gameId2 === "arknights" || charactersHidden.isCharacterHidden(canonicalCharacterName, gameId2)) && !/^DISABLED_/i.test(entry.name) ? `DISABLED_${entry.name.replace(/^DISABLE_/i, "")}` : entry.name;
      const targetPath = path.join(targetCharacterDir, targetName);
      const label = canonicalCharacterName === characterDir.name ? `${canonicalCharacterName} / ${entry.name}` : `${characterDir.name} -> ${canonicalCharacterName} / ${entry.name}`;
      if (entry.isDirectory()) {
        if (!systemFiles.directoryHasAnyFile(sourcePath)) continue;
        plan.push({
          characterName: canonicalCharacterName,
          modName: entry.name,
          label,
          sourcePath,
          targetPath,
          sourceIsDirectory: true,
          countsAsMod: true
        });
        characterHasContent = true;
      } else if (entry.isFile()) {
        plan.push({
          characterName: canonicalCharacterName,
          modName: entry.name,
          label,
          sourcePath,
          targetPath,
          sourceIsDirectory: false,
          countsAsMod: false
        });
        characterHasContent = true;
      }
    }
    if (characterHasContent) affectedCharacters.add(canonicalCharacterName);
  }
  return {
    plan,
    affectedCharacters: Array.from(affectedCharacters)
  };
}
async function moveIntegratedModsToCurrentMods(sourceModsDir, targetModsDir, {
  onProgress = null,
  gameId: gameId2 = gamesSettings.getActiveGameScopeId(),
  appearanceRequest = null,
  loader = appearanceRequest?.loader ?? "",
  appearanceCharacterName = ""
} = {}) {
  const route = loader ? importTargets.resolve(gameId2, loader) : null;
  if (route) {
    if (!route.root) throw Error(i18n.t("backend.imports.integrated.modsPathMissing"));
    targetModsDir = route.root;
  }
  const {
    plan,
    affectedCharacters
  } = await buildIntegratedCopyPlan(sourceModsDir, targetModsDir, gameId2);
  // Preflight every destination before installing the first item. Old interrupted
  // replacement folders can contain the only copy of edited scripts.
  if (route) importTargets.checkMembers(route, plan.map(item => item.sourcePath));
  const targets = new Set();
  for (const item of plan) {
    stage.checkDestination(item.targetPath);
    const target = path.join(path.dirname(item.targetPath), path.basename(item.targetPath).replace(/^DISABLED_/i, "")).toLowerCase();
    if (targets.has(target)) throw Error(i18n.t("backend.ipc.mods.targetNameExists", { newName: item.modName }));
    targets.add(target);
  }
  let movedFiles = 0;
  let modCount = 0;
  const installedModDirs = [], primaryModDirs = [];
  const totalItems = Math.max(1, plan.length);
  const requestedCharacterKey = appearanceCharacterName ? charactersCatalog.normalizeCharacterFolderKey(charactersDirectories.getCanonicalCharacterConfigKey(appearanceCharacterName, gameId2)) : "";
  if (onProgress) {
    onProgress({
      current: 0,
      total: totalItems,
      modName: i18n.t("backend.imports.integrated.preparingPackage"),
      integratedPackage: true
    });
  }
  for (let index = 0; index < plan.length; index++) {
    const item = plan[index];
    if (onProgress) {
      onProgress({
        current: index,
        total: totalItems,
        modName: item.label,
        integratedPackage: true
      });
    }
    const adopted = await stage.copyPackage(item.sourcePath, item.targetPath, targetModsDir, { gameId: gameId2, characterName: item.characterName, loader });
    movedFiles += item.sourceIsDirectory ? systemFiles.countFilesInPath(adopted?.targetPath || item.targetPath) : 1;
    if (adopted && item.countsAsMod) {
      installedModDirs.push(adopted.targetPath);
      modCount++;
    } else if (item.countsAsMod && systemFiles.directoryHasAnyFile(item.targetPath)) {
      try {
        const useRequestedAppearance = !!appearanceRequest && !!requestedCharacterKey && charactersCatalog.normalizeCharacterFolderKey(item.characterName) === requestedCharacterKey;
        modsAppearance.assignInstalledModAppearance({
          characterName: item.characterName,
          modName: item.modName.replace(/^DISABLED_/i, ""),
          modDir: item.targetPath,
          requested: useRequestedAppearance ? appearanceRequest : null,
          gameId: gameId2,
          source: useRequestedAppearance ? "explicit-integrated" : "integrated-import"
        });
      } catch (error) {
        coreLogger.logger.warn(`[IntegratedPackage] Failed to classify ${item.label}: ${error?.message || error}`);
      }
      installedModDirs.push(item.targetPath);
      primaryModDirs.push(item.targetPath);
      modCount++;
    }
    if (onProgress) {
      onProgress({
        current: index + 1,
        total: totalItems,
        modName: item.label,
        integratedPackage: true
      });
    }
  }
  return {
    movedFiles,
    copiedFiles: movedFiles,
    modCount,
    characterCount: affectedCharacters.length,
    affectedCharacters,
    installedModDirs,
    primaryModDirs,
    totalItems
  };
}
async function installIntegratedModsPackageIfPresent(sourceRoot, {
  onProgress = null,
  gameId: gameId2 = gamesSettings.getActiveGameScopeId(),
  appearanceRequest = null,
  loader = appearanceRequest?.loader ?? "",
  appearanceCharacterName = ""
} = {}) {
  const sourceModsDir = findIntegratedModsDir(sourceRoot);
  if (!sourceModsDir) return null;
  const route = loader ? importTargets.resolve(gameId2, loader) : null;
  const modsPathStatus = route?.other ? { ok: true, modsPath: route.root } : gamesSettings.getModsPathStatus({
    requireExisting: false,
    gameId: gameId2
  });
  if (!modsPathStatus.ok) {
    throw new Error(modsPathStatus.error || i18n.t("backend.imports.integrated.modsPathMissing"));
  }
  const targetModsDir = modsPathStatus.modsPath;
  if (systemPaths.isSameResolvedPath(sourceModsDir, targetModsDir)) {
    return {
      success: true,
      integratedPackage: true,
      skippedSelfCopy: true,
      sourceModsDir,
      targetModsDir,
      modMode: "integrated",
      modName: "整合包",
      characterName: "__all__",
      characterCount: 0,
      modCount: 0,
      movedFiles: 0,
      copiedFiles: 0,
      totalItems: 0,
      installedModDirs: []
    };
  }
  if (!route?.other) systemWindows.probeWritableDirectory(targetModsDir, i18n.t("backend.paths.modsDirectory"));
  systemFiles.assertDirectoryHasAnyFile(sourceModsDir, "Integrated Mods package");
  const moveResult = await moveIntegratedModsToCurrentMods(sourceModsDir, targetModsDir, {
    onProgress,
    gameId: gameId2,
    loader,
    appearanceRequest,
    appearanceCharacterName
  });
  if (moveResult.modCount <= 0 || moveResult.movedFiles <= 0) {
    throw new Error(i18n.t("backend.imports.integrated.integratedContentEmpty"));
  }
  if (gameId2 === "arknights") {
    const installed = [];
    moveResult.skippedVersions = [];
    for (const modDir of moveResult.primaryModDirs) await require("../games/arknights/service.cjs").prepareImportedMod(modDir, installed, moveResult.skippedVersions);
    moveResult.skipped = !installed.length;
    moveResult.modCount += installed.length - moveResult.primaryModDirs.length;
    moveResult.primaryModDirs = installed;
    moveResult.installedModDirs = installed;
    moveResult.versions = require("../games/arknights/service.cjs").describeVersions(installed);
  }
  modsConflicts.clearConflictCache();
  desktopNotifications.notifyAllModWindowsChanged("__all__", { gameId: gameId2 });
  coreLogger.logger.info(`[IntegratedPackage] Installed Mods package: source=${sourceModsDir}, target=${targetModsDir}, characters=${moveResult.characterCount}, mods=${moveResult.modCount}, movedFiles=${moveResult.movedFiles}`);
  return {
    success: true,
    integratedPackage: true,
    modMode: "integrated",
    modName: "整合包",
    characterName: "__all__",
    sourceModsDir,
    targetModsDir,
    ...moveResult
  };
}
