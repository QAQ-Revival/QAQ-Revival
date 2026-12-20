import React from "react";
import { t } from "../../shared/i18n/index.mjs";
import { Icon } from "../components/Icon.jsx";
import { ThemeProvider } from "./ThemeProvider.jsx";
import { GameUpdatesProvider } from "../hooks/useGameUpdates.js";
import { useArknightsCategories } from "../features/characters/hooks/useArknightsCategories.js";
import { useLibraryCategories } from "../features/characters/hooks/useLibraryCategories.js";
import { useLoaderFilter } from "../lib/modLoaders.js";
import "./overlay-app.css";

const CharacterView = React.lazy(() => import("../features/characters/CharacterView.jsx"));
const ModView = React.lazy(() => import("../features/mods/ModView.jsx"));
const ArknightsResourceView = React.lazy(() => import("../features/characters/components/ArknightsResourceView.jsx"));

const SCALE_MIN = 0.85, SCALE_MAX = 1.45, SCALE_STEP = 0.15;
const OPACITY_KEY = "qaqr.overlay.libraryOpacity";
const noop = () => {};
// A click on one of these in a list opens what it stands for; the overlay then shows that alone.
const OPENS = ".mod-row, .ak-work-choose, .ak-part-tile";
const STAYS = "button[role=switch], input, select, label, .toggle-switch-refined, .mod-row-check, [data-open-package], a";

function readOpacity() {
  const value = Number(localStorage.getItem(OPACITY_KEY));
  return Number.isFinite(value) && value >= 60 && value <= 100 ? value : 100;
}

// The overlay's own controls, as its classic list has them: how large and how opaque it is, and
// whether it stays shown when the game takes the focus.
function OverlaySettings({ scale, onScale, opacity, onOpacity, pinned, onPin, onClose }) {
  const [hotkey, setHotkey] = React.useState("");
  React.useEffect(() => { window.overlayApi.getHotkey?.().then(value => setHotkey(value?.hotkey || value || "")).catch(() => {}); }, []);
  return <div className="overlay-app-settings" role="dialog" aria-label={t("overlay.settings.heading")}>
    <div className="overlay-app-settings-head">
      <strong>{t("overlay.settings.heading")}</strong>
      <button type="button" className="icon-btn" aria-label={t("overlay.actions.close")} onClick={onClose}><Icon name="x" size={16} /></button>
    </div>
    <label className="overlay-app-setting">
      <span>{t("overlay.zoom.title")}</span>
      <span className="overlay-app-stepper">
        <button type="button" className="icon-btn" disabled={scale <= SCALE_MIN + 0.001} aria-label={t("overlay.zoom.out")} onClick={() => onScale(scale - SCALE_STEP)}><Icon name="minus" size={14} /></button>
        <button type="button" className="btn btn-sm" title={t("overlay.zoom.reset")} onClick={() => onScale(1)}>{Math.round(scale * 100)}%</button>
        <button type="button" className="icon-btn" disabled={scale >= SCALE_MAX - 0.001} aria-label={t("overlay.zoom.in")} onClick={() => onScale(scale + SCALE_STEP)}><Icon name="plus" size={14} /></button>
      </span>
    </label>
    <label className="overlay-app-setting">
      <span>{t("overlay.appearance.opacity")}</span>
      <span className="overlay-app-stepper">
        <input type="range" min="60" max="100" value={opacity} onChange={event => onOpacity(Number(event.target.value))} />
        <span>{opacity}%</span>
      </span>
    </label>
    <label className="overlay-app-setting">
      <span>{t("overlay.pin.window")}</span>
      <input type="checkbox" checked={pinned} onChange={event => onPin(event.target.checked)} />
    </label>
    {hotkey && <div className="overlay-app-setting"><span>{t("overlay.hotkeys.showOverlay")}</span><kbd>{hotkey}</kbd></div>}
  </div>;
}

