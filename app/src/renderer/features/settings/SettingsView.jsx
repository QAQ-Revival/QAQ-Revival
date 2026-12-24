import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { GameTile } from "../../components/GameSelector.jsx";
import { useGameUpdates } from "../../hooks/useGameUpdates.js";
import { GameSettingsPanel } from "./GameSettingsPanel.jsx";
import { GeneralSettings } from "./SystemSettings.jsx";
import { LoaderCapabilities } from "./LoaderCapabilities.jsx";
import OperationLogs from "./OperationLogs.jsx";
import { NavModule } from "./SettingsNav.jsx";
import { getGameModules, resolveGamePage } from "./gamePages.js";
import { getGeneralModules } from "./generalPages.js";
import {
  CATEGORY_KEY,
  GAME_PAGE_KEY,
  remembered,
  remember,
} from "./settingsPreferences.js";

// Whether a loader's module is in use. A loader the game does not list is not installed; a game with a single loader has
// nothing to tell apart.
function loaderState(game, module) {
  if (!module.loader) return undefined;
  const loader = game.modLoaders?.find((item) => item.id === module.loader);
  return loader ? (loader.enabled ? "enabled" : "disabled") : "missing";
}

// One settings surface: the current game's pages and the general ones share a navigation.
// `scope` comes from the tab that opened it and decides which group is showing.
function SettingsView({ scope, activeGame, games = [], allGames = [] }) {
  const gameId = activeGame?.id;
  const isGame = scope === "game";
  const generalModules = getGeneralModules();
  const categories = generalModules.flatMap((module) => module.pages);
  const updates = useGameUpdates();
  const modules = gameId ? getGameModules(gameId) : [];
  const pages = modules.flatMap((module) => module.pages);
  const [categoryId, setCategoryId] = React.useState(() =>
    remembered(CATEGORY_KEY, "general"),
  );
  const [pageId, setPageId] = React.useState(() =>
    remembered(GAME_PAGE_KEY, "game-paths"),
  );
  // What a link asked the page to show; a new object each time, so the same request works twice.
  const [focus, setFocus] = React.useState(null);
  const [toast, setToast] = React.useState(null);
  const [generalBusy, setGeneralBusy] = React.useState(false);
  const pane = React.useRef(null);
  // Each group loads the first time it is shown and then stays, so switching groups keeps its state.
  const opened = React.useRef({});
  opened.current[isGame ? "game" : "general"] = true;
  const category =
    categories.find((item) => item.id === categoryId) || categories[0];
  const page =
    pages.find((item) => item.id === resolveGamePage(pageId)) || pages[0];
  const notify = React.useCallback(
    (type, message) => setToast({ type, message }),
    [],
  );
  React.useEffect(() => {
    if (!toast) return;
    const timer = setTimeout(() => setToast(null), 6000);
    return () => clearTimeout(timer);
  }, [toast]);
  React.useEffect(() => {
    const handle = (event) => {
      const { category: nextCategory, section, focus: part } = event.detail || {};
      if (nextCategory) setCategoryId(nextCategory);
      if (section) setPageId(section);
      if (part) setFocus({ part });
    };
    window.addEventListener("qaqm:settings-section", handle);
    return () => window.removeEventListener("qaqm:settings-section", handle);
  }, []);
  const current = isGame ? `game:${gameId}:${page?.id}` : `general:${category.id}`;
  React.useEffect(() => {
    pane.current?.scrollTo(0, 0);
  }, [current]);
  function open(tab) {
    if ((tab === "game-settings") === isGame) return;
    window.dispatchEvent(new CustomEvent("qaqm-navigate", { detail: { tab } }));
  }
  function choosePage(id) {
    setPageId(id);
    remember(GAME_PAGE_KEY, id);
    open("game-settings");
  }
  function chooseCategory(id) {
    setCategoryId(id);
    remember(CATEGORY_KEY, id);
    open("settings");
  }
  return (
    <div
      className={`settings-view${isGame ? " game-settings-view" : ""}`}
      data-game-id={isGame ? gameId : undefined}
    >
      <aside className="settings-nav">
        {gameId && (
          <nav
            className="settings-nav-group"
            aria-label={t("settings.game.categoryNavigation")}
          >
            <div className="settings-nav-head" title={activeGame.name}>
              <GameTile game={activeGame} />
              <span>{activeGame.name}</span>
            </div>
            {modules.map((module) => (
              <NavModule
                key={`${gameId}:${module.id}`}
                module={module}
                state={loaderState(activeGame, module)}
                attribute="data-section"
                current={isGame ? page.id : null}
                counts={updates.counts}
                onChoose={choosePage}
              />
            ))}
          </nav>
        )}
        <nav
          className="settings-nav-group"
          aria-label={t("settings.about.categoryNavigation")}
        >
          {generalModules.map((module) => (
            <NavModule
              key={module.id}
              module={module}
              attribute="data-category"
              current={isGame ? null : category.id}
              disabled={generalBusy}
              onChoose={chooseCategory}
            />
          ))}
        </nav>
      </aside>
      <div className="system-settings-pane" ref={pane}>
        {opened.current.game && (
          <div className="settings-content" hidden={!isGame}>
            {gameId ? (
              <GameSettingsPanel
                key={gameId}
                gameId={gameId}
                initialGame={activeGame}
                page={page.id}
                focus={focus}
                active={isGame}
                updates={updates}
                notify={notify}
              />
            ) : (
              <div className="settings-state">{t("settings.game.chooseFirst")}</div>
            )}
          </div>
        )}
        {opened.current.general && (
          <div className={category.id === "logs" ? "settings-content settings-logs" : "settings-content"} hidden={isGame}>
            {category.id === "logs" ? (
              !isGame && <OperationLogs notify={notify} />
            ) : category.id === "capabilities" ? (
              !isGame && <LoaderCapabilities key={gameId} activeGameId={gameId} />
            ) : (
              <GeneralSettings
                category={category}
                active={!isGame}
                games={games}
                allGames={allGames}
                notify={notify}
                onBusyChange={setGeneralBusy}
              />
            )}
          </div>
        )}
      </div>
      {toast && (
        <div
          className={`toast toast-${toast.type}`}
          role={toast.type === "error" ? "alert" : "status"}
        >
          {toast.message}
        </div>
      )}
    </div>
  );
}
export { SettingsView as default };
