import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { useCoalescedRefresh } from "../../../hooks/useCoalescedRefresh.js";
import { createCategorySelection, subjectTarget, withCategories } from "../model/arknightsCategories.js";
import { bareStory, buildStoryGroups, operatorNames, storyDetail, storyIndexFor, storyListing } from "../model/arknightsStories.js";
import { resourceGroups, resourceListing, resourceDetail } from "../model/arknightsResources.js";
import { categoryItems, itemCategory, itemGroup, itemKey, itemListing, itemSection, listedKinds } from "../model/arknightsItems.js";
import { LISTED } from "../../arknights/listed.js";

const noListings = {};
// Keep one index across the grid and rail. Opening a Mod must not queue a
// second library scan ahead of the appearance and conflict reads for that Mod.
export function useArknightsCategories(scope, openManagerTarget, characters, setSelectedCharacter, initialCategory = "all") {
  const [selection, setSelection] = React.useState(() => createCategorySelection(initialCategory));
  const browsing = !!scope && selection.category !== "operators";
  const [index, setIndex] = React.useState({});
  const [catalogue, setCatalogue] = React.useState({});
  const mods = index.scope === scope ? index.mods : null;
  const error = index.scope === scope && index.error;
  const loaded = !!mods;
  const storyVersion = index.storyVersion;
  const catalogueReady = catalogue.scope === scope && catalogue.storyVersion === storyVersion;
  // The game's own files of the kinds a category lists one by one (every name card, theme, piece of
  // music…), read once per library when a page first needs them.
  const [listings, setListings] = React.useState({});
  // They depend on the game: a game set or updated later is read anew.
  const listingKey = scope && storyVersion !== undefined ? scope + "|" + storyVersion : "";
  const listingScope = listings.scope === listingKey ? listings : { scope: listingKey, data: noListings };
  const wantedKinds = !scope || selection.category === "operators" || selection.category === "story" ? [] :
    itemKey(selection.resourceId) ? [LISTED_FOR(itemKey(selection.resourceId), selection.category)].filter(Boolean) : listedKinds(selection.category);
  const missingKinds = wantedKinds.filter(kind => !listingScope.data[kind]).join(",");
  React.useEffect(() => {
    if (!listingKey || !missingKinds) return;
    let current = true;
    Promise.all(missingKinds.split(",").map(kind => window.api.refreshCharacters({ arknightsSubjects: true, gameBundles: LISTED[kind].prefix })
      .then(result => [kind, result?.success ? result.bundles.filter(key => LISTED[kind].match.test(key)) : []])
      .catch(() => [kind, []]))).then(entries => {
      if (!current) return;
      setListings(previous => ({ scope: listingKey, data: { ...(previous.scope === listingKey ? previous.data : {}), ...Object.fromEntries(entries) } }));
    });
    return () => { current = false; };
  }, [listingKey, missingKinds]);
  React.useEffect(() => {
    // A warm inventory already includes the catalogue. On the first run
    // the worker has started in parallel and may still be parsing scripts.
    if (!scope || !loaded || catalogueReady) return;
    let current = true;
    window.api.refreshCharacters({ arknightsSubjects: true, storyTitles: true }).then(result => {
      if (current) setCatalogue({ scope, storyVersion, data: result?.success ? result : {} });
    }).catch(() => { if (current) setCatalogue({ scope, storyVersion, data: {} }); });
    return () => { current = false; };
  }, [scope, loaded, storyVersion, catalogueReady]);
  const storyIndex = React.useMemo(() => {
    if (!scope) return null;
    const operators = operatorNames(characters);
    const data = catalogue.scope === scope && catalogue.storyVersion === storyVersion ? catalogue.data : undefined;
    return {
      ...storyIndexFor(mods || [], error ? {} : loaded && data), operators,
      open(storyId) {
        setSelection(current => {
          if (current.storyId === storyId) return current;
          const parent = current.parent || (["story", "all"].includes(current.category) ? current : createCategorySelection("story"));
          // Opened from the list of everything, the rail keeps listing everything.
          return { ...createCategorySelection("story"), parent, storyId, ...(parent.status === "game" ? { status: "game" } : {}) };
        });
        setSelectedCharacter?.(null);
      },
      openOperator(operatorId) {
        const name = operators[operatorId];
        if (!name) return;
        setSelection(createCategorySelection("operators"));
        openManagerTarget({ gameId: "arknights", characterName: name });
      },
    };
  }, [scope, catalogue, storyVersion, mods, error, characters, openManagerTarget, setSelectedCharacter]);
  const changed = React.useRef(new Set());
  const timer = React.useRef();
  const refresh = useCoalescedRefresh(async ({ overview, verify }, current) => {
    if (!scope) return;
    const pending = changed.current;
    const characterName = !verify && mods && pending.size === 1 ? [...pending][0] : "";
    pending.clear();
    try {
      let result = await window.api.refreshCharacters({ arknightsSubjects: true, characterName, overview });
      // Partial reads retain other Mods' target references. Those refer to
      // the previous scripts after a hot update, so refresh them together.
      const versionChanged = characterName && result?.success && result.storyVersion !== storyVersion;
      if (current() && versionChanged) result = await window.api.refreshCharacters({ arknightsSubjects: true });
      if (!current()) return;
      if (!result?.success || !result.mods) throw Error(result?.error || t("characters.errors.loadList"));
      result.mods = withCategories(result.mods);
      if (result.catalogue) setCatalogue({ scope, storyVersion: result.storyVersion, data: result.catalogue });
      if (verify && result.cache?.scanned === 0 && result.storyVersion === verify.storyVersion &&
          verify.mods.length === result.mods.length && verify.mods.every((m, i) => m.characterName === result.mods[i].characterName &&
            m.modName === result.mods[i].modName && m.enabled === result.mods[i].enabled) &&
          JSON.stringify(verify.conflicts) === JSON.stringify(result.conflicts)) return true;
      setIndex(previous => ({
        scope,
        storyVersion: result.storyVersion,
        conflicts: result.conflicts,
        mods: characterName && !versionChanged && previous.scope === scope && previous.mods
          ? previous.mods.filter(mod => mod.characterName !== characterName).concat(result.mods)
          : result.mods,
      }));
      if (result.cache?.provisional) refresh({ verify: result });
      return true;
    } catch (err) {
      if (current()) setIndex({ scope, error: err.message });
      return false;
    }
  });
  React.useEffect(() => {
    // Adding a resource can make a previously hidden tab available even
    // while the operator-only grid is open.
    if (!scope) return;
    changed.current.clear();
    refresh({ overview: true });
    const unsubscribe = window.api.onModsChanged?.((data = {}) => {
      if (data.gameId && data.gameId !== "arknights") return;
      if (data.reason === "mod-preview-changed") {
        window.dispatchEvent(new CustomEvent("arknights-cover-changed", { detail: data }));
        return;
      }
      // A single toggle updates the global character counts too. Only its
      // owner needs to be re-indexed, even if the list event says "__all__".
      const owner = data.reason === "toggle" && data.changedCharacterName || (!data.fullRefresh && data.characterName);
      changed.current.add(owner && owner !== "__all__" ? owner : "");
      clearTimeout(timer.current);
      timer.current = setTimeout(refresh, 140);
    });
    return () => {
      clearTimeout(timer.current);
      unsubscribe?.();
    };
  }, [scope, refresh]);

  if (!scope) return null;
  return {
    ...selection, browsing, all: selection.category === "all", mods, loading: browsing && !mods && !error, error,
    storyIndex,
    listings: listingScope.data,
    listingsReady: wantedKinds.every(kind => listingScope.data[kind]),
    conflicts: index.scope === scope ? index.conflicts : undefined,
    detail: !!(selection.storyId || selection.resourceId),
    select: next => setSelection(current => {
      const selection = { ...createCategorySelection(next), query: current.parent ? "" : current.query };
      // A category with no Mod of its own opens on everything the game has for it.
      const own = subject => subject.category === next || (next === "story" && subject.category === "cg");
      if (["story", "namecards", "interface", "audio"].includes(next) && mods && !mods.some(mod => mod.subjects.some(own))) selection.status = "game";
      return selection;
    }),
    back: () => setSelection(current => current.parent || createCategorySelection("story")),
    search: query => setSelection(current => ({ ...current, query, trackGridScroll: createCategorySelection(current.category).trackGridScroll })),
    filter: patch => setSelection(current => ({
      ...current, trackGridScroll: createCategorySelection(current.category).trackGridScroll, ...patch
    })),
    openResource({ id, kind }) {
      // Opened from the list of everything, the rail keeps listing everything.
      setSelection(current => current.resourceId === id ? current : {
        ...createCategorySelection(kind), parent: current.parent || current, resourceId: id, ...(current.status === "game" ? { status: "game" } : {})
      });
      setSelectedCharacter?.(null);
    },
    choose: (selected, previewKey = "") => setSelection(current => ({ ...current, selected, previewKey })),
    refresh(characterName = "") {
      if (scope) {
        clearTimeout(timer.current);
        changed.current.add(characterName);
        return refresh();
      }
    },
    open(mod, key) {
      openManagerTarget({ ...subjectTarget(mod), subjectKey: key, storyId: selection.storyId });
    },
  };
}

