import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { useCoalescedRefresh } from "../../../hooks/useCoalescedRefresh.js";
import { createCategorySelection, groupSubjects, subjectTarget } from "../model/arknightsCategories.js";
import { buildStoryGroups, operatorNames, outsideStories, storyDetail, storyIndexFor, storyListing } from "../model/arknightsStories.js";

// Keep one index across the grid and rail. Opening a Mod must not queue a
// second library scan ahead of the appearance and conflict reads for that Mod.
export function useArknightsCategories(scope, openManagerTarget, characters, setSelectedCharacter) {
  const [selection, setSelection] = React.useState(() => createCategorySelection("all"));
  const browsing = !!scope && selection.category !== "operators";
  const [index, setIndex] = React.useState({});
  const [catalogue, setCatalogue] = React.useState({});
  const mods = index.scope === scope ? index.mods : null;
  const error = index.scope === scope && index.error;
  const loaded = !!mods;
  const storyVersion = index.storyVersion;
  React.useEffect(() => {
    // Wait for the first subject read so the main process can reuse the
    // bindings for target-level references within a shared picture atlas.
    if (!scope || !loaded) return;
    let current = true;
    window.api.refreshCharacters({ arknightsSubjects: true, storyTitles: true }).then(result => {
      if (current) setCatalogue({ scope, storyVersion, data: result?.success ? result : {} });
    }).catch(() => { if (current) setCatalogue({ scope, storyVersion, data: {} }); });
    return () => { current = false; };
  }, [scope, loaded, storyVersion]);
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
          return { ...createCategorySelection("story"), parent, storyId, expanded: new Set() };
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
  const refresh = useCoalescedRefresh(async (_, current) => {
    if (!scope) return;
    const pending = changed.current;
    const characterName = mods && pending.size === 1 ? [...pending][0] : "";
    pending.clear();
    try {
      let result = await window.api.refreshCharacters({ arknightsSubjects: true, characterName });
      // Partial reads retain other Mods' target references. Those refer to
      // the previous scripts after a hot update, so refresh them together.
      const versionChanged = characterName && result?.success && result.storyVersion !== storyVersion;
      if (current() && versionChanged) result = await window.api.refreshCharacters({ arknightsSubjects: true });
      if (!current()) return;
      if (!result?.success || !result.mods) throw Error(result?.error || t("characters.errors.loadList"));
      setIndex(previous => ({
        scope,
        storyVersion: result.storyVersion,
        conflicts: result.conflicts,
        mods: characterName && !versionChanged && previous.scope === scope && previous.mods
          ? previous.mods.filter(mod => mod.characterName !== characterName).concat(result.mods)
          : result.mods,
      }));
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
    refresh();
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
    conflicts: index.scope === scope ? index.conflicts : undefined,
    select: next => setSelection(current => ({ ...createCategorySelection(next), query: current.storyId ? "" : current.query })),
    back: () => setSelection(current => current.parent || createCategorySelection("story")),
    search: query => setSelection(current => ({ ...current, query, trackGridScroll: createCategorySelection(current.category).trackGridScroll })),
    filter: patch => setSelection(current => ({
      ...current, trackGridScroll: createCategorySelection(current.category).trackGridScroll, ...patch
    })),
    expand(key, open) {
      setSelection(current => {
        if (!current.storyId || current.expanded.has(key) === open) return current;
        const expanded = new Set(current.expanded);
        if (open) expanded.add(key);
        else expanded.delete(key);
        return { ...current, expanded };
      });
    },
    refresh(characterName = "") {
      if (scope) {
        clearTimeout(timer.current);
        changed.current.add(characterName);
        return refresh();
      }
    },
    open(mod, key) {
      if (selection.storyId) setSelection(current => ({ ...current, selected: mod.characterName + "/" + mod.modName }));
      openManagerTarget({ ...subjectTarget(mod), subjectKey: key, storyId: selection.storyId });
    },
  };
}

export function useSubjectFilter(view, characters, query, rail = false) {
  const { browsing, mods, category, storyIndex, section, status, conflicts, storyId } = view || {};
  const showStories = category === "all" || category === "story";
  const groups = React.useMemo(() => showStories && storyIndex?.ready
    ? buildStoryGroups(storyIndex, characters, conflicts) : [], [showStories, storyIndex, characters, conflicts]);
  const result = React.useMemo(() => {
    const empty = { subjects: [], cards: [], sections: [], stories: [], modCount: 0 };
    if (!browsing || !mods) return empty;
    if (!showStories) return groupSubjects(mods, category, characters, query, {}, section, status, conflicts);
    const story = storyId && groups.find(group => group.id === storyId);
    const pending = !storyIndex.ready;
    if (story && !rail) return storyDetail(story, characters, query, section, status, conflicts);
    const list = storyListing(groups, query, rail && storyId ? "all" : section, rail && storyId ? "all" : status);
    if (category === "story") return { ...empty, ...list, loading: pending, missingStory: !rail && storyId && !pending };
    const rest = groupSubjects(outsideStories(mods), category, characters, query, {}, section, status, conflicts);
    const packages = list.packages;
    if (pending && !query) for (const mod of mods) packages.set(mod.characterName + "/" + mod.modName, mod);
    for (const card of rest.cards) packages.set(card.id, card.mod);
    return { ...rest, stories: list.stories, packages, loadingStories: pending };
  }, [browsing, mods, category, characters, query, section, status, conflicts, showStories, storyId, storyIndex, groups, rail]);
  return view && { ...view, ...result };
}
