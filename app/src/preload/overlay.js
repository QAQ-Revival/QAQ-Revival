const { contextBridge, ipcRenderer } = require("electron");

contextBridge.exposeInMainWorld("overlayApi", {
  i18nGetLanguage: () => ipcRenderer.invoke("i18n:get-language"),
  i18nSetLanguage: (language) =>
    ipcRenderer.invoke("i18n:set-language", language),
  onLanguageChanged(callback) {
    const listener = (_event, language) => callback(language);
    ipcRenderer.on("i18n:language-changed", listener);
    return () => ipcRenderer.removeListener("i18n:language-changed", listener);
  },
  getCharacters: () => ipcRenderer.invoke("overlay-get-characters"),
  getActivity: () => ipcRenderer.invoke("overlay-get-activity"),
  getHotkey: () => ipcRenderer.invoke("get-overlay-hotkey"),
  getMods: (characterName) =>
    ipcRenderer.invoke("overlay-get-mods", characterName),
  confirmModConflicts: (characterName) => ipcRenderer.invoke("confirm-mod-conflicts", { characterName, overlay: true }),
  toggleMod: (characterName, modName, enabled, options) =>
    ipcRenderer.invoke("overlay-toggle-mod", {
      characterName,
      modName,
      enabled,
      displace: options?.displace === true,
    }),
  setModMarked: (characterName, modName, marked) =>
    ipcRenderer.invoke("overlay-set-mod-marked", {
      characterName,
      modName,
      marked,
    }),
  triggerReload: () => ipcRenderer.invoke("overlay-trigger-reload"),
  getSettings: () => ipcRenderer.invoke("overlay-get-settings"),
  updateSettings: (updates) =>
    ipcRenderer.invoke("overlay-update-settings", updates),
  applyHotkey: (payload) => ipcRenderer.invoke("overlay-apply-hotkey", payload),
  hideOverlay: () => ipcRenderer.invoke("overlay-hide"),
  openModFolder: (characterName, modName) =>
    ipcRenderer.invoke("open-mod-folder", { characterName, modName }),
  pinMod: (characterName, modName, pinned) =>
    ipcRenderer.invoke("pin-mod", { characterName, modName, pinned }),
  openManagerView: (characterName, modName) =>
    ipcRenderer.invoke("overlay-open-manager-view", { characterName, modName }),
  getPresets: () => ipcRenderer.invoke("overlay-get-presets"),
  activatePreset: (presetName) =>
    ipcRenderer.invoke("overlay-activate-preset", presetName),
  getQuickStatus: () => ipcRenderer.invoke("overlay-quick-status"),
  toggleQuickPauseAll: () => ipcRenderer.invoke("overlay-quick-toggle-all"),
  toggleQuickCharacter: (characterName) =>
    ipcRenderer.invoke("overlay-quick-toggle-character", characterName),
  getModControls: () => ipcRenderer.invoke("overlay-mod-controls"),
  useModControl: (action) => ipcRenderer.invoke("overlay-mod-control-use", action),
  togglePin: (pinned) => ipcRenderer.invoke("overlay-toggle-pin", pinned),
  changeHotkey: (hotkey) => ipcRenderer.invoke("overlay-change-hotkey", hotkey),
  getModDetails: (characterName, modName, refresh = false) =>
    ipcRenderer.invoke("get-mod-details", { characterName, modName, refresh }),
  translateHotkeyNames: (names) =>
    ipcRenderer.invoke("overlay-translate-hotkey-names", names),
  showSide: (opts) => ipcRenderer.invoke("overlay-show-side", opts || {}),
  hideSide: () => ipcRenderer.invoke("overlay-hide-side"),
  updateSide: (content) => ipcRenderer.invoke("overlay-update-side", content),
  resizeOverlay: (scale) => ipcRenderer.invoke("overlay-resize-window", scale),
  onSideContent: (callback) =>
    ipcRenderer.on("side-panel-content", (_, data) => callback(data)),
  onSideHidden: (callback) =>
    ipcRenderer.on("overlay-side-hidden", (_, data) => callback(data)),
  selectCharFromSide: (charName) =>
    ipcRenderer.invoke("overlay-select-char-from-side", charName),
  onSelectChar: (callback) =>
    ipcRenderer.on("overlay-char-selected", (_, charName) =>
      callback(charName),
    ),
  resizeSide: (width) => ipcRenderer.invoke("overlay-resize-side", width),
  onCoversChanged: (callback) =>
    ipcRenderer.on("covers-changed", () => callback()),
  onPresetsChanged: (callback) =>
    ipcRenderer.on("presets-changed", () => callback()),
  onGamesChanged: (callback) =>
    ipcRenderer.on("games-changed", (_, data) => callback(data)),
  onWindowShown: (callback) =>
    ipcRenderer.on("overlay-window-shown", () => callback()),
  onWindowHidden: (callback) =>
    ipcRenderer.on("overlay-window-hidden", () => callback()),
  onOverlayScaleChanged: (callback) =>
    ipcRenderer.on("overlay-scale-changed", (_, data) => callback(data)),
  onMarkedModsChanged: (callback) =>
    ipcRenderer.on("marked-mods-changed", (_, data) => callback(data)),
  onModsChanged: (callback) =>
    ipcRenderer.on("mods-changed", (_, data) => callback(data)),
  onModToggleQueue: (callback) =>
    ipcRenderer.on("mod-toggle-queue", (_, data) => callback(data)),
  onHotkeysChanged: (callback) =>
    ipcRenderer.on("hotkeys-changed", (_, data) => callback(data)),
  fixRunMod: (characterName, modName) =>
    ipcRenderer.invoke("fix:run-mod", { characterName, modName }),
  resetModIni: (characterName, modName) =>
    ipcRenderer.invoke("persist-bridge-reset-mod", { characterName, modName }),
  resetCharacterIni: (characterName) =>
    ipcRenderer.invoke("persist-bridge-reset-character", characterName),
});
