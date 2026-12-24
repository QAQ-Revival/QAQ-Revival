"use strict";

// Azur Promilia on disk. Each publisher installs the same game under names of its own:
//   China, Bilibili  <install>\AzurPromilia_Game\AzurPromilia.exe       <install>\<version>\launcher.exe
//   Taiwan           <install>\AzurPromilia_TC_game\AzurPromilia.exe    <install>\<version>\launcher.exe
//   Japan            <install>\AZUPRO_JP\AzurPromiliaJP.exe             <install>\AZUPRO_JP_Gamelauncher\AZUPRO_JP_Gamelauncher.exe
//   WeGame           <game>\AzurPromilia.exe in WeGame's rail_apps      <game>\WeGameLauncher\launcher.exe
//   Korea            AzurPromilia.exe, installed and started by Nexon's launcher
// The last two only start through their platform. Everything here reads; nothing is written.
const fs = require("node:fs");
const path = require("node:path");
const programs = require("../installed-programs.cjs");
const LAUNCHER = "launcher.exe", JP_LAUNCHER = "AZUPRO_JP_Gamelauncher.exe";
const LAYOUTS = [
  { region: "cn", folder: "AzurPromilia_Game", executable: "AzurPromilia.exe", installs: ["AzurPromilia", "AzurPromilia bilibili"] },
  { region: "tw", folder: "AzurPromilia_TC_game", executable: "AzurPromilia.exe", installs: ["AzurPromilia_TC"] },
  { region: "jp", folder: "AZUPRO_JP", executable: "AzurPromiliaJP.exe", installs: ["YostarGames"] }
];
const EXECUTABLES = [...new Set(LAYOUTS.map(layout => layout.executable))];
const LAUNCHERS = [LAUNCHER, JP_LAUNCHER];
// The channel in the names of the keys the launchers write: HKCU\Software\AzurPromilia\35_C000.
const CHANNELS = { C000: "cn", C001: "bilibili", C500: "tw" };
const PLATFORMS = ["wegame", "kr"];
const GAMES = "HKCU\\Software\\AzurPromilia";
const UNINSTALL = ["HKLM\\SOFTWARE", "HKLM\\SOFTWARE\\WOW6432Node", "HKCU\\SOFTWARE"].map(root => `${root}\\Microsoft\\Windows\\CurrentVersion\\Uninstall`);
const isFile = file => {
  try {
    return fs.statSync(file).isFile();
  } catch {
    return false;
  }
};
const folders = directory => {
  try {
    return fs.readdirSync(directory, { withFileTypes: true }).filter(entry => entry.isDirectory()).map(entry => entry.name);
  } catch {
    return [];
  }
};
const same = (a, b) => path.resolve(a).toLowerCase() === path.resolve(b).toLowerCase();
const named = (file, name) => path.basename(file).toLowerCase() === name.toLowerCase();
const isExecutable = file => EXECUTABLES.some(name => named(file, name));
const unique = files => [...new Map(files.map(file => [path.normalize(file).toLowerCase(), path.normalize(file)])).values()];
const channelOf = key => CHANNELS[/_(C\d{3})(?:_|$)/.exec(key)?.[1]] || "";