// The listed kind (LISTED id) a thing of the game belongs to, for its page by part.
function LISTED_FOR(key, category) {
  const section = itemSection(key, itemCategory(category) ? category : key.includes("/namecardskin/") ? "namecards" : key.startsWith("audio/") ? "audio" : "interface");
  return ({ namecards: "namecards", themes: "themes", homeBackgrounds: "homeBackgrounds", music: "music" })[section] ||
    (LISTED.sounds.sections.includes(section) ? "sounds" : "");
}
export { LISTED_FOR as listedKindOf };

export function useSubjectFilter(view, characters, query, rail = false) {
  const { browsing, mods, category, storyIndex, section, status, conflicts, storyId, resourceId, listings } = view || {};
  const showStories = category === "all" || category === "story";
  const other = React.useMemo(() => browsing && mods && category !== "story"
    ? resourceGroups(mods, characters, conflicts, storyIndex?.names) : [], [browsing, mods, category, characters, conflicts, storyIndex?.names]);
  const everything = status === "game";
  const groups = React.useMemo(() => showStories && storyIndex?.ready
    ? buildStoryGroups(storyIndex, characters, conflicts, everything) : [], [showStories, storyIndex, characters, conflicts, everything]);
  // Every thing of a category listed one by one, the ones no Mod holds included.
  const items = React.useMemo(() => browsing && mods && (category === "all" || itemCategory(category))
    ? categoryItems({ category, listings, mods, names: storyIndex?.names }) : [], [browsing, mods, category, listings, storyIndex?.names]);
  const result = React.useMemo(() => {
    const empty = { subjects: [], cards: [], sections: [], stories: [], items: [], itemSections: [], modCount: 0 };
    if (!browsing || !mods) return empty;
    const opened = itemKey(resourceId);
    if (opened && !rail) {
      const entry = items.find(item => item.key === opened) ||
        categoryItems({ category, listings: {}, mods, names: storyIndex?.names }).find(item => item.key === opened) ||
        { id: resourceId, key: opened, kind: category, title: opened.split("/").at(-1).replace(/\.ab$/, ""), mods: [], bare: true };
      return { ...resourceDetail(itemGroup(entry), characters, query, status, conflicts, storyIndex?.names), item: entry };
    }
    if (itemCategory(category)) {
      const list = itemListing(items, query, rail ? "all" : section, rail && status !== "game" ? "all" : status);
      return { ...empty, ...list, sections: list.itemSections, modCount: list.packages.size, loading: !view.listingsReady && !list.items.length };
    }
    if (!showStories && resourceId && !rail) {
      const group = other.find(group => group.id === resourceId);
      return group ? resourceDetail(group, characters, query, status, conflicts, storyIndex?.names) : empty;
    }
    if (!showStories) return { ...empty, ...resourceListing(other, category, query, rail && status !== "game" ? "all" : status) };
    // A story without a Mod is opened from the list of everything, and stays open when that list is left.
    const story = storyId && (groups.find(group => group.id === storyId) || (storyIndex.ready && bareStory(storyIndex, storyId)));
    const pending = !storyIndex.ready;
    if (story && !rail) return storyDetail(story, characters, query, section, status, conflicts);
    const list = storyListing(groups, query, rail && storyId ? "all" : section, rail && storyId ? "all" : status);
    if (category === "story") return { ...empty, ...list, loading: pending, missingStory: !rail && storyId && !pending };
    // The list of everything shows each category's things; the groups of the others stay groups.
    const rest = resourceListing(other.filter(group => !["namecards", "themes", "homeBackgrounds", "portraitsUI", "ui", "music", "sounds", "voice"].includes(group.id)), category, query, status);
    const things = category === "all" ? itemListing(items, query, "all", status) : { items: [], packages: new Map() };
    for (const [id, mod] of things.packages) rest.packages.set(id, mod);
    const packages = list.packages;
    if (pending && !query) for (const mod of mods) packages.set(mod.characterName + "/" + mod.modName, mod);
    for (const [id, mod] of rest.packages) packages.set(id, mod);
    return { ...empty, ...rest, items: things.items, stories: list.stories, packages, loadingStories: pending };
  }, [browsing, mods, category, characters, query, section, status, conflicts, showStories, storyId, storyIndex, groups, rail, other, resourceId, items, view?.listingsReady]);
  return view && { ...view, ...result };
}
