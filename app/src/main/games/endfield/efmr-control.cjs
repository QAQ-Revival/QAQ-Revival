"use strict";

// EFMR's side of the control pipe (native/efmr/docs/control.md); the client itself is control-pipe.cjs.
const path = require("node:path");
const pipe = require("./control-pipe.cjs");

const spec = {
  name: "EFMR",
  prefix: "efmr/1",
  pipeName: pid => `\\\\.\\pipe\\EFMR.Control.${pid}`,
  statusFile: "loader-status.json",
  runtimeFile: "efmr.dll",
  readVersion: bytes => require("../../install/mi-forks.cjs").peVersion(bytes),
  // The first runtime that serves the pipe.
  firstVersion: [1, 1, 0, 248],
  long: new Set(["reload"]),
  texts: {
    key: "backend.efmr.control",
    // The reload reasons and error codes of docs/control.md that have a sentence of their own.
    reloadReasons: new Set(["loading", "save", "initialize"]),
    remoteErrors: new Set([
      "closing", "failed", "inactive", "malformed", "menu_disabled", "mods_hidden", "not_found", "not_ready", "range",
      "stale", "timeout", "too_large", "too_long", "unavailable", "unknown_command", "unsupported", "version"
    ])
  },
  actionWords(generation, action) {
    const number = value => pipe.targetNumber(spec, value);
    if (action?.kind === "key") return ["key", number(generation), number(action.key), ...(action.back ? ["back"] : [])];
    if (action?.kind === "button") return ["button", number(generation), number(action.menu), number(action.control), ...(action.secondary ? ["secondary"] : [])];
    if (action?.kind === "slider") return ["slider", number(generation), number(action.menu), number(action.control), pipe.decimal(spec, action.value)];
    throw Error("Invalid EFMR control action");
  }
};

const withPipe = (options, work) => pipe.withPipe({ spec, ...options }, work);
const expectOk = reply => pipe.expectOk(reply, spec.texts);
const gameProcessId = root => pipe.gameProcessId(path.join(root, spec.statusFile));
const olderThanPipe = version => pipe.olderThan(version, spec.firstVersion);

// One connection, one loaded script set. The cursor belongs to the runtime, not to the filtered list.
async function readFiles(request, generation) {
  const files = new Map();
  let offset = 0;
  do {
    const page = expectOk(await request("files", generation, offset));
    if (page.generation !== generation) throw new pipe.ControlError("remote", { texts: spec.texts, remote: "stale" });
    if (!Array.isArray(page.files) || (page.next !== null &&
        (!Number.isInteger(page.next) || page.next <= offset || page.next > 0xffffffff))) {
      throw new pipe.ControlError("protocol", { texts: spec.texts });
    }
    for (const file of page.files) {
      if (typeof file !== "string" || !file || /^(?:[\\/])|[:\0]|(?:^|[\\/])\.\.(?:[\\/]|$)/.test(file))
        throw new pipe.ControlError("protocol", { texts: spec.texts });
      const relative = file.replaceAll("/", "\\");
      const key = relative.toLowerCase();
      if (!files.has(key)) files.set(key, relative);
    }
    offset = page.next;
  } while (offset !== null);
  return { generation, files: [...files.values()] };
}

// root: the EFMR folder, where loader-status.json and efmr.dll are.
function createEfmrControl(options) {
  const control = pipe.createControl(spec, options);
  // The settings page needs bindings and ownership, not the overlay's menu controls and variables.
  control.hotkeys = () => control.session(async request => expectOk(await request("hotkeys")));
  control.files = async generation => {
    pipe.targetNumber(spec, generation);
    return control.session(request => readFiles(request, generation));
  };
  return control;
}

// The control of the game's current loader, or null when that is not EFMR.
function controlFor(gameId) {
  const settings = require("../settings.cjs");
  const definitions = require("../definitions.cjs");
  const loader = definitions.currentPrimaryLoader(settings.getGameById(gameId) || { id: gameId });
  if (loader?.id !== "efmr") return null;
  return createEfmrControl({ root: require("../../runtime/data-paths.cjs").getLoaderDataRoot(loader.dataRoot) });
}

module.exports = {
  ControlError: pipe.ControlError, createReplyReader: pipe.createReplyReader, withPipe, expectOk, gameProcessId, olderThanPipe,
  createEfmrControl, preferChannel: pipe.preferChannel, isUnreachable: pipe.isUnreachable, controlFor,
  pipeName: spec.pipeName, probeServer: pipe.probeServer, TIMEOUTS: pipe.TIMEOUTS, MAX_REPLY: pipe.MAX_REPLY, spec
};
