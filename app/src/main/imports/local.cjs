"use strict";

const i18n = require("../../shared/i18n/core.cjs");
module.exports = {
  registerIpc,
  getAvailableModFolderName,
  installMultipleModsFromRootAsync,
  importModFromLocalPath
};
const electron = require("electron");
const path = require("path");
const fs = require("fs");
const archivesDisguised = require("../archives/disguised.cjs");
const archivesExtract = require("../archives/extract.cjs");
const archivesNames = require("../archives/names.cjs");
const charactersOrganization = require("../characters/organization.cjs");
const charactersSkins = require("../characters/skins.cjs");
const coreLogger = require("../core/logger.cjs");
const desktopNotifications = require("../desktop/notifications.cjs");
const gamesEnvironment = require("../games/environment.cjs");
const gamesNevernessLoader = require("../games/neverness/loader.cjs");
const gamesSettings = require("../games/settings.cjs");
const importsBatchScan = require("./batch-scan.cjs");
const importsIntegrated = require("./integrated.cjs");
const modsAppearance = require("../mods/appearance.cjs");
const modsSourceLinks = require("../mods/source-links.cjs");
const stage = require("./stage.cjs");
const targets = require("./target.cjs");
const modsConflicts = require("../mods/conflicts.cjs");
const modsNevernessPaks = require("../games/neverness/paks.cjs");
const overlayKeypress = require("../overlay/keypress.cjs");
const persistService = require("../persist/service.cjs");
const persistTracking = require("../persist/tracking.cjs");
const systemFiles = require("../system/files.cjs");
const systemWindows = require("../system/windows.cjs");
function getAvailableModFolderName(characterPath, preferredName) {
  const baseName = charactersSkins.assertSafeAppearancePathSegment(String(preferredName || "Mod").trim() || "Mod", i18n.t("backend.validation.modName"));
  for (let index = 0; index < 1e3; index++) {
    const candidateName = index === 0 ? baseName : `${baseName} (${index})`;
    const enabledPath = path.join(characterPath, candidateName);
    const disabledPath = path.join(characterPath, `DISABLED_${candidateName}`);
    if (!fs.existsSync(enabledPath) && !fs.existsSync(disabledPath)) {
      return {
        name: candidateName,
        path: enabledPath,
        duplicate: index > 0,
        duplicateOf: baseName
      };
    }
  }
  throw new Error(i18n.t("backend.imports.local.tooManyDuplicateMods", {
    baseName
  }));
}
function listMultiModChildren(sourceRoot) {
  const stats = importsBatchScan.getMultiModPackageStats(sourceRoot);
  if (!stats.candidate) return [];
  try {
    return fs.readdirSync(sourceRoot, {
      withFileTypes: true
    }).filter(entry => entry.isDirectory() && !entry.name.startsWith(".")).map(entry => ({
      name: entry.name.replace(/^DISABLED_/i, "") || "Mod",
      sourcePath: path.join(sourceRoot, entry.name)
    })).filter(entry => systemFiles.directoryHasAnyFile(entry.sourcePath));
  } catch (_) {
    return [];
  }
}
async function installMultipleModsFromRootAsync(sourceRoot, characterPath, gameId, characterName, loader = "") {
  const target = targets.resolve(gameId, loader);
  if (target.other) characterPath = targets.character(target, characterName).characterPath;
  const children = listMultiModChildren(sourceRoot);
  if (children.length < 2) {
    throw new Error(i18n.t("backend.imports.local.multipleModInstallRequiresAtLeastTwoNonEmptyFolders"));
  }
  targets.checkMembers(target, children.map(child => child.sourcePath));
  const installed = [];
  for (const child of children) {
    const availableTarget = getAvailableModFolderName(characterPath, child.name);
    const adopted = await stage.copyPackage(child.sourcePath, availableTarget.path, target.root, { gameId, characterName, loader });
    installed.push({
      modName: path.basename(availableTarget.path),
      sourcePath: child.sourcePath,
      targetPath: availableTarget.path,
      duplicate: availableTarget.duplicate,
      duplicateOf: availableTarget.duplicateOf,
      ...adopted
    });
  }
  return installed;
}
async function importModFromLocalPath(options = {}) {
  const result = await installFromLocalPath(options);
  if (result?.success) modsSourceLinks.recordSourceUrl(options.filePath, result.installedModDirs || result.targetPath);
  return result;
}
async function installFromLocalPath({
  characterName,
  filePath,
  modInfo = {},
  loader = modInfo.loader ?? "",
  gameIdOverride = null,
  allowDuplicateRename = false,
  installAsIntegratedPackage = false,
  appearanceSectionId = null,
  characterSkinId = null
}) {
  let targetPath = null, work;
  try {
    const gameId2 = gameIdOverride || gamesSettings.getActiveGameScopeId();
    const target = targets.resolve(gameId2, loader);
    const appearanceRequest = {
      ...modInfo,
      ...(appearanceSectionId ? {
        appearanceSectionId
      } : {}),
      ...(characterSkinId ? {
        characterSkinId
      } : {})
    };
    if (gamesNevernessLoader.isNevernessGame(gameId2)) {
      const pakDetection = await modsNevernessPaks.detectNevernessDx12PakSource(filePath);
      if (pakDetection.isPak) {
        gamesNevernessLoader.setNevernessModMode("dx12");
        return await modsNevernessPaks.importNevernessDx12PakMod(characterName, filePath, appearanceRequest, {
          allowDuplicateRename,
          gameId: gameId2
        });
      }
      gamesNevernessLoader.setNevernessModMode("nemi");
    }
    charactersOrganization.organizeLegacyCharacterFoldersIfNeeded(gameId2);
    const installTarget = targets.character(target, characterName);
    let canonicalCharacterName = installTarget.characterName || characterName;
    const charPath = installTarget.characterPath;
    if (!charPath) {
      return {
        error: i18n.t("backend.imports.local.characterFolderNotFound")
      };
    }
    const cleanModName = charactersSkins.assertSafeAppearancePathSegment(String(modInfo.name || archivesNames.getModArchiveName(filePath)).trim().replace(gameId2 === "arknights" ? /^DISABLED?_/i : /^DISABLED_/i, ""), i18n.t("backend.validation.modName"));
    const availableTarget = getAvailableModFolderName(charPath, cleanModName);
    work = stage.create(target.other ? target.root : gamesSettings.getModsPath(gameId2));
    targetPath = work.payload;
    const disabledPath = path.join(charPath, `DISABLED_${cleanModName}`);
    if ((!loader || !installAsIntegratedPackage) && !allowDuplicateRename && (fs.existsSync(path.join(charPath, cleanModName)) || fs.existsSync(disabledPath))) {
      return {
        error: i18n.t("backend.imports.local.modWithThisNameAlreadyExists")
      };
    }
    coreLogger.logger.info(`Adding mod: ${availableTarget.name} to ${canonicalCharacterName}`);
    coreLogger.logger.info(`Source file: ${filePath}`);
    const ext = path.extname(filePath).toLowerCase();
    const sourceStat = await fs.promises.stat(filePath);
    const disguised = sourceStat.isFile() && (typeof modInfo?.disguised === "boolean" ? modInfo.disguised : await archivesDisguised.isDisguisedMp4Async(filePath));
    if (disguised) {
      coreLogger.logger.info("[Disguise] Detected disguised MP4 mod, extracting with decryption...");
      const realModName = await archivesDisguised.extractDisguisedMp4(filePath, targetPath);
      coreLogger.logger.info(`[Disguise] realModName="${realModName}", cleanModName="${availableTarget.name}", targetPath="${targetPath}"`);
      if (realModName && realModName !== availableTarget.name) {
        const realTarget = getAvailableModFolderName(charPath, realModName);
        const realTargetPath = realTarget.path;
        const realDisabledPath = path.join(charPath, `DISABLED_${realModName}`);
        coreLogger.logger.info(`[Disguise] Checking rename: realTargetPath="${realTargetPath}" exists=${fs.existsSync(realTargetPath)}, disabledExists=${fs.existsSync(realDisabledPath)}`);
        if (allowDuplicateRename || !fs.existsSync(realTargetPath) && !fs.existsSync(realDisabledPath)) {
          Object.assign(availableTarget, realTarget);
        } else {
          coreLogger.logger.info(`[Disguise] Real name "${realModName}" already exists, keeping "${cleanModName}"`);
        }
      } else if (!realModName) {
        coreLogger.logger.warn("[Disguise] No real mod name detected from inner ZIP — folder will keep numeric name");
      }
    } else if (gameId2 === "arknights" && sourceStat.isFile() && require("../games/arknights/files.cjs").BUNDLES.has(ext)) {
      await fs.promises.mkdir(targetPath, { recursive: true });
      await fs.promises.copyFile(filePath, path.join(targetPath, path.basename(filePath)));
    } else if (ext === ".zip") {
      coreLogger.logger.info("Extracting ZIP file with external archive tool");
      await archivesExtract.extractArchiveWithExternalTool(filePath, targetPath);
    } else if (ext === ".rar" || ext === ".7z") {
      coreLogger.logger.info(`Extracting ${ext.toUpperCase()} file with 7zip`);
      await archivesExtract.extractArchiveWithExternalTool(filePath, targetPath);
    } else if (ext === ".mp4") {
      return {
        error: i18n.t("backend.imports.local.videoNotDisguisedArchive")
      };
    } else if (sourceStat.isDirectory()) {
      coreLogger.logger.info("Copying directory");
      await fs.promises.cp(filePath, targetPath, {
        recursive: true
      });
    } else {
      return {
        error: i18n.t("backend.imports.local.unsupportedFileFormatPleaseUseZipRar7zOrDisguisedMP4")
      };
    }
    if (installAsIntegratedPackage) {
      const integratedResult = await importsIntegrated.installIntegratedModsPackageIfPresent(targetPath, {
        gameId: gameId2,
        loader,
        appearanceRequest,
        appearanceCharacterName: canonicalCharacterName
      });
      if (integratedResult?.success) {
        targetPath = null;
        try {
          const env = gamesEnvironment.resolveActiveGameEnvRoot(gameId2);
          if (integratedResult.primaryModDirs?.length && env?.root && persistTracking.isPersistBridgeEnabled(gameId2)) {
            await persistService.prepare(gameId2, { dirs: integratedResult.primaryModDirs });
          }
          if (integratedResult.primaryModDirs?.length && gameId2 === gamesSettings.getActiveGameScopeId()) await overlayKeypress.ensureKeypressBridgeForActiveGame();
        } catch (e) {
          coreLogger.logger.warn("Failed to refresh persist bridge after adding integrated package:", e?.message || e);
        }
        return {
          ...integratedResult,
          gameId: gameId2
        };
      }
      if (loader) throw Error(i18n.t("backend.imports.batch.integratedStructureMissing"));
    }
    systemFiles.assertDirectoryHasAnyFile(targetPath, "Mod import");
    const adopted = stage.publish(targetPath, availableTarget.path, { gameId: gameId2, characterName: canonicalCharacterName, loader });
    if (adopted) {
      desktopNotifications.notifyCharacterListChanged(canonicalCharacterName, { gameId: gameId2, modName: adopted.modName, reason: "mod-import" });
      return { success: true, ...adopted, characterName: canonicalCharacterName, renamedDueToDuplicate: adopted.modName !== availableTarget.name, duplicateOf: null };
    }
    targetPath = availableTarget.path;
    try {
      const env = gamesEnvironment.resolveActiveGameEnvRoot(gameId2);
      if (env?.root && persistTracking.isPersistBridgeEnabled(gameId2)) {
        await persistService.prepare(gameId2, { dirs: [targetPath] });
      }
      if (gameId2 === gamesSettings.getActiveGameScopeId()) await overlayKeypress.ensureKeypressBridgeForActiveGame();
    } catch (e) {
      coreLogger.logger.warn("Failed to refresh persist bridge after adding mod:", e?.message || e);
    }
    const appearance = modsAppearance.assignInstalledModAppearance({
      characterName: canonicalCharacterName,
      modName: path.basename(targetPath),
      modDir: targetPath,
      requested: appearanceRequest,
      gameId: gameId2,
      source: modsAppearance.extractRequestedAppearanceTarget(appearanceRequest).sectionId || modsAppearance.extractRequestedAppearanceTarget(appearanceRequest).skinId ? "explicit-install" : "name-match"
    });
    const parts = [];
    const skippedVersions = [];
    let versions = null;
    if (gameId2 === "arknights") {
      targetPath = await require("../games/arknights/service.cjs").prepareImportedMod(targetPath, parts, skippedVersions);
      versions = require("../games/arknights/service.cjs").describeVersions(parts);
      if (!versions.length) return { success: true, skipped: true, modMode: "m4a", modCount: 0,
        characterName: canonicalCharacterName, modName: cleanModName, installedModDirs: [], versions, skippedVersions };
      canonicalCharacterName = versions[0].characterName;
    }
    modsConflicts.clearConflictCache(canonicalCharacterName, gameId2);
    desktopNotifications.notifyCharacterListChanged(canonicalCharacterName, {
      gameId: gameId2,
      modName: versions?.[0].modName || path.basename(targetPath),
      ...(versions ? { fullRefresh: true } : {}),
      reason: "mod-import"
    });
    return {
      success: true,
      modMode: gameId2 === "arknights" ? "m4a" : "d3d",
      ...(parts.length > 1 ? { installedModDirs: parts, multipleMods: true, modCount: parts.length,
        installedMods: versions.map(version => version.modName) } : {}),
      ...(versions ? { versions, skippedVersions } : {}),
      characterName: canonicalCharacterName,
      modName: versions?.[0].modName || path.basename(targetPath).replace(/^DISABLED_/, ""),
      targetPath,
      appearanceSectionId: appearance.sectionId,
      renamedDueToDuplicate: availableTarget.duplicate,
      duplicateOf: availableTarget.duplicate ? availableTarget.duplicateOf : null
    };
  } catch (error) {
    coreLogger.logger.error("add-mod error:", error);
    return {
      error: systemWindows.formatWindowsFileOperationError(error, {
        path: targetPath,
        operation: "add-mod"
      })
    };
  } finally { work?.close(); }
}
function registerIpc() {
  electron.ipcMain.handle("add-mod", async (_, payload) => importModFromLocalPath(payload || {}));
}
