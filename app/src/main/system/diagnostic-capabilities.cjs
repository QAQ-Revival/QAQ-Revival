"use strict";

// Disk evidence only. "supported" answers whether the installed build meets a
// prerequisite, independently of selection, the game process and controller state.
const { spec: efmr } = require("../games/endfield/efmr-control.cjs");
const { spec: eff } = require("../games/endfield/eff-control.cjs");
const { olderThan } = require("../games/endfield/control-pipe.cjs");
const { OPTIONS } = require("../games/arknights/launch-option.cjs");

// native-camera and native-settings keep their version gates private. The
// boundary tests exercise their public readers against these rows.
const versions = {
  efmr: {
    control: efmr.firstVersion,
    depthOfField: [1, 1, 0, 254],
    cameraPath: [1, 1, 0, 255],
    outline: [1, 1, 0, 256],
    squadWeather: [1, 1, 0, 257],
    shortcuts: [1, 1, 0, 260],
    cameraPad: [1, 1, 0, 261]
  },
  eff: { control: eff.firstVersion }
};
const arkProtocols = {
  inPlaceBuild: "in-place-bundle-build-v1",
  incrementalValidation: "incremental-bundle-validation-v1",
  bindingCheck: "binding-check-v1",
  singleReload: "single-mod-reload-v2",
  multiReload: "multi-mod-reload-v1",
  preview: "preview-serve-v1",
  resize: OPTIONS.window.capability,
  mouse: OPTIONS.mouse.capability
};

// Only the runtime version belongs here. A newer package can be waiting
// for the next launch and the log can belong to an older game session.
function loaderCapabilities(id, { version, protocols, activityChannel } = {}) {
  if (Object.hasOwn(versions, id)) {
    if (id === "eff" && typeof version === "string" && /^\d+\.\d+\.\d+$/.test(version)) version += ".0";
    const known = typeof version === "string" && /^\d{1,5}(?:\.\d{1,5}){3}$/.test(version)
      && version.split(".").every(part => Number(part) <= 65535);
    return Object.entries(versions[id]).map(([id, first]) => ({
      id, minimumVersion: first.join("."), supported: known ? !olderThan(version, first) : null
    }));
  }
  if (id === "arknights") return Object.entries(arkProtocols).map(([id, protocol]) => ({
    id, protocol, supported: Array.isArray(protocols) ? protocols.includes(protocol) : null
  }));
  if (activityChannel !== undefined) return [{
    id: "activity", protocol: "QAQR.Activity.v1", supported: typeof activityChannel === "boolean" ? activityChannel : null
  }];
  return [];
}

module.exports = { loaderCapabilities };
