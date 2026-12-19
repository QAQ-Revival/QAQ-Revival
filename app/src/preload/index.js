"use strict";
const electron = require("electron");
const preload = require("@electron-toolkit/preload");
// Restore Chromium's own OLE target before its native internal drag loop starts.
// Explorer file drops otherwise use the native receiver in elevated windows.
if (process.platform === 'win32') {
  let nativeDropReady = false;
  electron.ipcRenderer.on('files:native-drop-ready', (_, ready) => { nativeDropReady = ready === true; });
  window.addEventListener('dragstart', () => { if (nativeDropReady) electron.ipcRenderer.sendSync('files:internal-drag', true); }, true);
  window.addEventListener('dragend', () => { if (nativeDropReady) electron.ipcRenderer.send('files:internal-drag', false); }, true);
}
const api = {
  i18nGetLanguage: () => electron.ipcRenderer.invoke("i18n:get-language"),
  i18nSetLanguage: (language) => electron.ipcRenderer.invoke("i18n:set-language", language),
  onLanguageChanged: (callback) => {
    const listener = (_, language) => callback(language);
    electron.ipcRenderer.on("i18n:language-changed", listener);
    return () => electron.ipcRenderer.removeListener("i18n:language-changed", listener);
  },
  getPathForFile: (file) => {
    try { return electron.webUtils ? electron.webUtils.getPathForFile(file) : String(file?.path || ''); }
    catch { return ''; }
  },
  onNativeFileDrop: (callback) => {
    const listener = (_, drop) => callback(drop);
    electron.ipcRenderer.on("files:native-drop", listener);
    return () => electron.ipcRenderer.removeListener("files:native-drop", listener);
  },
  onNativeFileDragState: (callback) => {
    const listener = (_, dragging) => callback(dragging);
    electron.ipcRenderer.on("files:native-drag-state", listener);
    return () => electron.ipcRenderer.removeListener("files:native-drag-state", listener);
  },
  getWindowState: () => electron.ipcRenderer.invoke("window:get-state"),
  controlWindow: (action) => electron.ipcRenderer.invoke("window:control", action),
  onWindowState: (callback) => {
    const listener = (_, state) => callback(state);
    electron.ipcRenderer.on("window:state", listener);
    return () => electron.ipcRenderer.removeListener("window:state", listener);
  },
  getConfig: () => electron.ipcRenderer.invoke("get-config"),
  updateRandomLaunchSettings: (updates) => electron.ipcRenderer.invoke("settings:update-random-launch", updates),
  wuwaGetTuning: () => electron.ipcRenderer.invoke("wuwa:get-tuning"),
  wuwaGachaState: () => electron.ipcRenderer.invoke("wuwa:gacha-state"),
  wuwaGachaAuthorize: (accepted) => electron.ipcRenderer.invoke("wuwa:gacha-authorize", { accepted }),
  wuwaGachaExtract: () => electron.ipcRenderer.invoke("wuwa:gacha-extract"),
  wuwaGachaChooseFolder: () => electron.ipcRenderer.invoke("wuwa:gacha-choose-folder"),
  wuwaGachaChooseLog: () => electron.ipcRenderer.invoke("wuwa:gacha-choose-log"),
  wuwaGachaFetch: (url) => electron.ipcRenderer.invoke("wuwa:gacha-fetch", { url }),
  wuwaGachaCancel: () => electron.ipcRenderer.invoke("wuwa:gacha-cancel"),
  wuwaGachaImport: () => electron.ipcRenderer.invoke("wuwa:gacha-import"),
  wuwaGachaCopy: (url) => electron.ipcRenderer.invoke("wuwa:gacha-copy", { url }),
  wuwaGachaExport: (format, url) => electron.ipcRenderer.invoke("wuwa:gacha-export", { format, url }),
  onWuwaGachaProgress: (callback) => {
    const listener = (_, payload) => callback(payload);
    electron.ipcRenderer.on("wuwa:gacha-progress", listener);
    return () => electron.ipcRenderer.removeListener("wuwa:gacha-progress", listener);
  },
  wuwaDx12Status: () => electron.ipcRenderer.invoke("wuwa:dx12-status"),
  wuwaDx12SetEnabled: (enabled) => electron.ipcRenderer.invoke("wuwa:dx12-set-enabled", enabled),
  wuwaDx12UpdateComponent: (kind) => electron.ipcRenderer.invoke("wuwa:dx12-update-component", kind),
  wuwaDx12SetChannel: (target) => electron.ipcRenderer.invoke("wuwa:dx12-set-channel", target),
  wuwaDx12UpdateFork: () => electron.ipcRenderer.invoke("wuwa:dx12-update-fork"),
  efmiVulkanStatus: () => electron.ipcRenderer.invoke("efmi:vulkan-status"),
  efmiSetBackend: (opts) => electron.ipcRenderer.invoke("efmi:set-backend", opts),
  efmrStatus: () => electron.ipcRenderer.invoke("efmr:status"),
  efmrRuntime: () => electron.ipcRenderer.invoke("efmr:runtime"),
  efmrSetUid: (change) => electron.ipcRenderer.invoke("efmr:set-uid", change),
  efmrSetOption: (change) => electron.ipcRenderer.invoke("efmr:set-option", change),
  efmrSetCamera: (change) => electron.ipcRenderer.invoke("efmr:set-camera", change),
  efmrHotkeys: () => electron.ipcRenderer.invoke("efmr:hotkeys"),
  efmrLoadedScripts: (generation) => electron.ipcRenderer.invoke("efmr:loaded-scripts", generation),
  efmrUpdate: () => electron.ipcRenderer.invoke("efmr:update"),
  efmrInstall: () => electron.ipcRenderer.invoke("efmr:install"),
  endfieldHdrStatus: () => electron.ipcRenderer.invoke("endfield:hdr-status"),
  endfieldHdrSetMode: (mode) => electron.ipcRenderer.invoke("endfield:hdr-set-mode", mode),
  endfieldHdrSetVulkan: (change) => electron.ipcRenderer.invoke("endfield:hdr-set-vulkan", change),
  endfieldHdrInstall: () => electron.ipcRenderer.invoke("endfield:hdr-install"),
  endfieldHdrUpdateFork: () => electron.ipcRenderer.invoke("endfield:hdr-update-fork"),
  efmiVulkanSetEnabled: (opts) => electron.ipcRenderer.invoke("efmi:vulkan-set-enabled", opts),
  efmiVulkanSetChannel: (target) => electron.ipcRenderer.invoke("efmi:vulkan-set-channel", target),
  efmiVulkanUpdate: () => electron.ipcRenderer.invoke("efmi:vulkan-update"),
  efmiVulkanUpdateFork: () => electron.ipcRenderer.invoke("efmi:vulkan-update-fork"),
  effStatus: () => electron.ipcRenderer.invoke("eff:status"),
  effSetInstalled: (installed) => electron.ipcRenderer.invoke("eff:set-installed", installed),
  effSetEnabled: (enabled) => electron.ipcRenderer.invoke("eff:set-enabled", enabled),
  effSetMenuOnly: (enabled) => electron.ipcRenderer.invoke("eff:set-menu-only", enabled),
  effSetChannel: (target) => electron.ipcRenderer.invoke("eff:set-channel", target),
  effUpdate: () => electron.ipcRenderer.invoke("eff:update"),
  effUpdateFork: () => electron.ipcRenderer.invoke("eff:update-fork"),
  genshinCheckEnvironment: () => electron.ipcRenderer.invoke("genshin:check-environment"),
  genshinRepairEnvironment: (options) => electron.ipcRenderer.invoke("genshin:repair-environment", options),
  genshinRestoreEnvironment: (options) => electron.ipcRenderer.invoke("genshin:restore-environment", options),
  genshinUpdateCheckSettings: (updates) => electron.ipcRenderer.invoke("genshin:update-check-settings", updates),
  genshinExportCheck: () => electron.ipcRenderer.invoke("genshin:export-check"),
  genshinGetAntiCrash: () => electron.ipcRenderer.invoke("genshin:get-anticrash"),
  genshinUpdateAntiCrash: (settings) => electron.ipcRenderer.invoke("genshin:update-anticrash", settings),
  genshinAntiCrashCleanup: () => electron.ipcRenderer.invoke("genshin:anticrash-cleanup"),
  genshinSelectCustomDll: () => electron.ipcRenderer.invoke("genshin:select-custom-dll"),
  wuwaApplyTuning: (options) => electron.ipcRenderer.invoke("wuwa:apply-tuning", options),
  wuwaRestoreTuning: (options) => electron.ipcRenderer.invoke("wuwa:restore-tuning", options),
  wuwaImportDeviceProfile: (options) => electron.ipcRenderer.invoke("wuwa:import-device-profile", options),
  getRuntimeInfo: () => electron.ipcRenderer.invoke("get-runtime-info"),
  gameGetSettings: (gameId) => electron.ipcRenderer.invoke("game:get-settings", gameId),
  steamBridgeStatus: (payload) => electron.ipcRenderer.invoke("steam-bridge:status", payload),
  steamBridgeApply: (payload) => electron.ipcRenderer.invoke("steam-bridge:apply", payload),
  steamBridgeRestore: (payload) => electron.ipcRenderer.invoke("steam-bridge:restore", payload),
  steamBridgeSelectLauncher: (payload) => electron.ipcRenderer.invoke("steam-bridge:select-launcher", payload),
  steamBridgeOpenLibrary: (payload) => electron.ipcRenderer.invoke("steam-bridge:open-library", payload),
  selectModsFolder: (gameId) => electron.ipcRenderer.invoke("select-mods-folder", gameId),
  selectGamePath: (gameId) => electron.ipcRenderer.invoke("select-game-path", gameId),
  selectOfficialLauncherPath: (gameId) => electron.ipcRenderer.invoke("select-official-launcher-path", gameId),
  selectLoaderPath: () => electron.ipcRenderer.invoke("select-loader-path"),
  autoDetectPaths: (gameId) => electron.ipcRenderer.invoke("auto-detect-paths", gameId),
  selectXxmiPath: (gameId) => electron.ipcRenderer.invoke("select-xxmi-path", gameId),
  launchGame: (options) => electron.ipcRenderer.invoke("launch-game", options),
  arknightsStatus: () => electron.ipcRenderer.invoke("arknights:status"),
  arknightsSync: () => electron.ipcRenderer.invoke("arknights:sync"),
  arknightsPrepareLoader: () => electron.ipcRenderer.invoke("arknights:prepare-loader"),
  arknightsCheckBindings: () => electron.ipcRenderer.invoke("arknights:check-bindings"),
  arknightsReloadMod: (payload) => electron.ipcRenderer.invoke("arknights:reload-mod", payload),
  arknightsCursorStatus: () => electron.ipcRenderer.invoke("arknights:cursor-status"),
  arknightsSetSystemCursor: (payload) => electron.ipcRenderer.invoke("arknights:set-system-cursor", payload),
  arknightsWindowStatus: () => electron.ipcRenderer.invoke("arknights:window-status"),
  arknightsSetResizableWindow: (payload) => electron.ipcRenderer.invoke("arknights:set-resizable-window", payload),
  arknightsMouseStatus: () => electron.ipcRenderer.invoke("arknights:mouse-status"),
  arknightsSetMouseCoalescing: (payload) => electron.ipcRenderer.invoke("arknights:set-mouse-coalescing", payload),
  arknightsAnalyze: (payload) => electron.ipcRenderer.invoke("arknights:analyze", payload),
  arknightsCreateCopy: (payload) => electron.ipcRenderer.invoke("arknights:create-copy", payload),
  arknightsPreviewOpen: (payload) => electron.ipcRenderer.invoke("arknights:preview-open", payload),
  arknightsPreviewExtract: (payload) => electron.ipcRenderer.invoke("arknights:preview-extract", payload),
  arknightsPreviewPickFile: () => electron.ipcRenderer.invoke("arknights:preview-pick-file"),
  arknightsPreviewWarm: source => electron.ipcRenderer.invoke("arknights:preview-warm", source ?? null),
  arknightsPreviewPrioritize: (characterName) => electron.ipcRenderer.invoke("arknights:preview-prioritize", characterName),
  getCharacters: () => electron.ipcRenderer.invoke("get-characters"),
  previewCharacterOrganization: () => electron.ipcRenderer.invoke("character:organize-preview"),
  refreshCharacters: (options) => electron.ipcRenderer.invoke("character:refresh", options),
  updateCharacterCatalog: (gameId) => electron.ipcRenderer.invoke("character:update-catalog", gameId),
  getHiddenCharacters: (gameId) => electron.ipcRenderer.invoke("character:list-hidden", gameId),
  showCharacterContextMenu: (options) => electron.ipcRenderer.invoke("character:context-menu", options),
  setCharacterHidden: (characterName, hidden, gameId) => electron.ipcRenderer.invoke("character:set-hidden", { characterName, hidden, gameId }),
  scanLegacyImport: () => electron.ipcRenderer.invoke("legacy-import:scan"),
  migrateLegacyImport: (options) => electron.ipcRenderer.invoke("legacy-import:migrate", options),
  scanLooseRootFolders: () => electron.ipcRenderer.invoke("mods-root:scan-loose-folders"),
  quarantineLooseRootFolders: (options) => electron.ipcRenderer.invoke("mods-root:quarantine-loose-folders", options || {}),
  moveMisplacedModFolders: (options) => electron.ipcRenderer.invoke("mods-root:move-misplaced-folders", options || {}),
  getMods: (characterName) => electron.ipcRenderer.invoke("get-mods", characterName),
  toggleMod: (characterName, modName, enable, options) => electron.ipcRenderer.invoke("toggle-mod", { characterName, modName, enable, displace: options?.displace === true }),
  confirmModConflicts: (characterName) => electron.ipcRenderer.invoke("confirm-mod-conflicts", { characterName }),
  addMod: (characterName, filePath, modInfo) => electron.ipcRenderer.invoke("add-mod", { characterName, filePath, modInfo }),
  addCharacter: (name, coverImagePath) => electron.ipcRenderer.invoke("add-character", { name, coverImagePath }),
  deleteCharacter: (characterName) => electron.ipcRenderer.invoke("delete-character", characterName),
  renameCharacter: (oldName, newName) => electron.ipcRenderer.invoke("rename-character", { oldName, newName }),
  deleteMod: (characterName, modName) => electron.ipcRenderer.invoke("delete-mod", { characterName, modName }),
  renameMod: (characterName, oldName, newName) => electron.ipcRenderer.invoke("rename-mod", { characterName, oldName, newName }),
  moveModToCharacter: (sourceCharacterName, modName, targetCharacterName, options) => electron.ipcRenderer.invoke("move-mod-to-character", {
    sourceCharacterName,
    modName,
    targetCharacterName,
    ...options || {}
  }),
  getCharacterSections: (characterName) => electron.ipcRenderer.invoke("character-section:list", { characterName }),
  createCharacterSection: (characterName, name, coverImagePath, options) => electron.ipcRenderer.invoke("character-section:create", {
    characterName,
    name,
    coverImagePath,
    ...options || {}
  }),
  updateCharacterSection: (characterName, sectionId, updates) => electron.ipcRenderer.invoke("character-section:update", {
    characterName,
    sectionId,
    ...updates || {}
  }),
  deleteCharacterSection: (characterName, sectionId) => electron.ipcRenderer.invoke("character-section:delete", { characterName, sectionId }),
  setCharacterSectionCover: (characterName, sectionId, imagePath) => electron.ipcRenderer.invoke("character-section:set-cover", { characterName, sectionId, imagePath }),
  assignModToCharacterSection: (characterName, modName, sectionId) => electron.ipcRenderer.invoke("character-section:assign-mod", { characterName, modName, sectionId }),
  getCharacterCover: (characterName) => electron.ipcRenderer.invoke("get-character-cover", characterName),
  setCharacterCover: (characterName, imagePath) => electron.ipcRenderer.invoke("set-character-cover", { characterName, imagePath }),
  openCharacterFolder: (characterName) => electron.ipcRenderer.invoke("open-character-folder", characterName),
  openModFolder: (characterName, modName) => electron.ipcRenderer.invoke("open-mod-folder", { characterName, modName }),
  pinMod: (characterName, modName, pinned) => electron.ipcRenderer.invoke("pin-mod", { characterName, modName, pinned }),
  openExternalUrl: (url) => electron.ipcRenderer.invoke("open-external-url", url),
  openPathInExplorer: (targetPath) => electron.ipcRenderer.invoke("open-path-in-explorer", targetPath),
  getModDetails: (characterName, modName, refresh = false, gameId) => electron.ipcRenderer.invoke("get-mod-details", { characterName, modName, refresh, gameId }),
  selectModPreview: (characterName, modName, imageId, gameId) => electron.ipcRenderer.invoke("select-mod-preview", { characterName, modName, imageId, gameId }),
  setModPreview: (characterName, modName, imagePath) => electron.ipcRenderer.invoke("set-mod-preview", { characterName, modName, imagePath }),
  setModPreviewFromData: (characterName, modName, dataUrl) => electron.ipcRenderer.invoke("set-mod-preview-from-data", { characterName, modName, dataUrl }),
  setModPreviewFromClipboard: (characterName, modName) => electron.ipcRenderer.invoke("set-mod-preview-from-clipboard", { characterName, modName }),
  // Mod Market APIs (with local cache support)
  modSiteDescribe: (payload) => electron.ipcRenderer.invoke('mod-sites:describe', payload),
  modSiteOpen: (payload) => electron.ipcRenderer.invoke('mod-sites:open', payload),
  modSiteResize: (payload) => electron.ipcRenderer.invoke('mod-sites:resize', payload),
  modSiteHide: (payload) => electron.ipcRenderer.invoke('mod-sites:hide', payload),
  modSiteReload: (payload) => electron.ipcRenderer.invoke('mod-sites:reload', payload),
  modSiteFinish: (payload) => electron.ipcRenderer.invoke('mod-sites:finish', payload),
  modSiteList: (payload) => electron.ipcRenderer.invoke('mod-sites:list', payload),
  modSiteGetPost: (payload) => electron.ipcRenderer.invoke('mod-sites:detail', payload),
  modSiteCategories: (payload) => electron.ipcRenderer.invoke('mod-sites:categories', payload),
  modSiteUpdates: (payload) => electron.ipcRenderer.invoke('mod-sites:updates', payload),
  modSiteComments: (payload) => electron.ipcRenderer.invoke('mod-sites:comments', payload),
  modSiteImage: (payload) => electron.ipcRenderer.invoke('mod-sites:media', payload),
  modSiteSetContext: (payload) => electron.ipcRenderer.invoke('mod-sites:setContext', payload),
  modSiteClear: (payload) => electron.ipcRenderer.invoke('mod-sites:clear', payload),
  modSiteConfigure: (payload) => electron.ipcRenderer.invoke('mod-sites:configure', payload),
  gamebananaList: (payload) => electron.ipcRenderer.invoke('gamebanana:list', payload),
  gamebananaDetail: (payload) => electron.ipcRenderer.invoke('gamebanana:detail', payload),
  onModSiteChanged: (callback) => {
    const handler = (_event, payload) => callback(payload);
    electron.ipcRenderer.on('mod-sites:changed', handler);
    return () => electron.ipcRenderer.removeListener('mod-sites:changed', handler);
  },
  pawchiveGetState: () => electron.ipcRenderer.invoke("pawchive:get-state"),
  kemonoGetState: () => electron.ipcRenderer.invoke("kemono:get-state"),
  kemonoListCreators: (options) => electron.ipcRenderer.invoke("kemono:list-creators", options),
  kemonoListPosts: (options) => electron.ipcRenderer.invoke("kemono:list-posts", options),
  kemonoGetPost: (post) => electron.ipcRenderer.invoke("kemono:get-post", post),
  kemonoSetFavorite: (payload) => electron.ipcRenderer.invoke("kemono:set-favorite", payload),
  kemonoMarkRead: (payload) => electron.ipcRenderer.invoke("kemono:mark-read", payload),
  kemonoCheckUpdates: () => electron.ipcRenderer.invoke("kemono:check-updates"),
  kemonoGetUpdates: (options) => electron.ipcRenderer.invoke("kemono:get-updates", options),
  onKemonoStateChanged: (callback) => {
    const handler = (_, state) => callback(state);
    electron.ipcRenderer.on("kemono:state-changed", handler);
    return () => electron.ipcRenderer.removeListener("kemono:state-changed", handler);
  },
  onKemonoProgress: (callback) => {
    const handler = (_, progress) => callback(progress);
    electron.ipcRenderer.on("kemono:progress", handler);
    return () => electron.ipcRenderer.removeListener("kemono:progress", handler);
  },
  megaRevivalDownload: (payload) => electron.ipcRenderer.invoke("mega:revival-download", payload),
  attachmentDownload: (payload) => electron.ipcRenderer.invoke("attachment:download", payload),
  attachmentTasks: () => electron.ipcRenderer.invoke("attachment:list"),
  attachmentControl: (payload) => electron.ipcRenderer.invoke("attachment:control", payload),
  attachmentClear: (payload) => electron.ipcRenderer.invoke("attachment:clear", payload),
  attachmentOpen: (taskId) => electron.ipcRenderer.invoke("attachment:open", { taskId }),
  attachmentImportPaths: (taskId) => electron.ipcRenderer.invoke("attachment:importPaths", { taskId }),
  softwareUpdateState: () => electron.ipcRenderer.invoke('software-update:state'),
  softwareUpdateConfigure: (settings) => electron.ipcRenderer.invoke('software-update:configure', settings),
  softwareUpdateCheck: () => electron.ipcRenderer.invoke('software-update:check'),
  softwareUpdateOpenRelease: () => electron.ipcRenderer.invoke('software-update:open'),
  softwareUpdateDismiss: (version) => electron.ipcRenderer.invoke('software-update:dismiss', version),
  onSoftwareUpdateState: (callback) => {
    const handler = (_event, state) => callback(state);
    electron.ipcRenderer.on('software-update:changed', handler);
    return () => electron.ipcRenderer.removeListener('software-update:changed', handler);
  },
  megaRevivalTasks: () => electron.ipcRenderer.invoke("mega:revival-list"),
  megaRevivalControl: (payload) => electron.ipcRenderer.invoke("mega:revival-control", payload),
  megaRevivalClear: (payload) => electron.ipcRenderer.invoke("mega:revival-clear", payload),
  megaRevivalOpen: (taskId) => electron.ipcRenderer.invoke("mega:revival-open", { taskId }),
  megaRevivalImportPaths: (taskId) => electron.ipcRenderer.invoke("mega:revival-importPaths", { taskId }),
  pawchiveListCreators: (options) => electron.ipcRenderer.invoke("pawchive:list-creators", options),
  pawchiveListPosts: (options) => electron.ipcRenderer.invoke("pawchive:list-posts", options),
  pawchiveGetPost: (post) => electron.ipcRenderer.invoke("pawchive:get-post", post),
  pawchiveSetFavorite: (payload) => electron.ipcRenderer.invoke("pawchive:set-favorite", payload),
  pawchiveMarkRead: (payload) => electron.ipcRenderer.invoke("pawchive:mark-read", payload),
  pawchiveCheckUpdates: () => electron.ipcRenderer.invoke("pawchive:check-updates"),
  pawchiveGetUpdates: (options) => electron.ipcRenderer.invoke("pawchive:get-updates", options),
  onPawchiveStateChanged: (callback) => {
    const handler = (_, state) => callback(state);
    electron.ipcRenderer.on("pawchive:state-changed", handler);
    return () => electron.ipcRenderer.removeListener("pawchive:state-changed", handler);
  },
  onPawchiveProgress: (callback) => {
    const handler = (_, progress) => callback(progress);
    electron.ipcRenderer.on("pawchive:progress", handler);
    return () => electron.ipcRenderer.removeListener("pawchive:progress", handler);
  },
  getCachedMods: (gameId) => electron.ipcRenderer.invoke("get-cached-mods", { gameId }),
  syncModMarket: (serverUrl, forceFullSync, gameId, auth = {}) => electron.ipcRenderer.invoke("sync-mod-market", {
    serverUrl,
    forceFullSync,
    gameId,
    authToken: auth?.token || "",
    authServerUrl: auth?.serverUrl || ""
  }),
  marketDownloadInstallMod: (payload) => electron.ipcRenderer.invoke("market:download-install-mod", payload),
  marketRetryInstallDownloadedMod: (payload) => electron.ipcRenderer.invoke("market:retry-install-downloaded-mod", payload),
  marketOpenDownloadedArchiveFolder: (payload) => electron.ipcRenderer.invoke("market:open-downloaded-archive-folder", payload),
  marketDownloadControl: (payload) => electron.ipcRenderer.invoke("market:download-control", payload),
  marketGetDownloadSettings: () => electron.ipcRenderer.invoke("market:get-download-settings"),
  marketSelectDownloadCacheDir: () => electron.ipcRenderer.invoke("market:select-download-cache-dir"),
  marketResetDownloadCacheDir: () => electron.ipcRenderer.invoke("market:reset-download-cache-dir"),
  onMarketDownloadProgress: (cb) => {
    const handler = (_, data) => cb(data);
    electron.ipcRenderer.on("market:download-progress", handler);
    return () => electron.ipcRenderer.removeListener("market:download-progress", handler);
  },
  downloadSourcePaths: (payload) => electron.ipcRenderer.invoke("downloads:source-paths", payload),
  marketRemoveDownloadedArchive: (payload) => electron.ipcRenderer.invoke("market:remove-downloaded-archive", payload),
  jobsList: () => electron.ipcRenderer.invoke("jobs:list"),
  jobsLog: (id) => electron.ipcRenderer.invoke("jobs:log", { id }),
  jobsCancel: (id) => electron.ipcRenderer.invoke("jobs:cancel", { id }),
  jobsRemove: (id) => electron.ipcRenderer.invoke("jobs:remove", { id }),
  jobsClear: () => electron.ipcRenderer.invoke("jobs:clear"),
  onJobsChanged: (cb) => {
    const handler = (_, data) => cb(data);
    electron.ipcRenderer.on("jobs:changed", handler);
    return () => electron.ipcRenderer.removeListener("jobs:changed", handler);
  },
  onJobsLog: (cb) => {
    const handler = (_, data) => cb(data);
    electron.ipcRenderer.on("jobs:log", handler);
    return () => electron.ipcRenderer.removeListener("jobs:log", handler);
  },
  setServerUrl: (url, options) => electron.ipcRenderer.invoke("set-server-url", url, options),
  setUiZoom: (zoom) => electron.ipcRenderer.invoke("set-ui-zoom", zoom),
  setNativeTheme: (mode) => electron.ipcRenderer.invoke("set-native-theme", mode),
  appearanceExport: (text) => electron.ipcRenderer.invoke("appearance:export", text),
  appearanceImport: () => electron.ipcRenderer.invoke("appearance:import"),
  setModMarketCardSize: (size) => electron.ipcRenderer.invoke("set-mod-market-card-size", size),
  setModDownloadImageRatio: (ratio) => electron.ipcRenderer.invoke("set-mod-download-image-ratio", ratio),
  setCompatibilityMode: (enabled) => electron.ipcRenderer.invoke("set-compatibility-mode", enabled),
  // Order saving APIs
  saveCharacterOrder: (characterOrder) => electron.ipcRenderer.invoke("save-character-order", characterOrder),
  saveModOrder: (characterName, modOrder) => electron.ipcRenderer.invoke("save-mod-order", { characterName, modOrder }),
  // Hotkey editing API
  saveHotkey: (characterName, modName, sectionName, newKey, relativePath) => electron.ipcRenderer.invoke("save-hotkey", { characterName, modName, sectionName, newKey, relativePath }),
  // Preset System APIs
  presetList: () => electron.ipcRenderer.invoke("preset:list"),
  presetCreate: (name, description, mods) => electron.ipcRenderer.invoke("preset:create", { name, description, mods }),
  presetDelete: (presetId) => electron.ipcRenderer.invoke("preset:delete", presetId),
  presetUpdate: (presetId, name, description, mods) => electron.ipcRenderer.invoke("preset:update", { presetId, name, description, mods }),
  presetActivate: (presetId) => electron.ipcRenderer.invoke("preset:activate", presetId),
  presetDeactivate: () => electron.ipcRenderer.invoke("preset:deactivate"),
  presetSnapshot: (presetId) => electron.ipcRenderer.invoke("preset:snapshot", presetId),
  // Mod Conflict Detection
  detectModConflicts: (characterName) => electron.ipcRenderer.invoke("detect-mod-conflicts", characterName),
  // Config Import/Export
  configExport: () => electron.ipcRenderer.invoke("config:export"),
  configImport: () => electron.ipcRenderer.invoke("config:import"),
  // Mod Auto-Update Detection
  // Multi-Game Management
  gameList: () => electron.ipcRenderer.invoke("game:list"),
  gameAdd: (game) => electron.ipcRenderer.invoke("game:add", game),
  gameSetLoaderEnabled: (payload) => electron.ipcRenderer.invoke("game:set-loader-enabled", payload),
  gameHotkeys: (gameId, loader) => electron.ipcRenderer.invoke("game:hotkeys", { gameId, loader }),
  gameSetHotkey: (payload) => electron.ipcRenderer.invoke("game:set-hotkey", payload),
  gameUpdate: (gameId, updates) => electron.ipcRenderer.invoke("game:update", { gameId, updates }),
  gameDelete: (gameId) => electron.ipcRenderer.invoke("game:delete", gameId),
  gameSwitch: (gameId) => electron.ipcRenderer.invoke("game:switch", gameId),
  gameSetHidden: (gameId, hidden, nextGameId) => electron.ipcRenderer.invoke("game:set-hidden", { gameId, hidden, nextGameId }),
  gameSelectFolder: (title, options) => electron.ipcRenderer.invoke("game:select-folder", title, options || {}),
  gameSelectExe: (title) => electron.ipcRenderer.invoke("game:select-exe", title),
  nevernessDx12Status: () => electron.ipcRenderer.invoke("neverness:dx12-status"),
  nevernessDx12SetMode: (mode) => electron.ipcRenderer.invoke("neverness:dx12-set-mode", mode),
  nevernessDx12LaunchLoader: () => electron.ipcRenderer.invoke("neverness:dx12-launch-loader"),
  nevernessDx12ReinstallLoader: () => electron.ipcRenderer.invoke("neverness:dx12-reinstall-loader"),
  nevernessDx12OpenPakFolder: () => electron.ipcRenderer.invoke("neverness:dx12-open-pak-folder"),
  nevernessDx12SelectDisabledModsDir: () => electron.ipcRenderer.invoke("neverness:dx12-select-disabled-mods-dir"),
  nevernessDx12ResetDisabledModsDir: () => electron.ipcRenderer.invoke("neverness:dx12-reset-disabled-mods-dir"),
  onNevernessPakToggleProgress: (cb) => {
    const handler = (_, data) => cb(data);
    electron.ipcRenderer.on("neverness:pak-toggle-progress", handler);
    return () => electron.ipcRenderer.removeListener("neverness:pak-toggle-progress", handler);
  },
  // v4.0: Generic file picker
  selectFile: (options) => electron.ipcRenderer.invoke("select-file", options),
  // v5.0: Listen for mod changes from overlay
  onModsChanged: (callback) => {
    const handler = (_, data) => callback(data);
    electron.ipcRenderer.on("mods-changed", handler);
    return () => electron.ipcRenderer.removeListener("mods-changed", handler);
  },
  onModToggleQueue: (callback) => {
    const handler = (_, data) => callback(data);
    electron.ipcRenderer.on("mod-toggle-queue", handler);
    return () => electron.ipcRenderer.removeListener("mod-toggle-queue", handler);
  },
  onHotkeysChanged: (callback) => {
    const listener = (_, data) => callback(data);
    electron.ipcRenderer.on("hotkeys-changed", listener);
    return () => electron.ipcRenderer.removeListener("hotkeys-changed", listener);
  },
  onOpenManagerTarget: (callback) => {
    electron.ipcRenderer.on("open-manager-target", (_, data) => callback(data));
    return () => electron.ipcRenderer.removeAllListeners("open-manager-target");
  },
  onGamesChanged: (callback) => {
    const handler = (_, data) => callback(data);
    electron.ipcRenderer.on("games-changed", handler);
    return () => electron.ipcRenderer.removeListener("games-changed", handler);
  },
  // Overlay hotkey management from main UI
  getOverlayHotkey: () => electron.ipcRenderer.invoke("get-overlay-hotkey"),
  setOverlayHotkey: (hotkey) => electron.ipcRenderer.invoke("set-overlay-hotkey", hotkey),
  toggleOverlayFromUI: () => electron.ipcRenderer.invoke("toggle-overlay-from-ui"),
  // Close behavior
  getCloseBehavior: () => electron.ipcRenderer.invoke("get-close-behavior"),
  setCloseBehavior: (behavior) => electron.ipcRenderer.invoke("set-close-behavior", behavior),
  getDefaultCharacters: (gameId) => electron.ipcRenderer.invoke("get-default-characters", { gameId }),
  // Dev: export marked mods list
  exportMarkedMods: (entries) => electron.ipcRenderer.invoke("export-marked-mods", entries),
  // Dev: mark-move feature
  markSelectDestFolder: () => electron.ipcRenderer.invoke("mark:select-dest-folder"),
  markMoveMods: (entries, destFolder) => electron.ipcRenderer.invoke("mark:move-mods", { entries, destFolder }),
  markRestoreMods: (moves) => electron.ipcRenderer.invoke("mark:restore-mods", { moves }),
  markGetMoveRecord: () => electron.ipcRenderer.invoke("mark:get-move-record"),
  // Batch import
  batchScanFolder: () => electron.ipcRenderer.invoke("batch:scan-folder"),
  batchSelectFiles: (options) => electron.ipcRenderer.invoke("batch:select-files", options || {}),
  batchScanPaths: (paths) => electron.ipcRenderer.invoke("batch:scan-paths", { paths }),
  batchDecryptAll: (payload) => electron.ipcRenderer.invoke("batch:decrypt-all", payload),
  batchAddMods: (payload) => electron.ipcRenderer.invoke("batch:add-mods", payload),
  managedPackageInstall: (payload) => electron.ipcRenderer.invoke("managed-package:install", payload || {}),
  onBatchDecryptProgress: (cb) => {
    const handler = (_, data) => cb(data);
    electron.ipcRenderer.on("batch:decrypt-progress", handler);
    return () => electron.ipcRenderer.removeListener("batch:decrypt-progress", handler);
  },
  // Market background poll (auto-reads config serverUrl)
  marketPoll: (auth = {}) => electron.ipcRenderer.invoke("market:poll", {
    authToken: auth?.token || "",
    authServerUrl: auth?.serverUrl || ""
  }),
  invalidateMarketRequests: (gameId) => electron.ipcRenderer.invoke("market:invalidate-requests", { gameId: gameId || "" }),
  // Feedback reply system
  fetchMyFeedback: (serverUrl, clientId) => electron.ipcRenderer.invoke("fetch-my-feedback", { serverUrl, clientId }),
  onBatchProgress: (cb) => {
    const handler = (_, data) => cb(data);
    electron.ipcRenderer.on("batch:progress", handler);
    return () => electron.ipcRenderer.removeListener("batch:progress", handler);
  },
  // Mod meta (tags + notes). Available to all users — dev mode is only required
  // for AI suggestions and server-side tag syncing.
  getModMeta: (modPath) => electron.ipcRenderer.invoke("mod:get-meta", { modPath }),
  setModMeta: (modPath, payload) => electron.ipcRenderer.invoke("mod:set-meta", { modPath, ...payload || {} }),
  // Developer mode: tag system & mod migration
  devGetModTags: (modPath) => electron.ipcRenderer.invoke("dev:get-mod-tags", { modPath }),
  devSetModTags: (modPath, tags) => electron.ipcRenderer.invoke("dev:set-mod-tags", { modPath, tags }),
  devCopyModInfo: (modPath, meta) => electron.ipcRenderer.invoke("dev:copy-mod-info", { modPath, ...meta || {} }),
  devImportModInfo: (modPath) => electron.ipcRenderer.invoke("dev:import-mod-info", { modPath }),
  devMarkMod: (gameId, characterName, modName, modPath) => electron.ipcRenderer.invoke("dev:mark-mod", { gameId, characterName, modName, modPath }),
  devUnmarkMod: (gameId, characterName, modName) => electron.ipcRenderer.invoke("dev:unmark-mod", { gameId, characterName, modName }),
  devGetMarkedMods: (gameId) => electron.ipcRenderer.invoke("dev:get-marked-mods", { gameId }),
  onMarkedModsChanged: (callback) => {
    const handler = (_, data) => callback(data);
    electron.ipcRenderer.on("marked-mods-changed", handler);
    return () => electron.ipcRenderer.removeListener("marked-mods-changed", handler);
  },
  devSelectMigrateDest: () => electron.ipcRenderer.invoke("dev:select-migrate-dest"),
  devMigrateMods: (gameId, destFolder) => electron.ipcRenderer.invoke("dev:migrate-mods", { gameId, destFolder }),
  devMigrateModsBack: (gameId) => electron.ipcRenderer.invoke("dev:migrate-mods-back", { gameId }),
  devGetMigratedMods: (gameId) => electron.ipcRenderer.invoke("dev:get-migrated-mods", { gameId }),
  // Fix tool
  fixGetExePath: (gameId) => electron.ipcRenderer.invoke("fix:get-exe-path", { gameId }),
  fixRunAll: (mode = "external", gameId) => electron.ipcRenderer.invoke("fix:run-all", { mode, gameId }),
  fixRunCharacter: (characterName, mode = "external", gameId) => electron.ipcRenderer.invoke("fix:run-character", { characterName, mode, gameId }),
  fixRunMod: (characterName, modName, mode = "external", gameId) => electron.ipcRenderer.invoke("fix:run-mod", { characterName, modName, mode, gameId }),
  fixSelectCustomExe: (gameId) => electron.ipcRenderer.invoke("fix:select-custom-exe", { gameId }),
  resetCharacterIni: (characterName) => electron.ipcRenderer.invoke("persist-bridge-reset-character", characterName),
  resetModIni: (characterName, modName) => electron.ipcRenderer.invoke("persist-bridge-reset-mod", { characterName, modName }),
  listModIniBackups: (characterName, modName) => electron.ipcRenderer.invoke("ini-backup:list-mod", { characterName, modName }),
  restoreModIniBackup: (characterName, modName, stamp) => electron.ipcRenderer.invoke("ini-backup:restore-mod", { characterName, modName, stamp }),
  overlayGetSettings: () => electron.ipcRenderer.invoke("overlay-get-settings"),
  overlayUpdateSettings: (updates) => electron.ipcRenderer.invoke("overlay-update-settings", updates),
  clearPersistCache: (gameId) => electron.ipcRenderer.invoke("persist-bridge-clear-cache", gameId),
  persistBridgeGames: () => electron.ipcRenderer.invoke("persist-bridge-games"),
  persistBridgeList: (gameId, options) => electron.ipcRenderer.invoke("persist-bridge-list", gameId, options),
  persistBridgeMod: (gameId, characterName, modName, refresh = false) => electron.ipcRenderer.invoke("persist-bridge-mod", { gameId, characterName, modName, refresh }),
  persistBridgeSetEnabled: (gameId, enabled) => electron.ipcRenderer.invoke("persist-bridge-set-enabled", { gameId, enabled }),
  persistBridgeExportLegacy: (gameId) => electron.ipcRenderer.invoke("persist-bridge-export-legacy", gameId),
  persistBridgeRestore: (gameId, id) => electron.ipcRenderer.invoke("persist-bridge-restore", { gameId, id }),
  persistBridgeDelete: (gameId, ids) => electron.ipcRenderer.invoke("persist-bridge-delete", { gameId, ids }),
  devGetDevKitStatus: () => electron.ipcRenderer.invoke("dev:get-devkit-status"),
  devUnlock: (password) => electron.ipcRenderer.invoke("dev:unlock", password),
  devLock: () => electron.ipcRenderer.invoke("dev:lock"),
  // Dev: Publish mod to market
  devGetPublishConfig: () => electron.ipcRenderer.invoke("dev:get-publish-config"),
  devSavePublishConfig: (cfg) => electron.ipcRenderer.invoke("dev:save-publish-config", cfg),
  devGetModPreview: (modFolderPath) => electron.ipcRenderer.invoke("dev:get-mod-preview", { modFolderPath }),
  devGetMarketPublishKey: (payload) => electron.ipcRenderer.invoke("dev:get-market-publish-key", payload),
  devPublishMod: (params) => electron.ipcRenderer.invoke("dev:publish-mod", params),
  devCancelPublish: (params) => electron.ipcRenderer.invoke("dev:cancel-publish", params),
  onPublishProgress: (cb, taskId = null) => {
    const handler = (_, payload) => {
      if (payload && typeof payload === "object" && Object.prototype.hasOwnProperty.call(payload, "taskId")) {
        if (taskId && payload.taskId !== taskId) return;
        cb(payload.data || "");
        return;
      }
      if (!taskId) cb(payload);
    };
    electron.ipcRenderer.on("dev:publish-progress", handler);
    return () => electron.ipcRenderer.removeListener("dev:publish-progress", handler);
  },
  onPublishDone: (cb, taskId = null) => {
    const handler = (_, payload) => {
      if (payload && typeof payload === "object" && Object.prototype.hasOwnProperty.call(payload, "taskId")) {
        if (taskId && payload.taskId !== taskId) return;
        cb(payload);
        return;
      }
      if (!taskId) cb(payload);
    };
    electron.ipcRenderer.on("dev:publish-done", handler);
    return () => electron.ipcRenderer.removeListener("dev:publish-done", handler);
  },
  // Peek disguised MP4 mod name
  peekDisguisedModName: (filePath) => electron.ipcRenderer.invoke("peek-disguised-mod-name", { filePath }),
  // Dev: Log management
  devSaveLog: (params) => electron.ipcRenderer.invoke("dev:save-log", params),
  devOpenLogsFolder: () => electron.ipcRenderer.invoke("dev:open-logs-folder"),
  // Dev: Batch cloud operations (upload / replace links)
  devListLocalMods: (params) => electron.ipcRenderer.invoke("dev:list-local-mods", params),
  devBatchCloudOp: (params) => electron.ipcRenderer.invoke("dev:batch-cloud-op", params),
  devFillMissingImages: (params) => electron.ipcRenderer.invoke("dev:fill-missing-images", params),
  devAiSuggest: (params) => electron.ipcRenderer.invoke("dev:ai-suggest", params),
  devExportEncryptedMod: (params) => electron.ipcRenderer.invoke("dev:export-encrypted-mod", params),
  devSaveAiTags: (params) => electron.ipcRenderer.invoke("dev:save-ai-tags", params),
  devLoadAiTags: (params) => electron.ipcRenderer.invoke("dev:load-ai-tags", params),
  devSaveAiSuggestCache: (params) => electron.ipcRenderer.invoke("dev:save-ai-suggest-cache", params),
  devLoadAiSuggestCache: (params) => electron.ipcRenderer.invoke("dev:load-ai-suggest-cache", params),
  onBatchCloudProgress: (cb) => {
    const handler = (_, data) => cb(data);
    electron.ipcRenderer.on("dev:batch-progress", handler);
    return () => electron.ipcRenderer.removeListener("dev:batch-progress", handler);
  },
  onBatchCloudDone: (cb) => {
    const handler = (_, data) => cb(data);
    electron.ipcRenderer.on("dev:batch-done", handler);
    return () => electron.ipcRenderer.removeListener("dev:batch-done", handler);
  },
  // Autoinstall (Setup Wizard)
  xxmiStatus: (gameId) => electron.ipcRenderer.invoke("xxmi:status", gameId),
  gameUpdateState: (gameId) => electron.ipcRenderer.invoke("game-updates:state", gameId),
  gameUpdateCheck: (options) => electron.ipcRenderer.invoke("game-updates:check", options),
  gameUpdateConfigure: (options) => electron.ipcRenderer.invoke("game-updates:configure", options),
  onGameUpdatesChanged: (callback) => {
    const handler = (_, value) => callback(value);
    electron.ipcRenderer.on("game-updates:changed", handler);
    return () => electron.ipcRenderer.removeListener("game-updates:changed", handler);
  },
  xxmiInstall: (opts) => electron.ipcRenderer.invoke("xxmi:install", opts),
  xxmiForkSwitch: (opts) => electron.ipcRenderer.invoke("xxmi:fork-switch", opts),
  xxmiForkUpdate: (opts) => electron.ipcRenderer.invoke("xxmi:fork-update", opts),
  xxmiUpdateOfficial: (opts) => electron.ipcRenderer.invoke("xxmi:update-official", opts),
  onXxmiProgress: (cb) => {
    const handler = (_, data) => cb(data);
    electron.ipcRenderer.on("xxmi:progress", handler);
    return () => electron.ipcRenderer.removeListener("xxmi:progress", handler);
  },
  onXxmiChanged: (cb) => {
    const handler = (_, data) => cb(data);
    electron.ipcRenderer.on("xxmi:changed", handler);
    return () => electron.ipcRenderer.removeListener("xxmi:changed", handler);
  },
  autoinstallGetBundledPackages: () => electron.ipcRenderer.invoke("autoinstall:get-bundled-packages"),
  autoinstallSelectFolder: (title, options) => electron.ipcRenderer.invoke("autoinstall:select-folder", title, options || {}),
  autoinstallSelectZip: (title) => electron.ipcRenderer.invoke("autoinstall:select-zip", title),
  autoinstallSelectUpdateSource: (title) => electron.ipcRenderer.invoke("autoinstall:select-update-source", title),
  autoinstallSelectModSource: (title) => electron.ipcRenderer.invoke("autoinstall:select-mod-source", title),
  autoinstallInstallXxmi: (opts) => electron.ipcRenderer.invoke("autoinstall:install-xxmi", opts),
  autoinstallInstallNemi: (opts) => electron.ipcRenderer.invoke("autoinstall:install-nemi", opts),
  autoinstallInstallGamePackage: (opts) => electron.ipcRenderer.invoke("autoinstall:install-game-package", opts),
  autoinstallConfigureXxmi: (opts) => electron.ipcRenderer.invoke("autoinstall:configure-xxmi", opts),
  autoinstallApplyPaths: (opts) => electron.ipcRenderer.invoke("autoinstall:apply-paths", opts),
  autoinstallImportMods: (opts) => electron.ipcRenderer.invoke("autoinstall:import-mods", opts),
  autoinstallUpdateXxmi: (opts) => electron.ipcRenderer.invoke("autoinstall:update-xxmi", opts),
  autoinstallUpdateGamePackage: (opts) => electron.ipcRenderer.invoke("autoinstall:update-game-package", opts),
  maintenanceExportDiagnostics: () => electron.ipcRenderer.invoke("maintenance:export-diagnostics"),
  maintenanceListCaches: () => electron.ipcRenderer.invoke("maintenance:list-caches"),
  maintenanceClearCache: (id) => electron.ipcRenderer.invoke("maintenance:clear-cache", id),
  texturesScan: (opts) => electron.ipcRenderer.invoke("textures:scan", opts),
  texturesOptimize: (opts) => electron.ipcRenderer.invoke("textures:optimize", opts),
  texturesCancel: () => electron.ipcRenderer.invoke("textures:cancel"),
  texturesRestore: (opts) => electron.ipcRenderer.invoke("textures:restore", opts),
  texturesDiscard: (opts) => electron.ipcRenderer.invoke("textures:discard", opts),
  onTexturesProgress: (cb) => {
    const handler = (_, data) => cb(data);
    electron.ipcRenderer.on("textures:progress", handler);
    return () => electron.ipcRenderer.removeListener("textures:progress", handler);
  },
  autoinstallDetectGamePath: (gameId) => electron.ipcRenderer.invoke("autoinstall:detect-game-path", gameId),
  onAutoinstallProgress: (cb) => {
    const handler = (_, data) => cb(data);
    electron.ipcRenderer.on("autoinstall:progress", handler);
    return () => electron.ipcRenderer.removeListener("autoinstall:progress", handler);
  },

};
if (process.contextIsolated) {
  try {
    electron.contextBridge.exposeInMainWorld("electron", preload.electronAPI);
    electron.contextBridge.exposeInMainWorld("api", api);
  } catch (error) {
    console.error(error);
  }
} else {
  window.electron = preload.electronAPI;
  window.api = api;
}
