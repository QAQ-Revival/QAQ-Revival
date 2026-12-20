import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { useCoalescedRefresh } from "../../../hooks/useCoalescedRefresh.js";
import { createCategorySelection, groupSubjects, subjectTarget } from "../model/arknightsCategories.js";

// Keep one index across the grid and rail. Opening a Mod must not queue a
// second library scan ahead of the appearance and conflict reads for that Mod.
export function useArknightsCategories(scope, openManagerTarget) {
  const [selection, setSelection] = React.useState(() => createCategorySelection("operators"));
  const browsing = !!scope && selection.category !== "operators";
  const [index, setIndex] = React.useState({});
  const mods = index.scope === scope ? index.mods : null;
  const changed = React.useRef(new Set());
  const refresh = useCoalescedRefresh(async (_, current) => {
    if (!browsing) return;
    const pending = changed.current;
    const characterName = mods && pending.size === 1 ? [...pending][0] : "";
    pending.clear();
    try {
      const result = await window.api.refreshCharacters({ arknightsSubjects: true, characterName });
      if (!current()) return;
      if (!result?.success || !result.mods) throw Error(result?.error || t("characters.errors.loadList"));
      setIndex(previous => ({
        scope,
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
    if (!browsing) return;
    changed.current.clear();
    refresh();
    let timer;
    const unsubscribe = window.api.onModsChanged?.((data = {}) => {
      if ((data.gameId && data.gameId !== "arknights") || data.reason === "mod-preview-changed") return;
      changed.current.add(data.fullRefresh || data.characterName === "__all__" ? "" : data.characterName || "");
      clearTimeout(timer);
      timer = setTimeout(refresh, 140);
    });
    return () => {
      clearTimeout(timer);
      unsubscribe?.();
    };
  }, [scope, browsing, refresh]);

  if (!scope) return null;
  return {
    ...selection, browsing, mods, loading: browsing && !mods, error: index.scope === scope && index.error,
    select: next => setSelection(createCategorySelection(next)),
    refresh() {
      if (browsing) {
        changed.current.clear();
        return refresh();
      }
    },
    open(mod, key) {
      openManagerTarget({ ...subjectTarget(mod), subjectKey: key });
    },
  };
}

export function useSubjectFilter(view, characters, query) {
  const { browsing, mods, category } = view || {};
  const result = React.useMemo(() => browsing && mods
    ? groupSubjects(mods, category, characters, query)
    : { subjects: [], modCount: 0 }, [browsing, mods, category, characters, query]);
  return view && { ...view, ...result };
}
