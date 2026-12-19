import { t } from "../../shared/i18n/index.mjs";
import { loaderName } from "../features/settings/gamePages.js";

// One entry per version row. Both badges and the popover use this list, including
// the variants that are currently out of view. Never switch a backend to update it.
export function gameUpdateItems(gameId, state, views) {
  const items = [];
  const loader = "loader-components";
  const add = (id, source, name, channel, local, latest, action, backend, section = loader) => {
    items.push({ id, source, name, channel, local, latest, action, backend, section });
  };
  if (state?.client?.updateAvailable) {
    const { installed, latest } = state.client;
    add("client", "client", t("games.updates.client"), null, installed, latest,
      () => window.api.launchGame({ gameId, launchMode: "OFFICIAL" }), null, "game-updates");
  }
  const mi = views.mi;
  const dx11 = ["endfield", "wuthering-waves"].includes(gameId) ? "dx11" : null;
  for (const item of state?.components || []) {
    if (!item.installed || !item.updateAvailable) continue;
    if (item.id === "Launcher") {
      add("launcher", "mi", "XXMI Launcher", null, item.installed, item.latest,
        () => window.api.xxmiInstall({ gameId }));
    } else if (item.id === "XXMI" || item.id === loaderName(gameId)) {
      const component = item.id === "XXMI" ? "runtime" : "core";
      const name = component === "runtime" ? "XXMI-Libs" : item.id + "-Package";
      add(component + "-official", "mi", name, "official", item.installed, item.latest,
        () => window.api.xxmiUpdateOfficial({ gameId, component }), component === "runtime" ? dx11 : null);
    }
  }
  for (const item of mi?.fork?.components || []) {
    const { id: component, forkUpdates, fork, local, name } = item;
    if (item.switchable === false) continue;
    const outdated = local.kind === "outdated";
    if (!forkUpdates?.updateAvailable && !outdated) continue;
    const action = forkUpdates?.updateAvailable
      ? () => window.api.xxmiForkUpdate({ gameId, component })
      : item.canUseFork && !item.confirmReplace
        ? () => window.api.xxmiForkSwitch({ gameId, component, target: "fork" })
        : null;
    add(component + "-fork", "mi", name, "fork", outdated ? local.version : fork?.version,
      forkUpdates?.updateAvailable ? forkUpdates.latest : fork?.version, action, component === "runtime" ? dx11 : null);
  }
  const { efmr, vulkan, eff, hdr, dx12 } = views;
  // A released build is downloaded; files older than the bundled build are reinstalled from it.
  if (efmr?.installed && (efmr.nativeUpdates?.updateAvailable || efmr.outdated))
    add("efmr", "efmr", "EFMR", null, efmr.version,
      efmr.nativeUpdates?.updateAvailable ? efmr.nativeUpdates.latest : efmr.sources.native?.version,
      efmr.nativeUpdates?.updateAvailable ? () => window.api.efmrUpdate() : () => window.api.efmrInstall(),
      null, "efmr");
  if (vulkan?.updates.updateAvailable)
    add("vulkan-official", "vulkan", "XXMI-Libs", "official", vulkan.sources.official.version,
      vulkan.updates.available, () => window.api.efmiVulkanUpdate(), "vulkan");
  if (vulkan?.forkUpdates?.updateAvailable || vulkan?.channel === "outdated") {
    const released = vulkan.forkUpdates?.updateAvailable;
    add("vulkan-fork", "vulkan", "XXMI-Libs", "fork",
      vulkan.channel === "outdated" ? t("settings.efmiVulkan.kinds.outdated") : vulkan.sources.fork?.version,
      released ? vulkan.forkUpdates.latest : vulkan.sources.fork?.version,
      released ? () => window.api.efmiVulkanUpdateFork() : () => window.api.efmiVulkanSetChannel("fork"), "vulkan");
  }
  for (const key of ["addon", "reshade"]) {
    const info = dx12?.updates?.components[key];
    if (info?.updateAvailable)
      add(key + "-official", "dx12", key === "addon" ? "wwmi-dx12" : "ReShade", key === "addon" ? "official" : null,
        info.currentVersion, info.availableVersion || info.bundledVersion, () => window.api.wuwaDx12UpdateComponent(key), "dx12");
  }
  if (dx12?.channel?.forkUpdates?.updateAvailable)
    add("addon-fork", "dx12", "wwmi-dx12", "fork", dx12.channel.fork?.version,
      dx12.channel.forkUpdates.latest, () => window.api.wuwaDx12UpdateFork(), "dx12");
  if (eff?.updates.updateAvailable)
    add("eff-official", "eff", "EFF", "official", eff.sources.official.version,
      eff.updates.available, () => window.api.effUpdate(), null, "eff-components");
  if (eff?.forkUpdates?.updateAvailable)
    add("eff-fork", "eff", "EFF", "fork", eff.sources.fork?.version,
      eff.forkUpdates.latest, () => window.api.effUpdateFork(), null, "eff-components");
  if (hdr?.forkUpdates?.updateAvailable)
    add("hdr", "hdr", "RenoDX + ReShade", null, hdr.available?.version,
      hdr.forkUpdates.latest, () => window.api.endfieldHdrUpdateFork(), null, "endfield-hdr");
  return items;
}
