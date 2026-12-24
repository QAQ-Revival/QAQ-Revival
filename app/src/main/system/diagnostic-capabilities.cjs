"use strict";

// Disk evidence only. "supported" answers whether the installed build meets a
// prerequisite, independently of selection, the game process and controller state.
const { spec: efmr } = require("../games/endfield/efmr-control.cjs");
const { spec: eff } = require("../games/endfield/eff-control.cjs");
const { olderThan } = require("../games/endfield/control-pipe.cjs");
const { OPTIONS } = require("../games/arknights/launch-option.cjs");

// native-camera and native-settings keep their version gates private. The
// boundary tests exercise their public readers against these rows.
const versionRows = requirements => Object.entries(requirements).map(([id, first]) => ({ id, minimumVersion: first.join(".") }));
const protocolRows = requirements => Object.entries(requirements).map(([id, protocol]) => ({ id, protocol }));
const activity = [{ id: "activity", protocol: "QAQR.Activity.v1" }];
const xxmi = { features: activity, packages: ["xxmi-runtime"] };

// One profile per declared loader. Related plug-ins have their own on-disk
// evidence but must not become launch switches or own a separate Mod folder.
const profiles = {
  efmr: {
    packages: ["efmr"],
    features: versionRows({
      control: efmr.firstVersion,
      depthOfField: [1, 1, 0, 254],
      cameraPath: [1, 1, 0, 255],
      outline: [1, 1, 0, 256],
      squadWeather: [1, 1, 0, 257],
      shortcuts: [1, 1, 0, 260],
      cameraPad: [1, 1, 0, 261],
      slotOutline: [1, 1, 0, 262],
      dollyZoom: [1, 1, 0, 262],
      squadGlobalWetness: [1, 1, 0, 263]
    })
  },
  eff: { packages: ["eff"], features: versionRows({ control: eff.firstVersion }) },
  arknights: {
    packages: ["arknights-tools"],
    features: protocolRows({
      inPlaceBuild: "in-place-bundle-build-v1",
      incrementalValidation: "incremental-bundle-validation-v1",
      bindingCheck: "binding-check-v1",
      singleReload: "single-mod-reload-v2",
      multiReload: "multi-mod-reload-v1",
      preview: "preview-serve-v1",
      resize: OPTIONS.window.capability,
      mouse: OPTIONS.mouse.capability
    })
  },
  gimi: xxmi, zzmi: xxmi, srmi: xxmi,
  efmi: {
    features: activity, packages: ["xxmi-runtime", "xxmi-runtime-vulkan", "efmi-core"],
    related: [{ id: "endfield-hdr", label: "RenoDX", packages: ["endfield-hdr"] }]
  },
  wwmi: { ...xxmi, related: [{ id: "wwmi-dx12", label: "WWMI DX12", packages: ["wwmi-dx12-qaqr"] }] },
  pak: { features: [], packages: [] },
  apmi: { features: activity, packages: ["xxmi-runtime", "apmi-core", "efmr"] }
};

// Only the installed build belongs here. Package and log versions can differ.
function loaderCapabilities(id, { version, protocols, activityChannel } = {}) {
  if (!Object.hasOwn(profiles, id)) return [];
  if (id === "eff" && typeof version === "string" && /^\d+\.\d+\.\d+$/.test(version)) version += ".0";
  const known = typeof version === "string" && /^\d{1,5}(?:\.\d{1,5}){3}$/.test(version)
    && version.split(".").every(part => Number(part) <= 65535);
  return profiles[id].features.map(feature => {
    let supported = null;
    if (feature.minimumVersion && known) supported = !olderThan(version, feature.minimumVersion.split(".").map(Number));
    if (feature.protocol && Array.isArray(protocols)) supported = protocols.includes(feature.protocol);
    if (feature.id === "activity") supported = typeof activityChannel === "boolean" ? activityChannel : null;
    return { ...feature, supported };
  });
}

module.exports = { profiles, loaderCapabilities };
