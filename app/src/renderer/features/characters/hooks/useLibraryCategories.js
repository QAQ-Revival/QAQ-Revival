import React from "react";
import { ALL, formerPlaces } from "../model/libraryCategories.js";

// Arknights is the exception to tabs that are folders: its categories come from what a Mod replaces in the game
// (useArknightsCategories.js), the same way as in AMR. main/characters/library.cjs says why.
// Keep the chosen tab while drilling into a Mod. A new game opens on All.
export function useLibraryCategories(gameId) {
  const [current, setCurrent] = React.useState(null);
  const id = current && current.gameId === gameId ? current.id : ALL;
  React.useEffect(() => { setCurrent({ gameId, id: ALL }); }, [gameId]);
  return React.useMemo(() => !gameId || gameId === "arknights" ? null : {
    gameId, id,
    select(next) {
      sessionStorage.removeItem("charview-scroll");
      document.querySelector(".main-content")?.scrollTo(0, 0);
      setCurrent({ gameId, id: next });
    },
  }, [gameId, id]);
}

// Once: folders the player had filed by hand while the tabs were not on disk yet go where they were shown. Returns
// whether the list has to be read again.
export async function applyFormerPlaces(gameId) {
  const key = "qaqr.library.categories." + gameId, saved = localStorage.getItem(key);
  if (!saved) return false;
  let places = [];
  try { places = formerPlaces(JSON.parse(saved)); } catch { /* Nothing readable was kept. */ }
  for (const { name, place } of places) await window.api.setCharacterPlace(name, place);
  localStorage.removeItem(key);
  return places.length > 0;
}
