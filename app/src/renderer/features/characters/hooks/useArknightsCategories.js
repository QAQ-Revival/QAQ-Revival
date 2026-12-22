import React from "react";
import { getLanguage, t } from "../../../../shared/i18n/index.mjs";
import { useCoalescedRefresh } from "../../../hooks/useCoalescedRefresh.js";
import { createCategorySelection, installedTabs, withCategories } from "../model/arknightsCategories.js";
import { bareStory, buildStoryGroups, operatorNames, storyDetail, storyIndexFor, storyListing } from "../model/arknightsStories.js";
import { categoryItems, itemCategory, itemGroup, itemId, itemKey, itemListing, itemSection, itemListedKind, orderSubjects, rememberSubject } from "../model/arknightsItems.js";
import { fileCategory, withResourceNames } from "../../arknights/listed.js";
import { CATEGORIES, isCategoryFolder } from "../../../../shared/arknights-library.mjs";

const noListings = {};
// Keep one index across the grid and rail. Opening a Mod must not queue a
// second library scan ahead of the appearance and conflict reads for that Mod.
export function useArknightsCategories(scope, openManagerTarget, characters, setSelectedCharacter, initialCategory = "all") {
  const [selection, setSelection] = React.useState(() => createCategorySelection(initialCategory));
  const tabs = React.useRef(new Map());
  const tab = React.useCallback(id => tabs.current.get(id) || createCategorySelection(id), []);
  React.useLayoutEffect(() => {
    if (!selection.parent) tabs.current.set(selection.category, selection);
  }, [selection]);
  const browsing = !!scope && selection.category !== "operators";
  const [index, setIndex] = React.useState({});
  const [catalogue, setCatalogue] = React.useState({});
  const inventory = index.scope === scope ? index.mods : null;
  const installed = React.useMemo(() => scope && installedTabs(inventory, characters || []), [scope, inventory, characters]);
  const error = index.scope === scope && index.error;
  const loaded = !!inventory;
  const storyVersion = index.storyVersion;
  const catalogueReady = catalogue.scope === scope && catalogue.storyVersion === storyVersion;
  const names = catalogueReady && catalogue.data?.names;
  const mods = React.useMemo(() => inventory && names ? inventory.map(mod => withResourceNames(mod, names)) : inventory, [inventory, names]);
  // The game's own files of the kinds a category lists one by one (every name card, theme, piece of
  // music…), read once per library when a page first needs them.
  const [listings, setListings] = React.useState({});
  // They depend on the game: a game set or updated later is read anew.
  const listingKey = scope && storyVersion !== undefined ? scope + "|" + storyVersion : "";
  const listingScope = listings.scope === listingKey ? listings : { scope: listingKey, data: noListings };
  const refs = catalogueReady && catalogue.data?.refs;
  React.useEffect(() => {
    if (!listingKey || !catalogueReady) return;
    let current = true;
    let worker;
    const finish = data => {
      worker?.terminate();
      if (current) setListings({ scope: listingKey, data });
    };
    window.api.refreshCharacters({ arknightsSubjects: true, gameBundles: "" }).then(result => {
      if (!current) return;
      const files = result?.success ? result.bundles : [];
      if (!files.length) return finish({ files });
      try {
        worker = new Worker(new URL("../model/arknightsItems.worker.js", import.meta.url), { type: "module" });
        worker.onmessage = event => finish({ prepared: event.data });
        worker.onerror = () => finish({ files });
        worker.postMessage({ files, names, refs, language: getLanguage() });
      } catch { finish({ files }); }
    }).catch(() => finish({ files: [] }));
    return () => { current = false; worker?.terminate(); };
  }, [listingKey, catalogueReady, names, refs]);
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
        rememberSubject(storyId);
        setSelection(current => {
          if (current.storyId === storyId) return current;
          const parent = current.parent || (["story", "all"].includes(current.category) ? current : tab("story"));
          // Opened from the list of everything, the rail keeps listing everything.
          return { ...createCategorySelection("story"), parent, storyId, ...(parent.status === "game" ? { status: "game" } : {}) };
        });
        setSelectedCharacter?.(null);
      },
      openOperator(operatorId) {
        const name = operators[operatorId];
        if (!name) return;
        setSelection(tab("operators"));
        openManagerTarget({ gameId: "arknights", characterName: name });
      },
    };
  }, [scope, catalogue, storyVersion, mods, error, characters, openManagerTarget, setSelectedCharacter, tab]);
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
            m.modName === result.mods[i].modName && m.enabled === result.mods[i].enabled)) return true;
      setIndex(previous => ({
        scope,
        storyVersion: result.storyVersion,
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
    status: selection.parent || selection.statusChosen ? selection.status : installed.has(selection.category) ? "all" : "game",
    storyIndex,
    listings: listingScope.data,
    listingsReady: listingScope.data !== noListings,
    detail: !!(selection.storyId || selection.resourceId),
    select: next => setSelection(tab(next)),
    back: () => setSelection(current => current.parent || tab("story")),
    search: query => setSelection(current => ({ ...current, query, trackGridScroll: createCategorySelection(current.category).trackGridScroll })),
    filter: patch => setSelection(current => ({
      ...current, trackGridScroll: createCategorySelection(current.category).trackGridScroll, ...patch,
      statusChosen: current.statusChosen || patch.status !== undefined
    })),
    openResource({ id, kind }) {
      rememberSubject(id);
      // Opened from the list of everything, the rail keeps listing everything.
      setSelection(current => current.resourceId === id ? current : {
        ...createCategorySelection(kind), parent: current.parent || current, resourceId: id, ...(current.status === "game" ? { status: "game" } : {})
      });
      setSelectedCharacter?.(null);
    },
    refresh(characterName = "") {
      if (scope) {
        clearTimeout(timer.current);
        changed.current.add(characterName);
        return refresh();
      }
    },
    // Shows a version on the page of what it is of. False when it is of an operator, whose page is another.
    reveal({ characterName, modName }) {
      if (!isCategoryFolder(characterName)) return false;
      const mod = mods?.find(item => item.characterName === characterName && item.modName === modName);
      const subject = mod?.subjects[0];
      const focusPart = mod?.bundles?.[0]?.key || "";
      if (subject && (subject.category === "story" || subject.category === "cg")) {
        const storyId = (storyIndex.modRefs[characterName + "/" + modName]?.[subject.key] || storyIndex.refs?.[subject.key] || subject).storyIds?.find(id => storyIndex.stories[id]);
        setSelection({ ...createCategorySelection("story"), parent: tab("story"), storyId: storyId || "unassigned", focusPart });
      } else if (subject) {
        const key = subject.key || "?" + characterName + "/" + modName;
        const kind = fileCategory(key, subject.category, storyIndex.refs);
        setSelection({ ...createCategorySelection(kind), parent: tab(kind), resourceId: itemId(key.toLowerCase()), focusPart });
      } else setSelection(tab(characterName === CATEGORIES.namecards.folder ? "namecards" : characterName === CATEGORIES.interface.folder ? "interface" :
        characterName === CATEGORIES.audio.folder ? "audio" : characterName === CATEGORIES.other.folder ? "other" : "story"));
      setSelectedCharacter?.(null);
      return true;
    },
  };
}

// The listed kind (LISTED id) a thing of the game belongs to, for its page by part.
function LISTED_FOR(key, category) {
  if (key.startsWith("?")) return "";
  return itemListedKind(itemSection(key, category)) || (category === "audio" ? "sounds" : "other");
}
export { LISTED_FOR as listedKindOf };

export function useSubjectFilter(view, characters, query, rail = false) {
  const { browsing, mods, category, storyIndex, section, status, storyId, resourceId, listings } = view || {};
  const showStories = category === "all" || category === "story";
  const everything = status === "game";
  const sort = view?.sort || "common";
  const groups = React.useMemo(() => showStories && storyIndex?.ready
    ? orderSubjects(buildStoryGroups(storyIndex, characters, everything), sort) : [], [showStories, storyIndex, characters, everything, sort]);
  // Every thing of a category listed one by one, the ones no Mod holds included.
  const items = React.useMemo(() => browsing && mods && (category === "all" || itemCategory(category))
    ? orderSubjects(categoryItems({ category, listings, mods, names: storyIndex?.names, refs: storyIndex?.refs }), sort) : [], [browsing, mods, category, listings, storyIndex?.names, storyIndex?.refs, sort]);
  const result = React.useMemo(() => {
    const empty = { sections: [], stories: [], items: [], itemSections: [], modCount: 0 };
    if (!browsing || !mods) return empty;
    const opened = itemKey(resourceId);
    if (opened && !rail) {
      const entry = items.find(item => item.key === opened) ||
        categoryItems({ category, listings: {}, mods, names: storyIndex?.names }).find(item => item.key === opened) ||
        { id: resourceId, key: opened, kind: category, title: opened.split("/").at(-1).replace(/\.ab$/, ""), mods: [], bare: true };
      return { ...empty, item: itemGroup(entry), modCount: entry.mods.length };
    }
    if (itemCategory(category)) {
      const list = itemListing(items, query, rail ? "all" : section, rail && status !== "game" ? "all" : status);
      return { ...empty, ...list, sections: list.itemSections, modCount: list.packages.size, loading: !view.listingsReady && !list.items.length };
    }
    if (!showStories) return empty;
    // A story without a Mod is opened from the list of everything, and stays open when that list is left.
    const story = storyId && (groups.find(group => group.id === storyId) || (storyIndex.ready && bareStory(storyIndex, storyId)));
    const pending = !storyIndex.ready;
    if (story && !rail) return { ...empty, ...storyDetail(story) };
    const list = storyListing(groups, query, rail && storyId ? "all" : section, rail && storyId ? "all" : status);
    if (category === "story") return { ...empty, ...list, loading: pending, missingStory: !rail && storyId && !pending };
    // The list of everything shows each category's things; the groups of the others stay groups.
    const things = category === "all" ? itemListing(items, query, "all", status) : { items: [], packages: new Map() };
    const packages = list.packages;
    if (pending && !query) for (const mod of mods) packages.set(mod.characterName + "/" + mod.modName, mod);
    for (const [id, mod] of things.packages) packages.set(id, mod);
    return { ...empty, items: things.items, stories: list.stories, packages, loadingStories: pending };
  }, [browsing, mods, category, query, section, status, showStories, storyId, storyIndex, groups, rail, resourceId, items, view?.listingsReady]);
  return view && { ...view, ...result };
}
