import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { libraryLayout } from "../model/libraryCategories.js";

const label = id => t("characters.categories." + id);
export const kindLabel = place => t("characters.kinds." + place.split(".")[1]);
// A place on its own: "武器", or "场景与载具 · 滑翔翼" where the tab has kinds.
export const placeLabel = place => place.includes(".") ? `${label(place.split(".")[0])} · ${kindLabel(place)}` : label(place);

export function LibraryTabs({ view, rail = false }) {
  if (!view) return null;
  if (rail) return (
    <select className="select character-rail-category" aria-label={t("navigation.charactersOverview")}
      value={view.id} onChange={event => view.select(event.target.value)}>
      {view.tabs.map(id => <option key={id} value={id}>{label(id)}</option>)}
    </select>
  );
  return (
    <div className="segmented character-categories" role="group" aria-label={t("navigation.charactersOverview")}>
      {view.tabs.map(id => <button type="button" key={id} data-library-category={id}
        aria-pressed={view.id === id} className={view.id === id ? "active" : ""} onClick={() => view.select(id)}>
        {label(id)}
      </button>)}
    </div>
  );
}

export function useFolderView(library, characters) {
  return React.useMemo(() => {
    if (!library) return null;
    const layout = libraryLayout(library.gameId, characters, library.map);
    return {
      ...library, ...layout,
      id: layout.tabs.includes(library.id) ? library.id : "all",
      // A folder's place as the menus offer it.
      settingOf: name => [library.placeOf(name), library.typeOf(name)].find(place => layout.places.includes(place)),
      // The name on a folder's card.
      labelOf: name => layout.isLoose(name) ? t("characters.categories.loose") : name,
    };
  }, [library, characters]);
}
