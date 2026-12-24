"use strict";

// The folder of an importer: d3d11.dll, d3dx.ini, Core/ and ShaderFixes/ from the official packages, next to the
// user's Mods, d3dx_user.ini and QAQR's bridges (qaqm/). It is the parent of the game's Mods folder, wherever that is.
const fs = require("node:fs");
const path = require("node:path");
const { RUNTIME, CONFIG, LOADER, setIniValue, coreVersion, isFile } = require("../importer-launch.cjs");
const { replaceFiles, writeAtomic, plain } = require("../../install/mi-forks.cjs");
const { PROFILES, DEFAULTS } = require("./profiles.cjs");
// What an update may write. Everything else in the folder is the user's or QAQR's.
const OWNED = /^(?:Core|ShaderFixes)\//i;
// A repaired EFMI Core compiles this shader itself. Without the repair's source it would go on being used.
const COMPILED = "Core/EFMI/Shaders/MergedSkeleton_InstanceConfigOverrider_ConstantBuffer.cs_5_0.8000.bin";

function rootOf(modsPath) {
  const folder = modsPath ? path.resolve(modsPath) : "";
  return path.basename(folder).toLowerCase() === "mods" ? path.dirname(folder) : "";
}
const isInstalled = (root, gameId) => !!root && [RUNTIME, CONFIG, PROFILES[gameId].coreScript].every(name => isFile(path.join(root, name)));
const installedVersion = (root, gameId) => root ? coreVersion(path.join(root, PROFILES[gameId].coreScript)) : null;

// The files Core/auto_update.xcmd deletes in one of its sections. Only below Core or ShaderFixes, never those themselves.
function deletions(script, section) {
  const found = [];
  let current = "";
  for (const line of String(script || "").split(/\r?\n/)) {
    const head = /^\s*\[([^\]]+)\]/.exec(line);
    if (head) current = head[1].trim().toLowerCase();
    const value = current === section.toLowerCase() && /^\s*delete\s*=\s*(.+?)\s*$/i.exec(line)?.[1];
    if (!value) continue;
    const parts = value.split(/[\\/]+/).filter(part => part && part !== "." && part !== "..");
    if (parts.length > 1 && OWNED.test(parts.join("/"))) found.push(parts.join("/"));
  }
  return found;
}
// The files at or below a relative path, as they are on disk.
function below(root, relative) {
  const target = path.join(root, relative);
  if (isFile(target)) return [relative];
  try {
    return fs.readdirSync(target, { recursive: true, withFileTypes: true }).filter(entry => entry.isFile())
      .map(entry => path.relative(root, path.join(entry.parentPath, entry.name)).split(path.sep).join("/"));
  } catch {
    return [];
  }
}
// Puts an official Core package into the folder. Files of the user in ShaderFixes and an existing d3dx.ini stay.
// Everything is written together or not at all.
function installCore(root, gameId, bundle) {
  const script = bundle.files["Core/auto_update.xcmd"] ? fs.readFileSync(bundle.files["Core/auto_update.xcmd"], "utf8") : "";
  const plans = new Map(["PreInstall", "PostInstall"].flatMap(section => deletions(script, section))
    .flatMap(relative => below(root, relative)).map(relative => [relative, null]));
  if (gameId === "endfield" && isFile(path.join(root, COMPILED))) plans.set(COMPILED, null);
  for (const [relative, file] of Object.entries(bundle.files)) if (OWNED.test(relative)) plans.set(relative, fs.readFileSync(file));
  if (!isFile(path.join(root, CONFIG))) {
    const text = DEFAULTS.reduce((current, change) => setIniValue(current, ...change), fs.readFileSync(bundle.files[CONFIG], "latin1"));
    plans.set(CONFIG, Buffer.from(text, "latin1"));
  }
  const same = (relative, bytes) => bytes === null ? !isFile(path.join(root, relative)) : isFile(path.join(root, relative)) && fs.readFileSync(path.join(root, relative)).equals(bytes);
  const changed = [...plans].filter(([relative, bytes]) => !same(relative, bytes)).map(([relative, bytes]) => ({ relative, bytes }));
  fs.mkdirSync(path.join(root, "Mods"), { recursive: true });
  plain(root);
  if (changed.length) replaceFiles(root, changed);
  return changed.length;
}
// Before every start: the values the runtime cannot do without, and the leftovers the package asks to have removed.
function prepareConfig(root, gameId, { target, screen }) {
  const file = path.join(root, CONFIG), before = fs.readFileSync(file, "latin1");
  const values = [["Loader", "target", target], ["Loader", "loader", LOADER], ...PROFILES[gameId].ini,
    ...(screen ? [["System", "screen_width", String(screen.width)], ["System", "screen_height", String(screen.height)]] : [])];
  const next = values.reduce((text, change) => setIniValue(text, ...change), before);
  if (next !== before) writeAtomic(file, Buffer.from(next, "latin1"));
  let script = "";
  try {
    script = fs.readFileSync(path.join(root, "Core/auto_update.xcmd"), "utf8");
  } catch { /* A package without one has nothing to remove. */ }
  for (const relative of deletions(script, "PreLaunch")) if (isFile(path.join(root, relative))) fs.rmSync(path.join(root, relative), { force: true });
}
module.exports = { rootOf, isInstalled, installedVersion, installCore, prepareConfig, deletions };
