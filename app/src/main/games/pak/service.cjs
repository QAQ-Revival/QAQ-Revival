"use strict";

// The Pak Mod loader of the Unreal Engine games. Mods stay in QAQR's library like those of every other loader; a
// launch links the enabled ones into the game, starts the loader, and the end of the run takes them out again.
const i18n = require("../../../shared/i18n/core.cjs");
const fs = require("node:fs");
const path = require("node:path");
const { hasPackages } = require("./files.cjs");
const { createPakDeployment } = require("./deployment.cjs");
const { createSession } = require("./session.cjs");
const DISABLED = "DISABLED_";
const fail = (key, values) => Error(i18n.t(`backend.pak.${key}`, values));
const isFile = file => {
  try {
    return !!file && fs.statSync(file).isFile();
  } catch {
    return false;
  }
};
function folders(directory) {
  try {
    return fs.readdirSync(directory, { withFileTypes: true }).filter(entry => entry.isDirectory() && !entry.name.startsWith("."));
  } catch {
    return [];
  }
}
// profile: { gameId, engine, folder, launcherProcesses, describe(gamePath), loader }
//   loader: { find() => file, defaultName, silent, prepare({ file, client, stateRoot }) => { file, args, extras } }
function createPakService({ profile, stateRoot, modsRoot, game, saveGame, processes, startLoader, isHidden = () => false, notifyChanged = () => {}, sessionOptions = {}, sleep = ms => new Promise(resolve => setTimeout(resolve, ms)) }) {
  const deployment = createPakDeployment({ stateRoot, folder: profile.folder });
  const client = () => profile.describe(game()?.gamePath || "");
  const customLoader = () => String(game()?.pakLoaderPath || "").trim();
  const loaderFile = () => customLoader() || profile.loader.find();
  let busy = false;
  const session = createSession({
    processes, gameProcess: profile.process, launcherProcesses: profile.launcherProcesses,
    loaderProcess: () => path.basename(loaderFile() || profile.loader.defaultName),
    finish: () => deployment.clear(), onChange: notifyChanged, ...sessionOptions
  });
  function mods() {
    const root = modsRoot();
    return folders(root).flatMap(character => folders(path.join(root, character.name)).map(entry => {
      const enabled = !entry.name.startsWith(DISABLED);
      return { character: character.name, name: enabled ? entry.name : entry.name.slice(DISABLED.length), enabled, path: path.join(root, character.name, entry.name) };
    }));
  }
  const gameRunning = async () => (await processes([profile.process])).size > 0;
  async function status() {
    const found = client(), file = loaderFile(), listed = mods();
    const running = await gameRunning().catch(() => false);
    const loaderReady = isFile(file);
    return {
      success: true, gameId: profile.gameId, engine: profile.engine,
      client: { found: found.found, root: found.root, region: found.region, version: found.version, paks: found.paks },
      loader: { found: loaderReady, path: file || "", custom: !!customLoader(), version: "" },
      mods: { root: modsRoot(), total: listed.length, enabled: listed.filter(mod => mod.enabled).length },
      session: { running, deployed: deployment.read()?.files || 0 },
      checks: [
        { id: "client", title: i18n.t("backend.pak.clientTitle"), ok: found.found, message: found.found ? found.root : i18n.t("backend.pak.clientMissing") },
        { id: "loader", title: i18n.t("backend.pak.loaderTitle"), ok: loaderReady, message: loaderReady ? file : i18n.t(`backend.pak.loaderMissing.${profile.engine}`) }
      ]
    };
  }
  async function locked(action) {
    if (busy) throw fail("busy");
    busy = true;
    try {
      return await action();
    } finally {
      busy = false;
      notifyChanged();
    }
  }
  // A loader without a window has nobody else to say that it gave up: it ended, and no launcher had opened by then.
  // One that is still at work after the wait may be asking about an update, and is left to it.
  async function officialLauncherOpen(loader) {
    let seen = false;
    for (let elapsed = 0; elapsed < 45000; elapsed += 500) {
      const names = await processes([loader, profile.process, ...profile.launcherProcesses]).catch(() => null);
      if (names && [profile.process, ...profile.launcherProcesses].some(name => names.has(name.toLowerCase()))) return;
      const running = !names || names.has(loader.toLowerCase());
      if (!running && (seen || elapsed >= 5000)) throw fail("loaderGaveUp", { name: loader });
      seen ||= running;
      await sleep(500);
    }
  }
  const launch = () => locked(async () => {
    const found = client(), file = loaderFile();
    if (!found.found) throw fail("clientMissing");
    if (!isFile(file)) throw fail(`loaderMissing.${profile.engine}`);
    if (await gameRunning()) throw fail("gameRunning");
    session.stop();
    const enabled = mods().filter(mod => mod.enabled && !isHidden(mod.character) && hasPackages(mod.path));
    const prepared = await profile.loader.prepare({ file, client: found, stateRoot });
    let deployed;
    try {
      deployed = await deployment.deploy({ paks: found.paks, mods: enabled, extras: prepared.extras });
      const result = await startLoader(prepared.file, path.dirname(prepared.file), prepared.args || []);
      if (!result?.success) throw fail("loaderFailed", { reason: result?.error || prepared.file });
      if (profile.loader.silent) await officialLauncherOpen(path.basename(prepared.file));
    } catch (error) {
      await deployment.clear().catch(() => {});
      throw error.code === "PAK_TARGET_TAKEN" ? fail("targetTaken", { path: error.message }) : error;
    }
    session.follow();
    const skipped = deployed.skipped.map(item => item.name);
    return { success: true, ...(skipped.length ? { notice: i18n.t("backend.pak.incomplete", { names: skipped.join("、") }) } : {}) };
  });
  // At start-up: an earlier run that ended with the manager closed is cleaned up, one still going is followed again.
  async function recover() {
    if (!deployment.read() || session.active()) return;
    if (await gameRunning()) session.follow({ seen: true });
    else await deployment.clear();
    notifyChanged();
  }
  const restore = () => locked(async () => {
    if (await gameRunning()) throw fail("gameRunning");
    session.stop();
    await deployment.clear();
    return status();
  });
  async function selectLoader(file) {
    if (!isFile(file) || path.extname(file).toLowerCase() !== ".exe") throw fail("loaderInvalid");
    saveGame({ pakLoaderPath: file });
    return status();
  }
  async function resetLoader() {
    saveGame({ pakLoaderPath: "" });
    return status();
  }
  return { status, launch, recover, restore, selectLoader, resetLoader, modsRoot, stop: session.stop };
}
module.exports = { createPakService };
