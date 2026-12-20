import React from "react";
import { categoryOf, libraryTypes, sectionsOf } from "../model/libraryCategories.js";

function read(key) {
  try {
    const value = JSON.parse(localStorage.getItem(key));
    if (value && typeof value === "object" && !Array.isArray(value)) return value;
  } catch { /* The native defaults also work without saved settings. */ }
  return {};
}

// Keep the chosen filter while drilling into a Mod. A new game opens on All.
export function useLibraryCategories(gameId, open) {
  const key = "qaqr.library.categories." + gameId;
  const [current, setCurrent] = React.useState(null);
  const initial = React.useMemo(() => ({ key, id: "all", map: read(key) }), [key]);
  const state = current?.key === key ? current : initial;
  React.useEffect(() => { setCurrent(initial); }, [initial]);
  return React.useMemo(() => {
    if (!gameId || gameId === "arknights") return null;
    const select = id => {
      sessionStorage.removeItem("charview-scroll");
      document.querySelector(".main-content")?.scrollTo(0, 0);
      setCurrent({ ...state, id });
    };
    const update = (map, id = state.id) => {
      localStorage.setItem(key, JSON.stringify(map));
      setCurrent({ ...state, map, id });
    };
    return {
      ...state, select, open, types: libraryTypes,
      typeOf: name => categoryOf(name, state.map),
      sections: rows => sectionsOf(rows, state.map),
      assign(name, id, reveal = false) {
        const map = { ...state.map, [name]: id };
        if (!libraryTypes.includes(id)) delete map[name];
        update(map, reveal ? categoryOf(name, map) : state.id);
      },
      rename(name, nextName) {
        const type = categoryOf(name, state.map);
        if (!Object.hasOwn(state.map, name) && (!nextName || type === "characters")) return;
        const map = { ...state.map, ...(nextName ? { [nextName]: type } : {}) };
        delete map[name];
        update(map);
      },
    };
  }, [gameId, key, state, open]);
}
