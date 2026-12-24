"use strict";

// APMI, the 3DMigoto importer of Azur Promilia, started by QAQR itself (games/importer-launch.cjs). This holds what
// is particular to the game: which client it is, the arguments it wants, and when it cannot be started.
const path = require("node:path");
const i18n = require("../../../shared/i18n/core.cjs");
const { createImporterLauncher } = require("../importer-launch.cjs");
const { EXECUTABLES, LAUNCHERS } = require("./paths.cjs");
// APMI is a Direct3D 11 loader. Without the second word the game asks to be opened from its launcher and quits.
const ARGUMENTS = ["-dx11", "-start=azurpromilia_launcher"];
const PLATFORM_ONLY = { wegame: "wegameOnly", kr: "nexonOnly" };
const fail = (key, values) => Error(i18n.t(`backend.apmi.${key}`, values));
// The user's own words after the two above. None may pick another renderer or name another launcher.
const gameArguments = args => [...ARGUMENTS, ...args.filter(word => !/^[-/](?:force-.*|dx1[12]|d3d1[12]|start(?:=.*)?)$/i.test(word))];
const samePath = (a, b) => path.resolve(a).toLowerCase() === path.resolve(b).toLowerCase();

function createApmiService({
  root, runtimePackage, corePackage, loaderPackage,
  // () => { gamePath, modsPath }, as configured.
  resolveGame,
  describeClient, officialLaunchers,
  // names => [{ name, file }]
  runningPrograms,
  startLoader,
  notifyChanged = () => {},
  ...timing
}) {
  function assertGameClosed() {
    if (runningPrograms(EXECUTABLES).length) throw fail("gameRunning");
  }
  const importer = createImporterLauncher({
    root, runtimePackage, corePackage, loaderPackage, startLoader, notifyChanged,
    coreScript: "Core/APMI/main.ini",
    // The package leaves shader hunting on, which writes its own text over the picture. As in the XXMI Launcher, it
    // starts off; a Mod author sets it again in d3dx.ini.
    defaults: [["Hunting", "hunting", "0"]],
    assertStopped: async () => assertGameClosed(),
    texts: "backend.apmi",
    ...timing
  });
  root = importer.root;
  const mods = path.join(root, "Mods");
  // Which client this is, or why it cannot be started with Mods.
  function readClient(gamePath) {
    const client = describeClient(gamePath);
    const problem = !client.executable ? "gameRequired" : client.direct ? null : PLATFORM_ONLY[client.region];
    return { client, problem };
  }
  const modsElsewhere = () => {
    const { modsPath } = resolveGame() || {};
    return !!modsPath && !samePath(modsPath, mods);
  };
  async function status() {
    const { gamePath } = resolveGame() || {};
    const { client, problem } = readClient(gamePath);
    const files = importer.inspect(), elsewhere = modsElsewhere();
    return {
      success: true,
      installed: files.installed,
      outdated: files.outdated,
      version: files.core.version,
      runtime: files.runtime,
      core: files.core,
      paths: { root, mods, game: client.executable || gamePath || "" },
      checks: [
        { id: "game", title: i18n.t("backend.apmi.gameTitle"), ok: !problem, message: problem ? i18n.t(`backend.apmi.${problem}`) : client.executable },
        { id: "files", title: i18n.t("backend.apmi.filesTitle"), ok: files.installed && !files.outdated,
          message: i18n.t(!files.installed ? "backend.apmi.notInstalled" : files.outdated ? "backend.apmi.filesOutdated" : "backend.apmi.filesReady", { path: root }) },
        { id: "mods", title: i18n.t("backend.apmi.modsTitle"), ok: !elsewhere, message: elsewhere ? i18n.t("backend.apmi.modsElsewhere", { path: mods }) : mods }
      ]
    };
  }
  async function install() {
    await importer.install();
    return status();
  }
  // The client to start, once nothing stands in the way. The official launcher has to be closed as well: it starts a
  // game of its own, without APMI, next to this one.
  function startable(gamePath) {
    const { client, problem } = readClient(gamePath);
    if (problem) throw fail(problem);
    if (modsElsewhere()) throw fail("modsElsewhere", { path: mods });
    assertGameClosed();
    const launchers = officialLaunchers(client.executable);
    if (runningPrograms(LAUNCHERS).some(({ file }) => file && launchers.some(launcher => samePath(launcher, file)))) throw fail("launcherRunning");
    return client;
  }
  // Installs or updates the folder and names the game in it. The bridges write into the folder after this.
  async function prepareLaunch() {
    const client = startable(resolveGame()?.gamePath);
    await importer.prepareLaunch({ target: path.basename(client.executable) });
  }
  // `args` are the user's own words for the game, `libraries` DLLs of other tools to load after the runtime.
  async function launch({ gamePath = resolveGame()?.gamePath, args = [], libraries = [] } = {}) {
    const client = startable(gamePath);
    return importer.launch({ gamePath: client.executable, args: gameArguments(args), libraries });
  }
  return { root, installed: importer.installed, status, install, prepareLaunch, launch };
}

module.exports = { createApmiService, gameArguments, ARGUMENTS };