// The overlay of Arknights: the manager's own pages, one at a time, in the overlay's size.
export default function OverlayApp() {
  const [activeGame, setActiveGame] = React.useState(null);
  const [selectedCharacter, setSelectedCharacter] = React.useState(null);
  const [managerTarget, setManagerTarget] = React.useState(null);
  const [cache, setCache] = React.useState(null);
  const [detail, setDetail] = React.useState(false);
  const [settings, setSettings] = React.useState(false);
  // The list's own actions (import, organise, refresh…) wait in a menu, as a phone keeps them.
  const [actions, setActions] = React.useState(false);
  const [pinned, setPinned] = React.useState(false);
  const [scale, setScale] = React.useState(1);
  const [opacity, setOpacity] = React.useState(readOpacity);
  const loaderFilter = useLoaderFilter(activeGame);
  const libraryCategories = useLibraryCategories(activeGame?.id);
  React.useEffect(() => {
    window.api.getConfig().then(result => { if (result?.success) setActiveGame(result.config.activeGame || null); }).catch(() => {});
    window.overlayApi.getSettings?.().then(result => { if (Number.isFinite(Number(result?.settings?.overlayScale ?? result?.overlayScale))) setScale(Number(result.settings?.overlayScale ?? result.overlayScale)); }).catch(() => {});
    const offScale = window.overlayApi.onOverlayScaleChanged?.(data => { if (Number.isFinite(Number(data?.scale))) setScale(Number(data.scale)); });
    return () => offScale?.();
  }, []);
  const scopeKey = activeGame ? [activeGame.id, activeGame.modFolderPath || "", activeGame.launchMode || ""].join("|") : "";
  const openManagerTarget = React.useCallback(payload => {
    if (!payload?.characterName) return;
    setSelectedCharacter(payload.characterName);
    setManagerTarget({ ...payload, requestId: Date.now() });
  }, []);
  const categories = useArknightsCategories(activeGame?.id === "arknights" && scopeKey, openManagerTarget, cache?.characters, setSelectedCharacter);
  React.useEffect(() => {
    const handler = event => openManagerTarget(event?.detail);
    window.addEventListener("qaqm-open-manager-target", handler);
    return () => window.removeEventListener("qaqm-open-manager-target", handler);
  }, [openManagerTarget]);
  React.useEffect(() => {
    const off = window.api.onModsChanged?.((data = {}) => {
      if (data.reason === "mod-preview-changed") return;
      setCache(current => current && { ...current, needsRefresh: true, staleCharacterName: data?.characterName || "__all__" });
    });
    return () => off?.();
  }, []);
  // A page opened anew starts on its list.
  const pageKey = selectedCharacter || categories?.storyId || categories?.resourceId || "";
  React.useEffect(() => { setDetail(false); }, [pageKey]);
  const page = !!(selectedCharacter || categories?.detail);
  const back = () => {
    if (detail) return setDetail(false);
    if (selectedCharacter) {
      setManagerTarget(null);
      return setSelectedCharacter(null);
    }
    categories?.back();
  };
  const openOnClick = event => {
    const target = event.target;
    if (actions && target instanceof Element) {
      // A pick in the menu does what it says, then the menu closes; a click elsewhere only closes it.
      if (target.closest(".page-actions")) setTimeout(() => setActions(false), 0);
      else {
        setActions(false);
        event.stopPropagation();
        return;
      }
    }
    if (!page || detail) return;
    if (!(target instanceof Element) || target.closest(STAYS) || target.closest(".mod-detail-panel")) return;
    if (target.closest(OPENS)) setDetail(true);
  };
  const chooseScale = async next => {
    const value = Math.min(SCALE_MAX, Math.max(SCALE_MIN, next));
    setScale(value);
    const result = await window.overlayApi.resizeOverlay?.(value).catch(() => null);
    if (result?.success && Number.isFinite(Number(result.scale))) setScale(Number(result.scale));
  };
  const chooseOpacity = value => {
    setOpacity(value);
    try { localStorage.setItem(OPACITY_KEY, String(value)); } catch { /* For this session only. */ }
  };
  const pin = next => {
    setPinned(next);
    window.overlayApi.togglePin?.(next);
  };
  return <ThemeProvider>
    <div className={`overlay-app${actions && !page ? " is-actions" : ""}`} style={{ "--overlay-ui-scale": scale.toFixed(2), "--overlay-app-opacity": (opacity / 100).toFixed(2) }}>
      <div className="overlay-app-panel">
        <header className="overlay-app-header">
          {page ? <button type="button" className="icon-btn" aria-label={t("common.actions.back")} title={t("common.actions.back")} onClick={back}><Icon name="arrow-left" size={16} /></button> :
            <span className="overlay-app-mark" aria-hidden="true" />}
          <div className="overlay-app-title">{t("overlay.title")}</div>
          {!page && <button type="button" className={`icon-btn${actions ? " active" : ""}`} title={t("common.actions.more")} aria-expanded={actions}
            onClick={() => setActions(open => !open)}><Icon name="more-v" size={16} /></button>}
          <button type="button" className={`icon-btn${settings ? " active" : ""}`} title={t("overlay.settings.title")} onClick={() => setSettings(open => !open)}><Icon name="gear" size={16} /></button>
          <button type="button" className={`icon-btn${pinned ? " active" : ""}`} title={t("overlay.pin.window")} aria-pressed={pinned} onClick={() => pin(!pinned)}><Icon name="pin" size={16} /></button>
          <button type="button" className="icon-btn" title={t("overlay.actions.close")} onClick={() => window.overlayApi.hideOverlay?.()}><Icon name="x" size={16} /></button>
        </header>
        {settings && <OverlaySettings scale={scale} onScale={chooseScale} opacity={opacity} onOpacity={chooseOpacity} pinned={pinned} onPin={pin} onClose={() => setSettings(false)} />}
        <GameUpdatesProvider game={activeGame}>
          <div className={`main-content overlay-app-body${page ? " is-page" : ""}${detail ? " is-detail" : ""}`} onClickCapture={openOnClick}>
            {detail && <button type="button" className="overlay-app-detail-back" onClick={() => setDetail(false)}>
              <Icon name="arrow-left" size={14} />{t("common.actions.back")}
            </button>}
            <React.Suspense fallback={<div className="app-page-loading">{t("common.status.loading")}</div>}>
              {activeGame && !page && <CharacterView
                activeGame={activeGame}
                library={libraryCategories}
                arknightsCategories={categories}
                initialCache={cache}
                onCacheChange={setCache}
                onSelectCharacter={name => { setManagerTarget(null); setSelectedCharacter(name); }}
                loaderFilter={loaderFilter}
                onOpenSettings={noop}
                pendingBatchItems={null}
                pendingBatchPreferredCharacter=""
                onPendingBatchConsumed={noop}
                pendingMoveMod={null}
                onCancelPendingMove={noop}
                onPendingMoveCompleted={noop}
                key={"characters-" + scopeKey}
              />}
              {activeGame && page && (selectedCharacter ? <ModView
                characterName={selectedCharacter}
                initialCounts={cache?.characters?.find(item => item.name === selectedCharacter)}
                arknightsStories={categories?.storyIndex}
                activeGameId={activeGame.id}
                loaderFilter={loaderFilter}
                managerTarget={managerTarget}
                devMode={false}
                onOpenPublishMod={noop}
                onRequestMoveMod={noop}
                onCharacterModsChanged={noop}
                key={"modview-" + scopeKey + "-" + selectedCharacter}
              /> : <ArknightsResourceView categories={categories} characters={cache?.characters}
                key={categories.storyId || categories.resourceId} />)}
            </React.Suspense>
          </div>
        </GameUpdatesProvider>
      </div>
    </div>
  </ThemeProvider>;
}
