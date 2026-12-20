"use strict";

const { main, overlay, both, pass, push } = require("./schema.cjs");

module.exports = [
  both("getOverlayHotkey", "get-overlay-hotkey", undefined, "getHotkey"),
  main("setOverlayHotkey", "set-overlay-hotkey", pass),
  main("toggleOverlayFromUI", "toggle-overlay-from-ui"),
  both("overlayGetSettings", "overlay-get-settings", undefined, "getSettings"),
  both("overlayUpdateSettings", "overlay-update-settings", pass, "updateSettings"),
  overlay("getCharacters", "overlay-get-characters"),
  overlay("getActivity", "overlay-get-activity"),
  overlay("getMods", "overlay-get-mods", pass),
  overlay("toggleMod", "overlay-toggle-mod", (characterName, modName, enabled, options) => ({
    characterName,
    modName,
    enabled,
    displace: options?.displace === true
  })),
  overlay("setModMarked", "overlay-set-mod-marked", (characterName, modName, marked) => ({
    characterName,
    modName,
    marked
  })),
  overlay("triggerReload", "overlay-trigger-reload"),
  overlay("applyHotkey", "overlay-apply-hotkey", pass),
  overlay("hideOverlay", "overlay-hide"),
  overlay("openManagerView", "overlay-open-manager-view", (characterName, modName) => ({ characterName, modName })),
  overlay("getPresets", "overlay-get-presets"),
  overlay("activatePreset", "overlay-activate-preset", pass),
  overlay("getQuickStatus", "overlay-quick-status"),
  overlay("toggleQuickPauseAll", "overlay-quick-toggle-all"),
  overlay("toggleQuickCharacter", "overlay-quick-toggle-character", pass),
  overlay("getModControls", "overlay-mod-controls"),
  overlay("useModControl", "overlay-mod-control-use", pass),
  overlay("togglePin", "overlay-toggle-pin", pass),
  overlay("changeHotkey", "overlay-change-hotkey", pass),
  overlay("translateHotkeyNames", "overlay-translate-hotkey-names", pass),
  overlay("showSide", "overlay-show-side", (opts) => opts || {}),
  overlay("hideSide", "overlay-hide-side"),
  overlay("updateSide", "overlay-update-side", pass),
  overlay("resizeOverlay", "overlay-resize-window", pass),
  overlay("selectCharFromSide", "overlay-select-char-from-side", pass),
  overlay("resizeSide", "overlay-resize-side", pass),
  push("onOpenManagerTarget", "open-manager-target"),
  push("onSideContent", "side-panel-content", "overlay"),
  push("onSideHidden", "overlay-side-hidden", "overlay"),
  push("onSelectChar", "overlay-char-selected", "overlay"),
  push("onCoversChanged", "covers-changed", "overlay", () => []),
  push("onPresetsChanged", "presets-changed", "overlay", () => []),
  push("onWindowShown", "overlay-window-shown", "overlay", () => []),
  push("onWindowHidden", "overlay-window-hidden", "overlay", () => []),
  push("onOverlayScaleChanged", "overlay-scale-changed", "overlay"),
];
