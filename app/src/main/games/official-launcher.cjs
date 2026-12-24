"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { execFileSync } = require("node:child_process");

const HOYO_GAMES = new Set(["genshin-impact", "zzz", "honkai-star-rail"]);
const LAUNCHER_FOLDERS = {
  arknights: ["Hypergryph Launcher"],
  // China (Hypergryph Launcher) and global (GRYPHLINK) launchers install into different default folders.
  endfield: ["Hypergryph Launcher", "GRYPHLINK"],
  "wuthering-waves": ["Wuthering Waves", "Kuro Games/Wuthering Waves", "KRInstall/Wuthering Waves"],
  "neverness-to-everness": ["Neverness To Everness", "Hotta/Neverness To Everness", "Perfect World Games/Neverness To Everness"],
  "silver-palace": ["SilverPalaceLauncherCN", "SilverPalaceLauncherGlobal", "SilverPalaceLauncherBilibili"]
};
const NTE_LAUNCHERS = ["NTELauncher.exe", "NTEGlobalLauncher.exe", "NTETWLauncher.exe"];
// Each launcher records its folder as install_path under HKCU\Software\<vendor>\Launcher\<hash>.
const LAUNCHER_REGISTRY = { arknights: ["Hypergryph"], endfield: ["Hypergryph", "GRYPHLINK"] };
// Client folders under <launcher>\games: China and global builds.
const ENDFIELD_GAME_FOLDERS = ["Arknights Endfield", "EndField Game"];
const ENDFIELD_STEAM_APP = "4732690";

// String values named `name` under `key` (and its subkeys when `recursive`).
function readRegistryStrings(key, name, recursive = false) {
  let output;
  try {
    output = execFileSync("reg", ["query", key, ...(recursive ? ["/s"] : []), "/v", name],
      { encoding: "utf8", windowsHide: true, stdio: ["ignore", "pipe", "ignore"] });
  } catch { return []; }
  const pattern = new RegExp(`^\\s+${name}\\s+REG_(?:EXPAND_)?SZ\\s+(.+?)\\s*$`, "gim");
  return [...output.matchAll(pattern)].map(match => match[1]);
}

function readLauncherInstallPaths(gameId) {
  return (LAUNCHER_REGISTRY[gameId] || []).flatMap(vendor => readRegistryStrings(`HKCU\\Software\\${vendor}\\Launcher`, "install_path", true));
}

function getLauncherNames(game) {
  if (game.id === "neverness-to-everness") return NTE_LAUNCHERS;
  if (game.id === "azur-promilia") return require("./promilia/paths.cjs").LAUNCHERS;
  return HOYO_GAMES.has(game.id) ? ["launcher.exe", "HoYoPlay.exe"] : ["launcher.exe"];
}

function isOfficialLauncherPath(game, filePath) {
  if (!game || typeof filePath !== "string" || !path.isAbsolute(filePath) || /[\0\r\n]/.test(filePath)) return false;
  const name = path.basename(filePath).toLowerCase();
  if (!getLauncherNames(game).some(candidate => candidate.toLowerCase() === name) || filePath.toLowerCase() === String(game.modLoaderPath || "").toLowerCase()) return false;
  try { return fs.statSync(filePath).isFile(); } catch { return false; }
}

function defaultRoots(gamePath) {
  return [...new Set([
    ...(gamePath ? [path.parse(gamePath).root] : []),
    process.env.ProgramFiles, process.env["ProgramFiles(x86)"],
    ...["C", "D", "E", "F", "G"].map(drive => `${drive}:\\`)
  ].filter(Boolean))];
}

// `installPaths` defaults to the launchers' registry records; it is read only when the game folder has no launcher.
function resolveOfficialLauncherPath(game, { gamePath = game?.gamePath, roots, installPaths } = {}) {
  if (!game) return "";
  // An explicit selection takes priority; a stale selection must be corrected by the user.
  if (game.officialLauncherPath) return isOfficialLauncherPath(game, game.officialLauncherPath) ? game.officialLauncherPath : "";
  // Each version of it has a folder of its own, and Japan's has another name.
  if (game.id === "azur-promilia") return require("./promilia/paths.cjs").resolveOfficialLauncher(gamePath);
  const names = getLauncherNames(game);
  if (game.id === "neverness-to-everness") names.push(...NTE_LAUNCHERS.map(name => `${path.parse(name).name}/${name}`));
  const find = candidates => candidates.find(candidate => isOfficialLauncherPath(game, candidate)) || "";
  const nearby = [];
  if (gamePath) {
    let directory = path.dirname(gamePath);
    for (let depth = 0; depth < 6; depth++) {
      nearby.push(...names.map(name => path.join(directory, name)));
      const parent = path.dirname(directory);
      if (parent === directory) break;
      directory = parent;
    }
  }
  const found = find(nearby);
  if (found) return found;
  const recorded = (installPaths || readLauncherInstallPaths(game.id)).flatMap(directory => names.map(name => path.join(directory, name)));
  const folders = HOYO_GAMES.has(game.id) ? ["miHoYo Launcher", "HoYoPlay"] : LAUNCHER_FOLDERS[game.id] || [];
  const searched = (roots || defaultRoots(gamePath)).flatMap(root => folders.flatMap(folder => names.map(name => path.join(root, folder, name))));
  return find([...recorded, ...searched]);
}

