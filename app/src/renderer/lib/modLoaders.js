import { t } from "../../shared/i18n/index.mjs";
import React from "react";

const NONE = [];
// The loaders worth telling apart, as the game declares them. A game with a single one shows no loader controls.
function getModLoaders(game) {
  const loaders = Array.isArray(game?.modLoaders) ? game.modLoaders : NONE;
  return loaders.length > 1 ? loaders : NONE;
}
// What a launch loads: every loader that is on. The switches show once there is a choice to make, or one to undo.
function getLaunchLoaders(game) {
  const loaders = (Array.isArray(game?.modLoaders) ? game.modLoaders : NONE).filter(
    (loader) => loader.switchable,
  );
  const on = loaders.filter((loader) => loader.enabled);
  const labels = on.map((loader) => loader.label).join(t("common.listSeparator"));
  return {
    switches:
      loaders.length > 1 || on.length < loaders.length ? loaders : NONE,
    primaryOff: loaders.some((loader) => loader.primary && !loader.enabled),
    labels,
    severalLabels: on.length > 1 ? labels : "",
  };
}
// A filter is the id of a loader, or "" for the Mods of all of them.
const matchesLoader = (mod, filter) => !filter || mod?.loader === filter;

// "All" lists every Mod but shows what a launch loads: a Mod of a loader that is off counts as off there, whatever
// its own switch says. A loader's own filter shows its Mods' own state.
const offLoaders = (loaders) =>
  new Set(loaders.filter((loader) => loader.enabled === false).map((loader) => loader.id));

// The Mods as a filter shows them. In "all", those of a loader that is off are dormant: off, and not to be switched
// there.
function shownMods(mods, loaders, filter) {
  const off = filter ? null : offLoaders(loaders);
  if (!off?.size) return mods;
  return mods.map((mod) =>
    off.has(mod?.loader) ? { ...mod, enabled: false, pendingEnabled: false, dormant: true } : mod,
  );
}

// The counts a filter leaves of an entry with counts in total and per loader (a character, or a page of Mods).
function loaderCounts(entry, filter, loaders = NONE) {
  if (filter) {
    const own = entry?.loaders?.[filter];
    return { modCount: Number(own?.modCount || 0), enabledCount: Number(own?.enabledCount || 0) };
  }
  let enabledCount = Number(entry?.enabledCount || 0);
  for (const id of offLoaders(loaders)) enabledCount -= Number(entry?.loaders?.[id]?.enabledCount || 0);
  return { modCount: Number(entry?.modCount || 0), enabledCount };
}
const withLoaderCounts = (characters, filter, loaders = NONE) =>
  filter || offLoaders(loaders).size
    ? characters.map((character) => ({ ...character, ...loaderCounts(character, filter, loaders) }))
    : characters;

// The same counts from a character's Mods: in total and per loader.
function countMods(mods) {
  const loaders = {};
  for (const mod of mods) {
    if (!mod?.loader) continue;
    const counts = (loaders[mod.loader] ||= { modCount: 0, enabledCount: 0 });
    counts.modCount += 1;
    if (mod.enabled) counts.enabledCount += 1;
  }
  return {
    modCount: mods.length,
    enabledCount: mods.filter((mod) => mod?.enabled).length,
    ...(Object.keys(loaders).length ? { loaders } : {}),
  };
}

const storageKey = (gameId) => `charview-loader-${gameId || "default"}`;
function readFilter(gameId) {
  try {
    return localStorage.getItem(storageKey(gameId)) || "";
  } catch {
    return "";
  }
}

// One choice per game, shared by the character list, the rail and the Mod page. A remembered loader that is no
// longer installed counts as all of them.
function useLoaderFilter(game) {
  const gameId = game?.id;
  const [chosen, setChosen] = React.useState({});
  const loaders = getModLoaders(game);
  const value = chosen[gameId] ?? readFilter(gameId);
  const setFilter = React.useCallback(
    (next) => {
      try {
        localStorage.setItem(storageKey(gameId), next);
      } catch {}
      setChosen((previous) => ({ ...previous, [gameId]: next }));
    },
    [gameId],
  );
  return {
    loaders,
    filter: loaders.some((loader) => loader.id === value) ? value : "",
    setFilter,
  };
}

export {
  countMods,
  getLaunchLoaders,
  getModLoaders,
  loaderCounts,
  matchesLoader,
  offLoaders,
  shownMods,
  useLoaderFilter,
  withLoaderCounts,
};
