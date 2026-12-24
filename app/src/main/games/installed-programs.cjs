"use strict";

// What Windows lists as installed, and Steam's libraries: where a launcher put itself when it is not in a usual folder.
const fs = require("node:fs");
const path = require("node:path");
const { execFileSync } = require("node:child_process");
const UNINSTALL = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
const ROOTS = [`HKLM\\${UNINSTALL}`, `HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall`, `HKCU\\${UNINSTALL}`];
// reg.exe answers in the system's code page. A folder with Chinese characters is not UTF-8 there.
function decode(bytes) {
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return new TextDecoder("gb18030").decode(bytes);
  }
}
function query(args) {
  try {
    return decode(execFileSync("reg", ["query", ...args], { windowsHide: true, stdio: ["ignore", "pipe", "ignore"], timeout: 8000 }));
  } catch {
    return "";
  }
}
function parseValues(text) {
  return Object.fromEntries([...text.matchAll(/^\s+(\S+)\s+REG_(?:EXPAND_)?SZ\s+(.+?)\s*$/gm)].map(match => [match[1], match[2]]));
}
// The folder an uninstall entry of that exact key name records.
function installFolder(keyName, run = query) {
  for (const root of ROOTS) {
    const values = parseValues(run([`${root}\\${keyName}`]));
    const icon = String(values.DisplayIcon || "").replace(/,-?\d+$/, "").replace(/^"|"$/g, "");
    const folder = String(values.InstallLocation || "").replace(/^"|"$/g, "") || (path.win32.isAbsolute(icon) ? path.win32.dirname(icon) : "");
    if (folder) return path.normalize(folder);
  }
  return "";
}
const readText = file => {
  try {
    return fs.readFileSync(file, "utf8");
  } catch {
    return "";
  }
};
const vdf = (text, name) => [...text.matchAll(new RegExp(`"${name}"\\s+"((?:[^"\\\\]|\\\\.)*)"`, "gi"))].map(match => match[1].replace(/\\(.)/g, "$1"));
// The installation folder of a Steam app in any library.
function steamFolder(appId, run = query) {
  const steam = parseValues(run(["HKCU\\Software\\Valve\\Steam", "/v", "SteamPath"])).SteamPath;
  if (!steam) return "";
  for (const library of new Set([path.normalize(steam), ...vdf(readText(path.join(steam, "steamapps", "libraryfolders.vdf")), "path")])) {
    const [folder] = vdf(readText(path.join(library, "steamapps", `appmanifest_${appId}.acf`)), "installdir");
    if (folder && !/[\\/]|^\.\.?$/.test(folder)) return path.join(library, "steamapps", "common", folder);
  }
  return "";
}
const DRIVES = ["C", "D", "E", "F", "G"].map(letter => `${letter}:\\`);

module.exports = { installFolder, steamFolder, query, parseValues, DRIVES };