function createPromiliaPaths({ query = programs.query, drives = programs.DRIVES } = {}) {
  // The keys of one `reg query /s`, each with its values.
  const entries = args => query(args).split(/^(?=HKEY_)/m).filter(block => block.startsWith("HKEY_"))
    .map(block => ({ key: path.win32.basename(block.split(/\r?\n/, 1)[0].trim()), values: programs.parseValues(block) }));
  // The game folders the launchers of China and Taiwan keep up to date.
  const recordedGames = () => entries([GAMES, "/s"]).filter(({ values }) => path.win32.isAbsolute(values.Path || ""))
    .map(({ key, values }) => ({ folder: values.Path, executable: EXECUTABLES.find(name => name === values.Exe) || EXECUTABLES[0], region: channelOf(key) }));
  // The programs of this game that Windows can uninstall, by the file their entry shows the icon of: a launcher or
  // the game itself. Japan's entry is recognisable by nothing else.
  const recordedPrograms = () => UNINSTALL.flatMap(root => entries([root, "/s", "/v", "DisplayIcon"])).map(({ key, values }) => {
    const file = String(values.DisplayIcon || "").replace(/,-?\d+$/, "").replace(/^"|"$/g, "");
    if (named(file, JP_LAUNCHER)) return { file, region: "jp" };
    return isExecutable(file) || named(file, LAUNCHER) && /^AzurPromilia/i.test(key) ? { file, region: channelOf(key) } : null;
  }).filter(Boolean);

  // The game's executable for any file of it: itself, another file in its folder, or its launcher.
  function resolveGamePath(file) {
    if (!file) return "";
    if (isExecutable(file) && isFile(file)) return path.normalize(file);
    let folder = path.dirname(path.normalize(file));
    for (let depth = 0; depth < 3; depth++) {
      const found = [...EXECUTABLES.map(name => path.join(folder, name)),
        ...LAYOUTS.map(layout => path.join(folder, layout.folder, layout.executable))].find(isFile);
      if (found) return found;
      folder = path.dirname(folder);
    }
    return "";
  }
  function regionOf(executable) {
    const folder = path.dirname(executable);
    if (/[\\/](?:WeGameApps|rail_apps)[\\/]/i.test(executable) || isFile(path.join(folder, "WeGameLauncher", LAUNCHER))) return "wegame";
    if (/[\\/]nexon[^\\/]*[\\/]/i.test(executable)) return "kr";
    if (named(executable, "AzurPromiliaJP.exe")) return "jp";
    const recorded = recordedGames().find(game => same(game.folder, folder))?.region;
    if (recorded) return recorded;
    const layout = LAYOUTS.find(item => named(folder, item.folder));
    return layout?.region === "cn" && /bilibili/i.test(executable) ? "bilibili" : layout?.region || "";
  }
  // root: the game's folder. executable: the full path. region: "cn", "bilibili", "tw", "jp", "kr", "wegame" or ""
  // when nothing tells. direct: whether the game may be started without its platform.
  function describeClient(gamePath) {
    const executable = resolveGamePath(gamePath);
    if (!executable) return { root: "", executable: "", region: "", direct: false };
    const region = regionOf(executable);
    return { root: path.dirname(executable), executable, region, direct: !PLATFORMS.includes(region) };
  }
  // Every copy of the official launcher that belongs to a game, the newest first. An update leaves the previous
  // version's folder behind.
  function officialLaunchers(gamePath) {
    const { root, region } = describeClient(gamePath);
    if (region === "kr") return [];
    if (region === "wegame") return [path.join(root, "WeGameLauncher", LAUNCHER)].filter(isFile);
    if (root) {
      const install = path.dirname(root);
      const versions = folders(install).filter(name => /^\d+(?:\.\d+)+$/.test(name)).sort((a, b) => b.localeCompare(a, "en", { numeric: true }));
      const beside = (region === "jp" ? [path.join(install, "AZUPRO_JP_Gamelauncher", JP_LAUNCHER)]
        : [...versions.map(version => path.join(install, version, LAUNCHER)), path.join(install, LAUNCHER)]).filter(isFile);
      if (beside.length) return beside;
    }
    return unique(recordedPrograms().filter(item => !isExecutable(item.file) && (!region || !item.region || item.region === region)).map(item => item.file)).filter(isFile);
  }
  const resolveOfficialLauncher = gamePath => officialLaunchers(gamePath)[0] || "";
  // Where the game may be, the likeliest first. Not every candidate exists.
  function buildGamePathCandidates() {
    const beside = (install, region) => LAYOUTS.filter(layout => (layout.region === "jp") === (region === "jp")).map(layout => path.join(install, layout.folder, layout.executable));
    const bases = drives.flatMap(drive => ["", "Program Files", "Games"].map(folder => path.join(drive, folder)));
    const railApps = drives.map(drive => path.join(drive, "WeGameApps", "rail_apps"));
    return unique([
      ...recordedGames().map(game => path.join(game.folder, game.executable)),
      ...recordedPrograms().flatMap(({ file, region }) => isExecutable(file) ? [file] : beside(path.dirname(path.dirname(file)), region)),
      ...bases.flatMap(base => LAYOUTS.flatMap(layout => layout.installs.map(install => path.join(base, install, layout.folder, layout.executable)))),
      ...railApps.flatMap(base => folders(base).filter(name => /AzurPromilia|Azur Promilia|蓝色星原/i.test(name)).map(name => path.join(base, name, EXECUTABLES[0])))
    ]);
  }
  return { resolveGamePath, describeClient, officialLaunchers, resolveOfficialLauncher, buildGamePathCandidates };
}

module.exports = { EXECUTABLES, LAUNCHERS, createPromiliaPaths, ...createPromiliaPaths() };
