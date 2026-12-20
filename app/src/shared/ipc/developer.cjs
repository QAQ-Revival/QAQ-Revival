"use strict";

const { main, pass, push } = require("./schema.cjs");

// Legacy workers send the progress string directly. Newer workers identify
// a task and wrap its progress, while completion returns the full envelope.
function published(progress) {
  return (payload, taskId) => {
    if (payload && typeof payload === "object" && Object.hasOwn(payload, "taskId")) {
      if (taskId && payload.taskId !== taskId) return null;
      return [progress ? payload.data || "" : payload];
    }
    return taskId ? null : [payload];
  };
}

module.exports = [
  main("exportMarkedMods", "export-marked-mods", pass),
  main("markSelectDestFolder", "mark:select-dest-folder"),
  main("markMoveMods", "mark:move-mods", (entries, destFolder) => ({ entries, destFolder })),
  main("markRestoreMods", "mark:restore-mods", (moves) => ({ moves })),
  main("markGetMoveRecord", "mark:get-move-record"),
  main("devGetModTags", "dev:get-mod-tags", (modPath) => ({ modPath })),
  main("devSetModTags", "dev:set-mod-tags", (modPath, tags) => ({ modPath, tags })),
  main("devCopyModInfo", "dev:copy-mod-info", (modPath, meta) => ({ modPath, ...meta || {} })),
  main("devImportModInfo", "dev:import-mod-info", (modPath) => ({ modPath })),
  main("devMarkMod", "dev:mark-mod", (gameId, characterName, modName, modPath) => ({ gameId, characterName, modName, modPath })),
  main("devUnmarkMod", "dev:unmark-mod", (gameId, characterName, modName) => ({ gameId, characterName, modName })),
  main("devGetMarkedMods", "dev:get-marked-mods", (gameId) => ({ gameId })),
  main("devSelectMigrateDest", "dev:select-migrate-dest"),
  main("devMigrateMods", "dev:migrate-mods", (gameId, destFolder) => ({ gameId, destFolder })),
  main("devMigrateModsBack", "dev:migrate-mods-back", (gameId) => ({ gameId })),
  main("devGetMigratedMods", "dev:get-migrated-mods", (gameId) => ({ gameId })),
  main("devGetDevKitStatus", "dev:get-devkit-status"),
  main("devUnlock", "dev:unlock", pass),
  main("devLock", "dev:lock"),
  main("devGetPublishConfig", "dev:get-publish-config"),
  main("devSavePublishConfig", "dev:save-publish-config", pass),
  main("devGetModPreview", "dev:get-mod-preview", (modFolderPath) => ({ modFolderPath })),
  main("devGetMarketPublishKey", "dev:get-market-publish-key", pass),
  main("devPublishMod", "dev:publish-mod", pass),
  main("devCancelPublish", "dev:cancel-publish", pass),
  main("devSaveLog", "dev:save-log", pass),
  main("devOpenLogsFolder", "dev:open-logs-folder"),
  main("devListLocalMods", "dev:list-local-mods", pass),
  main("devBatchCloudOp", "dev:batch-cloud-op", pass),
  main("devFillMissingImages", "dev:fill-missing-images", pass),
  main("devAiSuggest", "dev:ai-suggest", pass),
  main("devExportEncryptedMod", "dev:export-encrypted-mod", pass),
  main("devSaveAiTags", "dev:save-ai-tags", pass),
  main("devLoadAiTags", "dev:load-ai-tags", pass),
  main("devSaveAiSuggestCache", "dev:save-ai-suggest-cache", pass),
  main("devLoadAiSuggestCache", "dev:load-ai-suggest-cache", pass),
  push("onPublishProgress", "dev:publish-progress", "main", published(true)),
  push("onPublishDone", "dev:publish-done", "main", published(false)),
  push("onBatchCloudProgress", "dev:batch-progress"),
  push("onBatchCloudDone", "dev:batch-done"),
];