// The GRYPHLINK build of Endfield only starts under the launcher's Games.exe (<launcher>/<version>/Games.exe,
// newest version wins, as the XXMI Launcher picks it). The Steam build has no such check.
function resolveEndfieldLaunchParent(game, { gamePath = game?.gamePath, roots, installPaths } = {}) {
  if (game?.id !== "endfield" || !gamePath || /[\\/]steamapps[\\/]/i.test(gamePath)) return "";
  const launcher = resolveOfficialLauncherPath(game, { gamePath, roots, installPaths });
  if (!launcher) return "";
  const root = path.dirname(launcher);
  let entries;
  try { entries = fs.readdirSync(root, { withFileTypes: true }); } catch { return ""; }
  const version = name => name.split(/[^\d]+/).filter(Boolean).map(Number);
  const newer = (a, b) => {
    const left = version(a), right = version(b);
    for (let i = 0; i < Math.max(left.length, right.length); i++) if ((left[i] || 0) !== (right[i] || 0)) return (left[i] || 0) - (right[i] || 0);
    return 0;
  };
  const found = entries.filter(entry => entry.isDirectory() && fs.existsSync(path.join(root, entry.name, "Games.exe"))).map(entry => entry.name);
  return found.length ? path.join(root, found.sort(newer).at(-1), "Games.exe") : "";
}

function readText(file) {
  try { return fs.readFileSync(file, "utf8"); } catch { return ""; }
}

// Steam libraries holding the Steam build of Endfield. A Steam bridge folder only holds a starter copy, so a
// candidate needs the client's data folder next to it.
function steamEndfieldCandidates(steamPath) {
  if (!steamPath) return [];
  const libraries = [steamPath];
  const folders = readText(path.join(steamPath, "steamapps", "libraryfolders.vdf"));
  for (const match of folders.matchAll(/"path"\s+"((?:[^"\\]|\\.)*)"/gi)) libraries.push(match[1].replace(/\\(.)/g, "$1"));
  const candidates = [];
  for (const library of libraries) {
    const manifest = readText(path.join(library, "steamapps", `appmanifest_${ENDFIELD_STEAM_APP}.acf`));
    const installdir = /"installdir"\s+"((?:[^"\\]|\\.)*)"/i.exec(manifest)?.[1]?.replace(/\\(.)/g, "$1");
    if (!installdir || /[\\/]|^\.\.?$/.test(installdir)) continue;
    const directory = path.join(library, "steamapps", "common", installdir);
    if (fs.existsSync(path.join(directory, "Endfield_Data"))) candidates.push(path.join(directory, "Endfield.exe"));
  }
  return candidates;
}

// Endfield.exe locations to probe, in order: launchers recorded in the registry, default launcher folders, Steam.
function buildEndfieldGamePathCandidates({
  installPaths = readLauncherInstallPaths("endfield"), roots,
  steamPath = readRegistryStrings("HKCU\\Software\\Valve\\Steam", "SteamPath")[0]
} = {}) {
  const launchers = [...installPaths, ...(roots || defaultRoots()).flatMap(root => LAUNCHER_FOLDERS.endfield.map(folder => path.join(root, folder)))];
  const candidates = launchers.flatMap(launcher => ENDFIELD_GAME_FOLDERS.map(folder => path.join(launcher, "games", folder, "Endfield.exe")));
  candidates.push(...steamEndfieldCandidates(steamPath));
  return [...new Set(candidates)];
}

module.exports = { isOfficialLauncherPath, resolveOfficialLauncherPath, resolveEndfieldLaunchParent, readLauncherInstallPaths, buildEndfieldGamePathCandidates };
