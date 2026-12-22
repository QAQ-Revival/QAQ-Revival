"use strict";

const i18n = require("../../shared/i18n/core.cjs");
const electron = require("electron");
const path = require("path");
const fs = require("fs");
const archivesDisguised = require("../archives/disguised.cjs");
const archivesExtract = require("../archives/extract.cjs");
const archivesTemp = require("../archives/temp.cjs");
const charactersDirectories = require("../characters/directories.cjs");
const charactersOrganization = require("../characters/organization.cjs");
const charactersSkins = require("../characters/skins.cjs");
const coreLogger = require("../core/logger.cjs");
const desktopNotifications = require("../desktop/notifications.cjs");
const desktopWindows = require("../desktop/windows.cjs");
const gamesEnvironment = require("../games/environment.cjs");
const gamesNevernessLoader = require("../games/neverness/loader.cjs");
const gamesSettings = require("../games/settings.cjs");
const importsBatchScan = require("./batch-scan.cjs");
const importsIntegrated = require("./integrated.cjs");
const importsLocal = require("./local.cjs");
const importsSharedNamespaces = require("./shared-namespaces.cjs");
const installManaged = require("../install/managed.cjs");
const installPaths = require("../install/paths.cjs");
const modsAppearance = require("../mods/appearance.cjs");
const stage = require("./stage.cjs");
const targets = require("./target.cjs");
const modsConflicts = require("../mods/conflicts.cjs");
const modsSourceLinks = require("../mods/source-links.cjs");
const modsNevernessPaks = require("../games/neverness/paks.cjs");
const overlayKeypress = require("../overlay/keypress.cjs");
const persistService = require("../persist/service.cjs");
const persistTracking = require("../persist/tracking.cjs");
const systemFiles = require("../system/files.cjs");
const systemPaths = require("../system/paths.cjs");
const systemWindows = require("../system/windows.cjs");
const preparedFolders = new Set();
const unlocked = new Map();
async function extractBatchArchive(file, folder, password) {
  const extract = value => archivesExtract.extractArchiveWithExternalTool(file, folder, { purpose: "batch", password: value });
  let used = password;
  try {
    await extract(password);
  } catch (error) {
    if (password || error.code !== "ARCHIVE_PASSWORD") throw error;
    const hints = await require("../archives/hints.cjs").supplied(file).catch(() => []);
    for (const hint of hints) {
      try {
        // Never carry files from a partially extracted attempt into a retry.
        await fs.promises.rm(folder, { recursive: true, force: true });
        await extract(hint);
        used = hint;
        break;
      } catch (retry) {
        if (retry.code !== "ARCHIVE_PASSWORD") throw retry;
      }
    }
    if (!used) throw error;
  }
  coreLogger.logger.event("import", i18n.t("settings.logs.unlock") + " · " + path.basename(file), {
    file, folder, password: used || undefined, supplied: used ? (password ? "manual" : "hint") : undefined,
  });
  if (used) {
    unlocked.set(folder, { file, password: used });
    setTimeout(() => unlocked.delete(folder), 3600000).unref();
  }
}
function registerIpc() {
  electron.ipcMain.handle("batch:scan-folder", async () => {
    try {
      const result = await electron.dialog.showOpenDialog(desktopWindows.mainWindowRef, {
        title: i18n.t("backend.imports.batch.chooseSourceFolder"),
        properties: ["openDirectory"]
      });
      if (result.canceled || !result.filePaths[0]) return {
        canceled: true
      };
      const folderPath = result.filePaths[0];
      const rootPlanItem = importsBatchScan.batchDirectoryPlanItem(folderPath);
      if (rootPlanItem) {
        return {
          folderPath,
          items: [rootPlanItem]
        };
      }
      const items = [];
      const entries = await fs.promises.readdir(folderPath, {
        withFileTypes: true
      });
      for (const entry of entries) {
        const entryPath = path.join(folderPath, entry.name);
        const managedItem = installManaged.buildManagedDropScanItem(entryPath);
        if (managedItem) {
          importsBatchScan.pushBatchItem(items, managedItem);
          continue;
        }
        if (entry.isDirectory()) {
          const integratedPackageItem = importsBatchScan.batchIntegratedPackageItem(entryPath);
          if (integratedPackageItem) {
            importsBatchScan.pushBatchItem(items, integratedPackageItem);
          } else if (importsBatchScan.batchIsModFolder(entryPath)) {
            importsBatchScan.pushBatchItem(items, importsBatchScan.batchDirectoryPlanItem(entryPath) || importsBatchScan.createBatchFolderItem(entryPath));
          } else {
            const innerItems = [];
            const foundInner = await importsBatchScan.batchScanDirAsync(entryPath, innerItems);
            if (foundInner) {
              items.push(...innerItems);
            } else {
              items.push(importsBatchScan.createBatchFolderItem(entryPath));
            }
          }
        } else if (entry.isFile()) {
          const item = await importsBatchScan.batchArchiveItemAsync(entryPath, true);
          const loosePakItem = item ? null : importsBatchScan.batchLoosePakItem(entryPath);
          importsBatchScan.pushBatchItem(items, item || loosePakItem);
        }
      }
      return {
        folderPath,
        items
      };
    } catch (error) {
      return {
        error: error.message
      };
    }
  });
  electron.ipcMain.handle("batch:select-files", async (_, options = {}) => {
    try {
      const title = typeof options?.title === "string" && options.title.trim() ? options.title.trim() : i18n.t("backend.imports.batch.chooseModFiles");
      const buttonLabel = typeof options?.buttonLabel === "string" && options.buttonLabel.trim() ? options.buttonLabel.trim() : i18n.t("backend.fixes.service.selectPrefix");
      const filterName = typeof options?.filterName === "string" && options.filterName.trim() ? options.filterName.trim() : i18n.t("backend.imports.batch.modFileFilter");
      const result = await electron.dialog.showOpenDialog(desktopWindows.mainWindowRef, {
        title,
        properties: ["openFile", "multiSelections"],
        filters: [{
          name: filterName,
          extensions: ["zip", "rar", "7z", "exe", "mp4", ...(gamesSettings.getActiveGameScopeId() === "arknights" ? ["ab", "bundle", "unity3d"] : [])]
        }, {
          name: i18n.t("backend.imports.batch.allFiles"),
          extensions: ["*"]
        }],
        buttonLabel
      });
      if (result.canceled || !result.filePaths.length) return {
        canceled: true
      };
      return {
        filePaths: result.filePaths,
        items: await importsBatchScan.scanBatchPathsAsync(result.filePaths)
      };
    } catch (error) {
      return {
        error: error.message,
        items: []
      };
    }
  });
  electron.ipcMain.handle("batch:scan-paths", async (_, {
    paths
  }) => {
    try {
      return {
        items: await importsBatchScan.scanBatchPathsAsync(paths)
      };
    } catch (error) {
      return {
        error: error.message,
        items: []
      };
    }
  });
  electron.ipcMain.handle("batch:decrypt-all", async (event, {
    items, passwords
  }) => {
    const results = [];
    const total = Array.isArray(items) ? items.length : 0;
    for (let idx = 0; idx < total; idx++) {
      const item = items[idx];
      const password = typeof passwords?.[idx] === "string" ? passwords[idx] : undefined;
      let tmpDir = null;
      try {
        const filePath = item.path;
        const ext = path.extname(filePath).toLowerCase();
        const sourceStat = fs.statSync(filePath);
        const installContentType = installPaths.normalizeManagedInstallContentType(item.installContentType);
        if (installContentType !== "mod") {
          const target = installManaged.describeManagedInstallTarget(installContentType, item.targetGameId, item.importerName);
          const managedResult = {
            originalPath: filePath,
            tempPath: null,
            realName: item.name || path.basename(filePath, ext),
            success: true,
            installContentType,
            targetGameId: target.gameId,
            importerName: item.importerName || target.importerName || "",
            managedTargetPath: target.targetPath || "",
            managedTargetLabel: target.label || "",
            managedTargetError: target.error || ""
          };
          event.sender.send("batch:decrypt-progress", {
            idx,
            total,
            status: "done",
            realName: managedResult.realName,
            installContentType,
            managedTargetLabel: managedResult.managedTargetLabel,
            managedTargetError: managedResult.managedTargetError
          });
          results.push(managedResult);
          continue;
        }
        const disguised = sourceStat.isFile() && (typeof item.disguised === "boolean" ? item.disguised : await archivesDisguised.isDisguisedMp4Async(filePath));
        let realName = null;
        if (sourceStat.isFile() && importsBatchScan.isLargeArchiveForExternalExtraction(filePath, sourceStat)) {
          const message = importsBatchScan.formatLargeArchiveExternalExtractMessage(filePath);
          coreLogger.logger.info(`[batch:decrypt-all] Large archive requires external extraction: ${filePath}`);
          event.sender.send("batch:decrypt-progress", {
            idx,
            total,
            status: "error",
            code: "LARGE_ARCHIVE_EXTERNAL_EXTRACT",
            error: message
          });
          results.push({
            originalPath: filePath,
            tempPath: null,
            realName: item.name,
            success: false,
            code: "LARGE_ARCHIVE_EXTERNAL_EXTRACT",
            largeArchive: true,
            error: message
          });
          continue;
        }
        if (sourceStat.isDirectory()) {
          const integratedStats2 = importsIntegrated.getIntegratedModsPackageStats(filePath);
          const forcedIntegratedPackage2 = !!(item.forceIntegratedPackage || item.expectedIntegratedPackage || item.installAsIntegratedPackage || item.importMode === "integrated");
          const integratedPackageCandidate2 = forcedIntegratedPackage2 || !!item.integratedPackageCandidate || !!integratedStats2;
          const integratedPackageAmbiguous2 = !!(!forcedIntegratedPackage2 && (item.integratedPackageAmbiguous || integratedStats2 && importsBatchScan.isAmbiguousIntegratedModsSource(filePath, integratedStats2.sourceModsDir)));
          const multiModStats2 = integratedPackageCandidate2 ? {
            candidate: false,
            count: 0,
            names: []
          } : importsBatchScan.getMultiModPackageStats(filePath);
          event.sender.send("batch:decrypt-progress", {
            idx,
            total,
            status: "done",
            realName: item.name,
            integratedPackageCandidate: integratedPackageCandidate2,
            integratedPackageAmbiguous: integratedPackageAmbiguous2,
            forceIntegratedPackage: forcedIntegratedPackage2,
            integratedPackageTotalItems: integratedStats2?.totalItems || 0,
            integratedPackageModCount: integratedStats2?.modCount || 0,
            integratedPackageCharacterCount: integratedStats2?.characterCount || 0,
            multiModCandidate: !!multiModStats2.candidate,
            multiModCount: multiModStats2.count || 0,
            multiModNames: multiModStats2.names || [],
            skippedDirectoryCopy: true
          });
          results.push({
            originalPath: filePath,
            tempPath: null,
            realName: item.name,
            success: true,
            integratedPackageCandidate: integratedPackageCandidate2,
            integratedPackageAmbiguous: integratedPackageAmbiguous2,
            forceIntegratedPackage: forcedIntegratedPackage2,
            integratedPackageTotalItems: integratedStats2?.totalItems || 0,
            integratedPackageModCount: integratedStats2?.modCount || 0,
            integratedPackageCharacterCount: integratedStats2?.characterCount || 0,
            multiModCandidate: !!multiModStats2.candidate,
            multiModCount: multiModStats2.count || 0,
            multiModNames: multiModStats2.names || [],
            skippedDirectoryCopy: true
          });
          continue;
        }
        tmpDir = archivesTemp.ensureTempRootNearPath(filePath, `.qaqm-batch-${Date.now()}-${idx}`);
        if (disguised) {
          event.sender.send("batch:decrypt-progress", {
            idx,
            total,
            status: "running",
            stage: "prepare",
            message: i18n.t("backend.imports.batch.preparingVideoDecryption")
          });
          const innerZipName = await archivesDisguised.extractDisguisedMp4(filePath, tmpDir, {
            onProgress: progress => {
              event.sender.send("batch:decrypt-progress", {
                idx,
                total,
                status: progress?.status === "done" ? "running" : progress?.status || "running",
                stage: progress?.stage || "",
                message: progress?.message || i18n.t("backend.imports.batch.decryptingVideo"),
                currentBytes: progress?.currentBytes || 0,
                totalBytes: progress?.totalBytes || 0
              });
            }
          });
          realName = innerZipName || null;
        } else if (sourceStat.isFile() && ext === ".mp4") {
          coreLogger.logger.info(`[batch:decrypt-all] Skipped plain MP4: ${filePath}`);
          if (tmpDir) try {
            fs.rmSync(tmpDir, {
              recursive: true,
              force: true
            });
          } catch (_) {}
          event.sender.send("batch:decrypt-progress", {
            idx,
            total,
            status: "skipped",
            reason: "plain-mp4"
          });
          results.push({
            originalPath: filePath,
            tempPath: null,
            realName: item.name,
            success: false,
            skipped: true,
            reason: "plain-mp4"
          });
          continue;
        } else if (gamesSettings.getActiveGameScopeId() === "arknights" && require("../games/arknights/files.cjs").BUNDLES.has(ext)) {
          await fs.promises.copyFile(filePath, path.join(tmpDir, path.basename(filePath)));
        } else if (ext === ".zip") {
          event.sender.send("batch:decrypt-progress", {
            idx,
            total,
            status: "running",
            stage: "extract-zip",
            message: i18n.t("backend.imports.batch.extractingZip")
          });
          await extractBatchArchive(filePath, tmpDir, password);
        } else if ([".rar", ".7z", ".exe"].includes(ext)) {
          event.sender.send("batch:decrypt-progress", {
            idx,
            total,
            status: "running",
            stage: "extract-archive",
            message: i18n.t("backend.imports.batch.extractingArchive")
          });
          await extractBatchArchive(filePath, tmpDir, password);
        } else {
          throw new Error(i18n.t("backend.imports.batch.unsupportedFileFormat"));
        }
        systemFiles.assertDirectoryHasAnyFile(tmpDir, "Batch decrypt");
        const integratedStats = importsIntegrated.getIntegratedModsPackageStats(tmpDir);
        const forcedIntegratedPackage = !!(item.forceIntegratedPackage || item.expectedIntegratedPackage || item.installAsIntegratedPackage || item.importMode === "integrated");
        const integratedPackageCandidate = forcedIntegratedPackage || !!integratedStats;
        const integratedPackageAmbiguous = !!(!forcedIntegratedPackage && (item.integratedPackageAmbiguous || integratedStats && importsBatchScan.isAmbiguousIntegratedModsSource(tmpDir, integratedStats.sourceModsDir)));
        const multiModStats = integratedPackageCandidate ? {
          candidate: false,
          count: 0,
          names: []
        } : importsBatchScan.getMultiModPackageStats(tmpDir);
        if (!realName) {
          const extracted = fs.readdirSync(tmpDir);
          if (extracted.length === 1 && fs.statSync(path.join(tmpDir, extracted[0])).isDirectory()) {
            realName = extracted[0];
          } else {
            realName = item.name;
          }
        }
        event.sender.send("batch:decrypt-progress", {
          idx,
          total,
          status: "done",
          realName,
          integratedPackageCandidate,
          integratedPackageAmbiguous,
          forceIntegratedPackage: forcedIntegratedPackage,
          integratedPackageTotalItems: integratedStats?.totalItems || 0,
          integratedPackageModCount: integratedStats?.modCount || 0,
          integratedPackageCharacterCount: integratedStats?.characterCount || 0,
          multiModCandidate: !!multiModStats.candidate,
          multiModCount: multiModStats.count || 0,
          multiModNames: multiModStats.names || []
        });
        preparedFolders.add(tmpDir);
        results.push({
          originalPath: filePath,
          tempPath: tmpDir,
          realName,
          success: true,
          integratedPackageCandidate: integratedPackageCandidate || !!item.integratedPackageCandidate,
          integratedPackageAmbiguous,
          forceIntegratedPackage: forcedIntegratedPackage,
          integratedPackageTotalItems: integratedStats?.totalItems || 0,
          integratedPackageModCount: integratedStats?.modCount || 0,
          integratedPackageCharacterCount: integratedStats?.characterCount || 0,
          multiModCandidate: !!multiModStats.candidate,
          multiModCount: multiModStats.count || 0,
          multiModNames: multiModStats.names || []
        });
      } catch (e) {
        const needsPassword = e.code === "ARCHIVE_PASSWORD";
        unlocked.delete(tmpDir);
        coreLogger.logger.event("import", (needsPassword && password ? i18n.t("settings.logs.wrong") : e.message) + " · " + item.name,
          { path: item.path, error: e.message, stack: needsPassword ? undefined : e.stack }, needsPassword ? "WARN" : "ERROR");
        if (!needsPassword) coreLogger.logger.warn(`[batch:decrypt-all] Failed for ${item.path}: ${e.message}`);
        if (tmpDir) try {
          fs.rmSync(tmpDir, {
            recursive: true,
            force: true
          });
        } catch (_) {}
        event.sender.send("batch:decrypt-progress", {
          idx,
          total,
          status: "error",
          error: e.message
        });
        results.push({
          originalPath: item.path,
          tempPath: null,
          realName: item.name,
          success: false,
          needsPassword,
          error: e.message
        });
      }
    }
    return {
      results
    };
  });
  electron.ipcMain.handle("batch:add-mods", async (event, {
    items
  }) => {
    const results = [];
    const installedPaths = [];
    const gameId2 = gamesSettings.getActiveGameScopeId();
    charactersOrganization.organizeLegacyCharacterFoldersIfNeeded(gameId2);
    const batchItems = Array.isArray(items) ? items : [];
    const total = batchItems.length;
    const progressWeights = batchItems.map(item => {
      const integratedTotal = Number(item?.integratedPackageTotalItems || item?.integratedPackageModCount || 0);
      const multiModTotal = Number(item?.multiModCount || 0);
      if (item?.installAsMultipleMods && Number.isFinite(multiModTotal) && multiModTotal > 1) {
        return multiModTotal;
      }
      return item?.expectedIntegratedPackage && Number.isFinite(integratedTotal) && integratedTotal > 0 ? integratedTotal : 1;
    });
    let overallProgressTotal = progressWeights.reduce((sum, weight) => sum + weight, 0);
    let completedProgress = 0;
    function setBatchItemProgressWeight(idx, nextWeight) {
      const safeWeight = Number.isFinite(Number(nextWeight)) && Number(nextWeight) > 0 ? Number(nextWeight) : 1;
      if (safeWeight > progressWeights[idx]) {
        overallProgressTotal += safeWeight - progressWeights[idx];
        progressWeights[idx] = safeWeight;
      }
      return progressWeights[idx] || 1;
    }
    function sendBatchProgress(current, payload = {}) {
      const safeTotal = Math.max(1, overallProgressTotal || total || 1);
      const safeCurrent = Math.max(0, Math.min(Number(current) || 0, safeTotal));
      event.sender.send("batch:progress", {
        ...payload,
        current: safeCurrent,
        total: safeTotal
      });
    }
    function sendBatchItemProgress(idx, itemCurrent, itemTotal, payload = {}) {
      const itemWeight = setBatchItemProgressWeight(idx, itemTotal || progressWeights[idx]);
      const safeItemCurrent = Math.max(0, Math.min(Number(itemCurrent) || 0, itemWeight));
      sendBatchProgress(completedProgress + safeItemCurrent, payload);
    }
    function completeBatchItem(idx, payload = {}, itemTotal = null) {
      const itemWeight = setBatchItemProgressWeight(idx, itemTotal || progressWeights[idx]);
      completedProgress += itemWeight;
      sendBatchProgress(completedProgress, payload);
    }
    // A folder plan may arrive as several ordinary items. Reject the
    // affected target as a group before the first member is published.
    const groupKey = (root, loader) => JSON.stringify([path.resolve(root).toLowerCase(), loader]);
    const rejected = new Map();
    for (const item of batchItems) {
      if (typeof item.importPlanRoot !== "string" || !item.importPlanRoot || item.tempPath || typeof item.filePath !== "string" || systemPaths.isSameResolvedPath(item.importPlanRoot, item.filePath)) continue;
      try {
        const route = targets.resolve(gameId2, item.loader);
        importsSharedNamespaces.assertSeparateEntry(item.importPlanRoot, item.filePath, route.id);
        if (route.companion && !item.installAsMultipleMods && !item.installAsIntegratedPackage && !item.expectedIntegratedPackage) {
          targets.checkMembers(route, [item.filePath]);
        }
      } catch (error) {
        rejected.set(groupKey(item.importPlanRoot, item.loader), error);
      }
    }
    // One controller per collection and destination, even across characters.
    const collections = new Map();
    function noteCollectionMember(item, dir, characterName, route) {
      const root = typeof item.importPlanRoot === "string" && item.importPlanRoot && !item.tempPath ? path.resolve(item.importPlanRoot) : "";
      const relative = root && path.relative(root, path.resolve(dir));
      if (!relative || relative.startsWith("..") || path.isAbsolute(relative)) return;
      const loader = route.id;
      const key = groupKey(root, loader);
      if (!collections.has(key)) collections.set(key, { root, loader, members: [] });
      collections.get(key).members.push({ dir, characterName, item });
    }
    // Install the namespace INIs the split Mods still refer to once, as one more Mod beside them.
    async function installSharedNamespaces() {
      for (const { root, loader, members } of collections.values()) {
        let work, characterName = members[0].characterName;
        try {
          const route = targets.resolve(gameId2, loader);
          const shared = importsSharedNamespaces.findSharedNamespaceFiles(root, members.map(member => member.dir), { loader });
          if (!shared.files.length) continue;
          const owner = members[shared.users[0] ?? 0];
          characterName = owner.characterName;
          const charPath = targets.character(route, characterName).characterPath;
          if (!charPath) throw Error(i18n.t("backend.imports.batch.modsDirectoryUnresolved"));
          const target = importsLocal.getAvailableModFolderName(charPath, path.basename(root));
          work = stage.create(route.root);
          for (const file of shared.files) {
            const destination = path.join(work.payload, file);
            await fs.promises.mkdir(path.dirname(destination), { recursive: true });
            await fs.promises.copyFile(path.join(root, file), destination);
          }
          const adopted = stage.publish(work.payload, target.path, { gameId: gameId2, characterName, loader });
          modsSourceLinks.recordSourceUrl(owner.item.filePath, [adopted?.targetPath || target.path]);
          let appearanceSectionId = null;
          if (!adopted) {
            appearanceSectionId = modsAppearance.assignInstalledModAppearance({
              characterName,
              modName: target.name,
              modDir: target.path,
              requested: owner.item,
              gameId: gameId2,
              source: modsAppearance.extractRequestedAppearanceTarget(owner.item).sectionId || modsAppearance.extractRequestedAppearanceTarget(owner.item).skinId ? "explicit-batch" : "name-match"
            }).sectionId;
            modsConflicts.clearConflictCache(characterName, gameId2);
            installedPaths.push(target.path);
          }
          results.push({
            modName: adopted?.modName || target.name,
            characterName,
            modMode: adopted?.modMode || "d3d",
            appearanceSectionId,
            sharedNamespace: true,
            targetPath: adopted?.targetPath || target.path,
            ...(adopted ? { framework: adopted.framework } : {}),
            success: true
          });
        } catch (e) {
          results.push({
            modName: path.basename(root),
            characterName,
            sharedNamespace: true,
            success: false,
            error: systemWindows.formatWindowsFileOperationError(e, { path: root, operation: "batch-add-mod" })
          });
        } finally {
          work?.close();
        }
      }
    }
    for (let idx = 0; idx < total; idx++) {
      const item = batchItems[idx];
      const {
        filePath
      } = item;
      let characterName = String(item.characterName || "").trim();
      let modName = String(item.modName || (item.expectedIntegratedPackage ? "整合包" : "")).replace(/^DISABLED_/i, "").trim();
      let targetPath = null, work, sourceDirs = [];
      const firstResult = results.length;
      try {
        const route = targets.resolve(gameId2, item.loader);
        const failure = typeof item.importPlanRoot === "string" && item.importPlanRoot && rejected.get(groupKey(item.importPlanRoot, item.loader));
        if (failure) throw failure;
        const installTarget = charactersDirectories.resolveCanonicalCharacterInstallTarget(characterName, gameId2, {
          ensure: false
        });
        characterName = installTarget.characterName || characterName;
        modName = charactersSkins.assertSafeAppearancePathSegment(modName || "Mod", i18n.t("backend.validation.modName"));
        sendBatchItemProgress(idx, 0, progressWeights[idx], {
          modName
        });
        if (gameId2 === "arknights" && !item.installAsMultipleMods && !item.installAsIntegratedPackage && !item.expectedIntegratedPackage) {
          const result = await importsLocal.importModFromLocalPath({ characterName, filePath: item.tempPath || filePath, modInfo: { ...item, name: modName }, gameIdOverride: gameId2 });
          if (result.success) sourceDirs = result.installedModDirs || [result.targetPath];
          results.push({ modName, characterName, ...result });
          completeBatchItem(idx, { modName, success: !!result.success });
          continue;
        }
        if (gamesNevernessLoader.isNevernessGame(gameId2)) {
          const pakDetection = await modsNevernessPaks.detectNevernessDx12PakSource(item.tempPath || filePath);
          if (pakDetection.isPak) {
            gamesNevernessLoader.setNevernessModMode("dx12");
            const result = await modsNevernessPaks.importNevernessDx12PakMod(characterName, item.tempPath || filePath, {
              ...item,
              name: modName
            }, {
              gameId: gameId2,
              notify: false
            });
            if (result?.success) sourceDirs = [result.targetPath];
            results.push({
              modName,
              characterName,
              modMode: "pak",
              appearanceSectionId: result?.appearanceSectionId || charactersSkins.BASE_APPEARANCE_SECTION_ID,
              success: !!result?.success,
              error: result?.error
            });
            completeBatchItem(idx, {
              modName,
              success: !!result?.success
            });
            continue;
          }
          gamesNevernessLoader.setNevernessModMode("nemi");
        }
        const preparedPath = item.tempPath && fs.existsSync(item.tempPath) ? item.tempPath : null;
        const shouldInstallIntegrated = !!(item.installAsIntegratedPackage || item.expectedIntegratedPackage);
        const integratedSourcePath = shouldInstallIntegrated ? preparedPath || (filePath && fs.existsSync(filePath) ? filePath : null) : null;
        if (integratedSourcePath) {
          const integratedResult = await importsIntegrated.installIntegratedModsPackageIfPresent(integratedSourcePath, {
            gameId: gameId2,
            appearanceRequest: item,
            appearanceCharacterName: characterName,
            onProgress: progress => {
              sendBatchItemProgress(idx, progress.current, progress.total, {
                ...progress,
                success: null,
                integratedPackage: true
              });
            }
          });
          if (integratedResult?.success) {
            installedPaths.push(...(integratedResult.primaryModDirs || []));
            sourceDirs = integratedResult.installedModDirs || [];
            results.push({
              ...integratedResult,
              modName: modName || "整合包",
              success: true
            });
            completeBatchItem(idx, {
              modName: i18n.t("backend.imports.batch.integratedInstallComplete"),
              success: true,
              integratedPackage: true
            }, integratedResult.totalItems || integratedResult.modCount || null);
            continue;
          }
        }
        if (shouldInstallIntegrated) {
          results.push({
            modName: modName || "整合包",
            characterName: "__all__",
            expectedIntegratedPackage: true,
            success: false,
            error: i18n.t("backend.imports.batch.integratedStructureMissing")
          });
          completeBatchItem(idx, {
            modName: "整合包",
            success: false,
            expectedIntegratedPackage: true
          });
          continue;
        }
        if (item.installAsMultipleMods) {
          const multipleSourcePath = preparedPath || (filePath && fs.existsSync(filePath) && fs.statSync(filePath).isDirectory() ? filePath : null);
          const multipleCharPath = targets.character(route, characterName).characterPath;
          if (!multipleSourcePath || !multipleCharPath) {
            results.push({
              modName,
              characterName,
              success: false,
              error: i18n.t("backend.imports.batch.multipleModSourceNotFound")
            });
            completeBatchItem(idx, {
              modName,
              success: false
            });
            continue;
          }
          const incoming = await importsLocal.installMultipleModsFromRootAsync(multipleSourcePath, multipleCharPath, gameId2, characterName, route.loader);
          const installed = [];
          const skippedVersions = [];
          for (const entry of incoming) {
            if (!entry.framework || (entry.framework === route.id && !route.companion)) noteCollectionMember(item, entry.sourcePath, characterName, route);
            if (entry.framework) { installed.push(entry); continue; }
            const appearance2 = modsAppearance.assignInstalledModAppearance({
              characterName,
              modName: entry.modName,
              modDir: entry.targetPath,
              requested: item,
              gameId: gameId2,
              source: modsAppearance.extractRequestedAppearanceTarget(item).sectionId || modsAppearance.extractRequestedAppearanceTarget(item).skinId ? "explicit-batch" : "name-match"
            });
            entry.appearanceSectionId = appearance2.sectionId;
            const parts = [];
            if (gameId2 === "arknights") {
              await require("../games/arknights/service.cjs").prepareImportedMod(entry.targetPath, parts, skippedVersions);
              if (!parts.length) continue;
            }
            if (parts.length) {
              const versions = require("../games/arknights/service.cjs").describeVersions(parts);
              parts.forEach((targetPath, i) => installed.push({ ...entry, targetPath, ...versions[i] }));
            } else installed.push(entry);
            modsConflicts.clearConflictCache(characterName, gameId2);
            installedPaths.push(...(parts.length ? parts : [entry.targetPath]));
          }
          sourceDirs = installed.map(entry => entry.targetPath);
          results.push({
            modName: modName || `${installed.length} Mods`,
            characterName,
            modMode: gameId2 === "arknights" ? "m4a" : installed.length && installed.every(entry => entry.framework) ? installed[0].modMode : "d3d",
            success: true,
            multipleMods: true,
            modCount: installed.length,
            installedMods: installed.map(entry => entry.modName),
            ...(gameId2 === "arknights" ? { skippedVersions, skipped: !installed.length, versions: installed.map(({ characterName, modName }) => ({ characterName, modName })) } : {}),
            installedModDetails: installed.map(entry => ({
              modName: entry.modName,
              framework: entry.framework,
              appearanceSectionId: entry.appearanceSectionId
            }))
          });
          completeBatchItem(idx, {
            modName: `${installed.length} Mods`,
            success: true,
            multipleMods: true
          }, installed.length);
          continue;
        }
        const charPath = targets.character(route, characterName).characterPath;
        if (!charPath) {
          results.push({
            modName,
            characterName,
            success: false,
            error: i18n.t("backend.imports.batch.modsDirectoryUnresolved")
          });
          completeBatchItem(idx, {
            modName,
            success: false
          });
          continue;
        }
        targetPath = path.join(charPath, modName);
        if (route.other) {
          targetPath = importsLocal.getAvailableModFolderName(charPath, modName).path;
          modName = path.basename(targetPath);
        }
        const disabledTargetPath = path.join(charPath, `DISABLED_${modName}`);
        if (fs.existsSync(targetPath) || fs.existsSync(disabledTargetPath)) {
          results.push({
            modName,
            characterName,
            success: false,
            error: i18n.t("backend.imports.batch.modAlreadyExists")
          });
          completeBatchItem(idx, {
            modName,
            success: false
          });
          continue;
        }
        const destination = targetPath;
        work = stage.create(route.other ? route.root : gamesSettings.getModsPath(gameId2));
        targetPath = work.payload;
        const tempPath = item.tempPath || null;
        if (tempPath && fs.existsSync(tempPath)) {
          systemFiles.assertDirectoryHasAnyFile(tempPath, "Prepared mod import");
          await fs.promises.cp(tempPath, targetPath, { recursive: true, verbatimSymlinks: true });
        } else {
          const ext = path.extname(filePath).toLowerCase();
          const sourceStat = await fs.promises.stat(filePath);
          const disguised = sourceStat.isFile() && (typeof item.disguised === "boolean" ? item.disguised : await archivesDisguised.isDisguisedMp4Async(filePath));
          if (disguised) {
            await archivesDisguised.extractDisguisedMp4(filePath, targetPath);
          } else if (ext === ".zip") {
            await archivesExtract.extractArchiveWithExternalTool(filePath, targetPath);
          } else if ([".rar", ".7z", ".exe"].includes(ext)) {
            await archivesExtract.extractArchiveWithExternalTool(filePath, targetPath);
          } else if (ext === ".mp4") {
            results.push({
              modName,
              characterName,
              success: false,
              error: i18n.t("backend.imports.batch.videoNotDisguised")
            });
            completeBatchItem(idx, {
              modName,
              success: false
            });
            continue;
          } else if (sourceStat.isDirectory()) {
            await fs.promises.cp(filePath, targetPath, {
              recursive: true
            });
          } else {
            results.push({
              modName,
              characterName,
              success: false,
              error: i18n.t("backend.imports.batch.unsupportedFormat")
            });
            completeBatchItem(idx, {
              modName,
              success: false
            });
            continue;
          }
        }
        systemFiles.assertDirectoryHasAnyFile(targetPath, "Mod import");
        const adopted = stage.publish(targetPath, destination, { gameId: gameId2, characterName, loader: route.loader });
        if (adopted) {
          sourceDirs = [adopted.targetPath];
          if (adopted.framework === route.id && !route.companion) noteCollectionMember(item, filePath, characterName, route);
          results.push({ characterName, ...adopted, success: true });
          completeBatchItem(idx, { modName: adopted.modName, success: true });
          continue;
        }
        modsConflicts.clearConflictCache(characterName, gameId2);
        targetPath = destination;
        const appearance = modsAppearance.assignInstalledModAppearance({
          characterName,
          modName,
          modDir: targetPath,
          requested: item,
          gameId: gameId2,
          source: modsAppearance.extractRequestedAppearanceTarget(item).sectionId || modsAppearance.extractRequestedAppearanceTarget(item).skinId ? "explicit-batch" : "name-match"
        });
        installedPaths.push(targetPath);
        sourceDirs = [targetPath];
        noteCollectionMember(item, filePath, characterName, route);
        results.push({
          modName,
          characterName,
          modMode: "d3d",
          appearanceSectionId: appearance.sectionId,
          success: true
        });
        completeBatchItem(idx, {
          modName,
          success: true
        });
      } catch (e) {
        results.push({
          modName,
          characterName,
          success: false,
          error: systemWindows.formatWindowsFileOperationError(e, {
            path: targetPath || filePath,
            operation: "batch-add-mod"
          })
        });
        completeBatchItem(idx, {
          modName,
          success: false
        });
      } finally {
        work?.close();
        const archive = unlocked.get(item.tempPath);
        unlocked.delete(item.tempPath);
        const outcome = results.slice(firstResult);
        coreLogger.logger.event("import", `${characterName} / ${modName}`, {
          game: gameId2, original: filePath, destinations: sourceDirs,
          results: outcome.map(r => ({ success: r.success, modName: r.modName, skipped: r.skipped, error: r.error, targetPath: r.targetPath })),
        }, outcome.some(r => r.error || r.success === false) ? "ERROR" : sourceDirs.length ? "INFO" : "WARN");
        if (sourceDirs.length && preparedFolders.has(item.tempPath)) {
          const store = require("../mods/store.cjs");
          for (const dir of sourceDirs) if (dir) {
            try { store.set(store.owner(dir), "archive-info", archive && archive.file === filePath ? JSON.stringify(archive) : null); }
            catch (error) { coreLogger.logger.warn("Archive metadata", error.message); }
          }
        }
        if (preparedFolders.delete(item.tempPath)) {
          await fs.promises.rm(item.tempPath, { recursive: true, force: true }).catch(() => {});
        }
        if (sourceDirs.length) modsSourceLinks.recordSourceUrl(filePath, sourceDirs);
      }
    }
    await installSharedNamespaces();
    if (gamesNevernessLoader.isNevernessGame(gameId2) && results.some(item => item.success && item.modMode === "pak")) {
      gamesNevernessLoader.setNevernessModMode("dx12");
    }
    try {
      const env = gamesEnvironment.resolveActiveGameEnvRoot(gameId2);
      if (installedPaths.length && env?.root && persistTracking.isPersistBridgeEnabled(gameId2)) {
        await persistService.prepare(gameId2, { dirs: installedPaths });
      }
      if (installedPaths.length && gameId2 === gamesSettings.getActiveGameScopeId()) await overlayKeypress.ensureKeypressBridgeForActiveGame();
    } catch (_) {}
    const successfulResults = results.filter(item => item?.success);
    if (successfulResults.length > 0) {
      desktopNotifications.notifyCharacterListChanged("__all__", {
        gameId: gameId2,
        reason: "batch-import",
        changedCharacterNames: Array.from(new Set(successfulResults.map(item => item?.characterName).filter(Boolean)))
      });
    }
    return {
      results
    };
  });
}
module.exports = {
  registerIpc
};
