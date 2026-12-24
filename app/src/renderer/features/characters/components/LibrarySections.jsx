import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { ALL, libraryLayout, nameKey, toPlace } from "../model/libraryCategories.js";

// The name of a tab, or of the kind where a place has one.
export const shelfLabel = place => {
  if (place === ALL) return t("characters.categories.all");
  const key = nameKey(place), { tab, kind } = toPlace(place);
  return key ? t(key) : kind || tab;
};
// A place on its own: "武器", or "场景与载具 · 滑翔翼" where the tab has kinds.
export const placeLabel = place => place.includes("/") ? `${shelfLabel(toPlace(place).tab)} · ${shelfLabel(place)}` : shelfLabel(place);

export function LibraryTabs({ view, rail = false }) {
  if (!view) return null;
  if (rail) return (
    <select className="select character-rail-category" aria-label={t("navigation.charactersOverview")}
      value={view.id} onChange={event => view.select(event.target.value)}>
      {view.tabs.map(id => <option key={id} value={id}>{shelfLabel(id)}</option>)}
    </select>
  );
  return (
    <div className="segmented character-categories" role="group" aria-label={t("navigation.charactersOverview")}>
      {view.tabs.map(id => <button type="button" key={id} data-library-category={id}
        aria-pressed={view.id === id} className={view.id === id ? "active" : ""} onClick={() => view.select(id)}>
        {shelfLabel(id)}
      </button>)}
    </div>
  );
}

// layout: the tabs that came with the list of folders.
export function useFolderView(library, characters, layout) {
  return React.useMemo(() => {
    if (!library) return null;
    const view = libraryLayout(characters, layout), loose = new Set(characters.filter(row => row.loose).map(row => row.name));
    return {
      ...library, ...view,
      id: view.tabs.includes(library.id) ? library.id : ALL,
      // The name on a folder's card. From before there were tabs, everything of one kind lay in one folder.
      labelOf: name => loose.has(name) ? t("characters.categories.loose") : name,
    };
  }, [library, characters, layout]);
}
