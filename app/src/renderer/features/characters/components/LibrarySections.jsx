import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";

const label = id => t("characters.categories." + id);

export function LibraryTabs({ view, rail = false }) {
  if (!view) return null;
  const ids = ["all", "characters", ...view.sections.filter(([id]) => id !== "characters").map(([id]) => id)];
  if (rail) return (
    <select className="select character-rail-category" aria-label={t("navigation.charactersOverview")}
      value={view.id} onChange={event => view.select(event.target.value)}>
      {ids.map(id => <option key={id} value={id}>{label(id)}</option>)}
    </select>
  );
  return (
    <div className="segmented character-categories" role="group" aria-label={t("navigation.charactersOverview")}>
      {ids.map(id => <button type="button" key={id} data-library-category={id}
        aria-pressed={view.id === id} className={view.id === id ? "active" : ""} onClick={() => view.select(id)}>
        {label(id)}
      </button>)}
    </div>
  );
}

export function useFolderView(library, characters) {
  return React.useMemo(() => {
    if (!library) return null;
    const sections = library.groupByCategory(characters);
    const id = library.id === "characters" || sections.some(([key]) => key === library.id) ? library.id : "all";
    return { ...library, sections, id };
  }, [library, characters]);
}
