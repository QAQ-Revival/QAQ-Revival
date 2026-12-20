import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { useCoalescedRefresh } from "../../../hooks/useCoalescedRefresh.js";
import { createCategorySelection, groupSubjects, subjectTarget } from "../model/arknightsCategories.js";

// Keep one index across the grid and rail. Opening a Mod must not queue a
// second library scan ahead of the appearance and conflict reads for that Mod.
export function useArknightsCategories(scope, openManagerTarget) {
  const [selection, setSelection] = React.useState(() => createCategorySelection("all"));
  const browsing = !!scope && selection.category !== "operators";
  const [index, setIndex] = React.useState({});
  const [catalogue, setCatalogue] = React.useState({});
  React.useEffect(() => {
    if (!scope || !["all", "cg"].includes(selection.category)) return;
    let current = true;
    window.api.refreshCharacters({ arknightsSubjects: true, storyTitles: true }).then(result => {
      if (current && result?.success) setCatalogue({ scope, titles: result.titles });
    }).catch(() => {}); // A missing game or older worker leaves the Mod names intact.
    return () => { current = false; };
  }, [scope, selection.category]);
  const mods = index.scope === scope ? index.mods : null;
  const changed = React.useRef(new Set());
  const timer = React.useRef();
  const refresh = useCoalescedRefresh(async (_, current) => {
    if (!scope) return;
    const pending = changed.current;
    const characterName = mods && pending.size === 1 ? [...pending][0] : "";
    pending.clear();
    try {
      const result = await window.api.refreshCharacters({ arknightsSubjects: true, characterName });
      if (!current()) return;
      if (!result?.success || !result.mods) throw Error(result?.error || t("characters.errors.loadList"));
      setIndex(previous => ({
        scope,
        conflicts: result.conflicts,
        mods: characterName && previous.scope === scope && previous.mods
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
    ...selection, browsing, all: selection.category === "all", mods, loading: browsing && !mods, error: index.scope === scope && index.error,
    titles: catalogue.scope === scope ? catalogue.titles : undefined,
    conflicts: index.scope === scope ? index.conflicts : undefined,
    select: next => setSelection(createCategorySelection(next)),
    filter: patch => setSelection(current => ({
      ...createCategorySelection(current.category), section: current.section, status: current.status, ...patch
    })),
    refresh(characterName = "") {
      if (scope) {
        clearTimeout(timer.current);
        changed.current.add(characterName);
        return refresh();
      }
    },
    open(mod, key) {
      openManagerTarget({ ...subjectTarget(mod), subjectKey: key });
    },
  };
}

export function useSubjectFilter(view, characters, query) {
  const { browsing, mods, category, titles, section, status, conflicts } = view || {};
  const result = React.useMemo(() => browsing && mods
    ? groupSubjects(mods, category, characters, query, titles, section, status, conflicts)
    : { subjects: [], cards: [], sections: [], modCount: 0 }, [browsing, mods, category, characters, query, titles, section, status, conflicts]);
  return view && { ...view, ...result };
}
