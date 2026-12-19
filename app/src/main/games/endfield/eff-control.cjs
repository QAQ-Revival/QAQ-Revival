"use strict";

// EFF's side of the control pipe (native/eff/docs/control-pipe.md); the client itself is control-pipe.cjs.
const fs = require("node:fs");
const path = require("node:path");
const pipe = require("./control-pipe.cjs");

const spec = {
  name: "EFF",
  prefix: "eff/1",
  pipeName: pid => `\\\\.\\pipe\\EFF.Control.${pid}`,
  statusFile: "loader-status.json",
  runtimeFile: "eff.dll",
  // EFF numbers releases with three parts; the pipe arrived with a fourth.
  readVersion: bytes => {
    const version = require("./eff.cjs").peVersion(bytes);
    return version && version.split(".").length === 3 ? version + ".0" : version;
  },
  firstVersion: [2, 0, 35, 14],
  // Hiding and showing go through a reload in EFF too.
  long: new Set(["reload", "mods"]),
  texts: {
    key: "backend.eff.control",
    reloadReasons: new Set(["prepare", "commit", "unavailable"]),
    remoteErrors: new Set([
      "closing", "failed", "inactive", "malformed", "mods_hidden", "not_found", "not_ready", "range", "stale", "timeout",
      "too_large", "too_long", "unavailable", "unknown_command", "unsupported", "version"
    ])
  },
  actionWords(generation, action) {
    const number = value => pipe.targetNumber(spec, value);
    if (action?.kind === "key") return ["key", number(generation), number(action.mod), number(action.key)];
    if (action?.kind === "action") return ["action", number(generation), number(action.mod), number(action.action)];
    if (action?.kind === "value") return ["value", number(generation), number(action.mod), number(action.entry), pipe.decimal(spec, action.value)];
    throw Error("Invalid EFF control action");
  }
};

// root: the EFF folder (data/EFF), where EFFLoader writes loader-status.json beside eff.dll.
const createEffControl = options => pipe.createControl(spec, options);

// The control of EFF when it is installed and switched on for Endfield, else null.
function effControlFor(gameId) {
  if (gameId !== "endfield") return null;
  const root = require("../../runtime/data-paths.cjs").getLoaderDataRoot("EFF");
  if (!fs.existsSync(path.join(root, spec.runtimeFile)) || fs.existsSync(path.join(root, "disabled"))) return null;
  return createEffControl({ root });
}

module.exports = { createEffControl, effControlFor, spec };
