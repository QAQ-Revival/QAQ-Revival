"use strict";

const { main, pass, push } = require("./schema.cjs");

module.exports = [
  main("batchScanFolder", "batch:scan-folder"),
  main("batchSelectFiles", "batch:select-files", (options) => options || {}),
  main("batchScanPaths", "batch:scan-paths", (paths) => ({ paths })),
  main("batchDecryptAll", "batch:decrypt-all", pass),
  main("batchAddMods", "batch:add-mods", pass),
  main("managedPackageInstall", "managed-package:install", (payload) => payload || {}),
  main("peekDisguisedModName", "peek-disguised-mod-name", (filePath) => ({ filePath })),
  main("xxmiStatus", "xxmi:status", pass),
  main("gameUpdateState", "game-updates:state", pass),
  main("gameUpdateCheck", "game-updates:check", pass),
  main("gameUpdateConfigure", "game-updates:configure", pass),
  main("xxmiInstall", "xxmi:install", pass),
  main("xxmiForkSwitch", "xxmi:fork-switch", pass),
  main("xxmiForkUpdate", "xxmi:fork-update", pass),
  main("xxmiUpdateOfficial", "xxmi:update-official", pass),
  push("onBatchDecryptProgress", "batch:decrypt-progress"),
  push("onBatchProgress", "batch:progress"),
  push("onGameUpdatesChanged", "game-updates:changed"),
  push("onXxmiProgress", "xxmi:progress"),
  push("onXxmiChanged", "xxmi:changed"),
];
