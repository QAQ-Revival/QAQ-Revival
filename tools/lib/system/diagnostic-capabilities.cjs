"use strict";

// Disk evidence only. "supported" answers whether the installed build meets a
// prerequisite, independently of selection, the game process and controller state.
function olderThan(version, first) {
  const parts = String(version || "").split(".").map(Number);
  if (parts.length !== 4 || parts.some(part => !Number.isInteger(part))) return false;
  for (let i = 0; i < 4; i++) if (parts[i] !== first[i]) return parts[i] < first[i];
  return false;
}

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
      control: [1, 1, 0, 248],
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
  eff: { packages: ["eff"], features: versionRows({ control: [2, 0, 35, 14] }) },
  arknights: {
    packages: ["arknights-tools"],
    features: protocolRows({
      inPlaceBuild: "in-place-bundle-build-v1",
      incrementalValidation: "incremental-bundle-validation-v1",
      bindingCheck: "binding-check-v1",
      singleReload: "single-mod-reload-v2",
      multiReload: "multi-mod-reload-v1",
      preview: "preview-serve-v1",
      resize: "aspect-window-resize-v1",
      mouse: "raw-mouse-coalesce-v1"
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
