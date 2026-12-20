import React from "react";
import { ThemeProvider } from "./ThemeProvider.jsx";
import { t } from "../../shared/i18n/index.mjs";
import { useArknightsCategories } from "../features/characters/hooks/useArknightsCategories.js";
import { getCharacterPinnedStorageKey, readCharacterPinnedSet, writeCharacterPinnedSet } from "../features/characters/model/characterHelpers.js";
import { Action, Categories, Library, buildDirectory, idOf, ownerOf } from "../features/arknights/overlay/Library.jsx";
import { ModPage, OperatorPage, StoryPage, SubjectPage, useOperations } from "../features/arknights/overlay/Pages.jsx";
import { useCoalescedRefresh } from "../hooks/useCoalescedRefresh.js";
import "./overlay-app.css";

const OPACITY_KEY = "qaqr.overlay.libraryOpacity";
const PARTS_KEY = "qaqr.overlay.byPart";
const pages = { operator: OperatorPage, story: StoryPage, mod: ModPage, subject: SubjectPage };
const empty = [];

function Browser({ controls }) {
  const [stack, setStack] = React.useState([]);
  const [characters, setCharacters] = React.useState(null);
  const [error, setError] = React.useState("");
  const [revision, bump] = React.useReducer(n => n + 1, 0);
  const timer = React.useRef();
  const refresh = React.useCallback(() => {
    clearTimeout(timer.current);
    timer.current = setTimeout(bump, 80);
  }, []);
  const [favorites, setFavorites] = React.useState(() => readCharacterPinnedSet("arknights"));
  const [parts, changeParts] = React.useState(() => localStorage.getItem(PARTS_KEY) !== "whole");
  const push = React.useCallback(route => setStack(previous => {
    const at = previous.findIndex(item => item.type === route.type && item.id === route.id);
    return at < 0 ? [...previous, route] : [...previous.slice(0, at), route];
  }), []);
  const openOperator = React.useCallback(name => push({ type: "operator", id: name }), [push]);
  const openTarget = React.useCallback(target => openOperator(target.characterName), [openOperator]);
  const view = useArknightsCategories("arknights", openTarget, characters || empty, undefined, "operators");
  const ops = useOperations(refresh, view.storyIndex);
  const read = useCoalescedRefresh(async (_, current) => {
    const result = await window.api.getCharacters();
    if (!current()) return;
    setError(result.error || "");
    if (result.success) setCharacters(result.characters);
  });
  React.useEffect(() => { read(); }, [revision, read]);
  React.useEffect(() => {
    const off = window.api.onModsChanged(change => {
      if (change?.reason === "mod-preview-changed" || (change?.gameId && change.gameId !== "arknights")) return;
      refresh();
    });
    const storage = event => { if (event.key === getCharacterPinnedStorageKey("arknights")) setFavorites(readCharacterPinnedSet("arknights")); };
    window.addEventListener("storage", storage);
    return () => { off?.(); clearTimeout(timer.current); window.removeEventListener("storage", storage); };
  }, [refresh]);
  const data = React.useMemo(() => buildDirectory(characters || empty, favorites, view),
    [characters, favorites, view.storyIndex, view.mods, view.conflicts, view.listings]);
  // Opening a Mod below an operator reuses the operator's in-flight read.
  // A library change starts a new set of reads for the pages still open.
  const readOperator = React.useMemo(() => {
    const pending = new Map();
    return name => {
      if (!pending.has(name)) {
        if (pending.size >= 8) pending.delete(pending.keys().next().value);
        const result = window.api.getMods(name).catch(error => ({ error: error.message }));
        pending.set(name, result);
        result.then(value => { if (!value.success) pending.delete(name); });
      }
      return pending.get(name);
    };
  }, [revision]);
  const go = route => setStack(old => [...old.slice(0, -1), route]);
  const pop = React.useCallback(() => setStack(old => {
    const current = old.at(-1);
    return current?.part ? [...old.slice(0, -1), { ...current, part: current.fromGame ? "game" : null, fromGame: false }] : old.slice(0, -1);
  }), []);
  React.useEffect(() => {
    const back = event => {
      if (event.key !== "Escape" || event.defaultPrevented || document.fullscreenElement ||
          document.querySelector("dialog[open], .modal-backdrop, .amr-shade")) return;
      if (stack.length) pop();
      else window.overlayApi.hideOverlay();
    };
    window.addEventListener("keydown", back);
    return () => window.removeEventListener("keydown", back);
  }, [stack, pop]);
  const context = { data, view, ops, controls, characters, push, go, pop, openOperator, readOperator, parts,
    setParts(value) { changeParts(value); localStorage.setItem(PARTS_KEY, value ? "parts" : "whole"); },
    openMod(mod) { push({ type: "mod", id: idOf(mod), ...ownerOf(mod), mod }); },
    toggleFavorite(name) {
      const next = new Set(favorites);
      if (next.has(name)) next.delete(name); else next.add(name);
      writeCharacterPinnedSet("arknights", next);
      setFavorites(next);
    }
  };
  return <Library.Provider value={context}>
    <div className="amr-page" hidden={!!stack.length}><Categories /></div>
    {stack.map((route, i) => {
      const Page = pages[route.type];
      return <div key={route.type + "/" + route.id} hidden={i < stack.length - 1} className="amr-page">
        <Page route={route} />
      </div>;
    })}
    {ops.dialogs}
    {error && <button className="amr-error" onClick={() => setError("")}>{error}</button>}
  </Library.Provider>;
}

// The hidden prewarmed window must not start a second library scan on launch.
export default function OverlayApp() {
  const [opened, setOpened] = React.useState(!document.hidden);
  const [pinned, setPinned] = React.useState(false);
  const [scale, setScale] = React.useState(1);
  const [opacity] = React.useState(() => {
    const stored = Number(localStorage.getItem(OPACITY_KEY));
    return stored >= 60 && stored <= 100 ? stored : 92;
  });
  React.useEffect(() => {
    const show = () => { if (!document.hidden) setOpened(true); };
    show();
    document.addEventListener("visibilitychange", show);
    const shown = window.overlayApi.onWindowShown(() => setOpened(true));
    const hidden = window.overlayApi.onWindowHidden(() => {
      // Hiding with the overlay hotkey should leave the next open in panel mode.
      if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
    });
    const changed = window.overlayApi.onOverlayScaleChanged(data => setScale(Number(data.scale) || 1));
    window.overlayApi.getSettings().then(value => setScale(Number(value?.settings?.overlayScale ?? value?.overlayScale) || 1));
    return () => { shown?.(); hidden?.(); changed?.(); document.removeEventListener("visibilitychange", show); };
  }, []);
  const controls = <>
    <Action icon="pin" active={pinned} title={t("overlay.pin.window")} onClick={() => {
      window.overlayApi.togglePin(!pinned);
      setPinned(!pinned);
    }} />
    <Action icon="x" title={t("overlay.actions.close")} onClick={() => window.overlayApi.hideOverlay()} />
  </>;
  return <ThemeProvider>
    <div className="overlay-app" style={{ "--overlay-ui-scale": scale, "--amr-opacity": opacity + "%" }}>
      <div className="overlay-app-panel">
        {opened && <Browser controls={controls} />}
      </div>
    </div>
  </ThemeProvider>;
}
