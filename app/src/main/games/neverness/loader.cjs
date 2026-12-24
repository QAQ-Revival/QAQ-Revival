"use strict";

// The Pak loader QAQR ships for Neverness to Everness: "Game start.exe" opens the official launcher and lets the
// client accept packages without the publisher's signature, through a plugin beside the client.
const fs = require("node:fs");
const path = require("node:path");
const { fileHash } = require("../pak/hash.cjs");
const FOLDER = "Neverness to Everness Mod Loader";
const EXECUTABLE = "Game start.exe";
const PLUGIN = "UniversalSigBypasser.asi";
function bundledFolder() {
  const { getBundledResourceCandidates } = require("../../characters/catalog.cjs");
  return getBundledResourceCandidates("dx12", "neverness-to-everness").map(root => path.join(root, FOLDER)).find(folder => fs.existsSync(path.join(folder, EXECUTABLE))) || "";
}
const find = () => {
  const folder = bundledFolder();
  return folder && path.join(folder, EXECUTABLE);
};
// The loader reads its settings from its own folder. The shipped copy may sit in a protected folder and is replaced
// by updates, so it runs from the data folder.
function runtimeCopy(source, target) {
  for (const entry of fs.readdirSync(source, { recursive: true, withFileTypes: true })) {
    if (!entry.isFile()) continue;
    const from = path.join(entry.parentPath, entry.name), to = path.join(target, path.relative(source, from));
    if (entry.name.toLowerCase() === "config.ini" || fileHash(from) === fileHash(to)) continue;
    fs.mkdirSync(path.dirname(to), { recursive: true });
    fs.copyFileSync(from, to);
  }
}
function prepare({ file, client, stateRoot }) {
  if (!client.launcher) throw Error(require("../../../shared/i18n/core.cjs").t("backend.pak.officialLauncherMissing"));
  const bundled = bundledFolder();
  let executable = file;
  if (bundled && path.resolve(path.dirname(file)) === path.resolve(bundled)) {
    const target = path.join(stateRoot, "Loader");
    runtimeCopy(bundled, target);
    executable = path.join(target, EXECUTABLE);
  }
  const folder = path.dirname(executable);
  fs.writeFileSync(path.join(folder, "config.ini"), ["[Settings]", "Lang=CN", `Launcher=${client.launcher}`, "WindowW=500", "WindowH=430", "Target=HTGame.exe", "DllName=MyCustomLoader.dll", ""].join("\r\n"));
  const plugin = [path.join(folder, "plugins", PLUGIN), bundled && path.join(bundled, "plugins", PLUGIN)].find(item => item && fs.existsSync(item));
  return {
    file: executable, args: [],
    extras: plugin ? [{ source: plugin, file: path.join(client.win64, "plugins", PLUGIN), sha256: fileHash(plugin) }] : []
  };
}
module.exports = { defaultName: EXECUTABLE, PLUGIN, find, prepare, bundledFolder };
