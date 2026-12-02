import { t } from "../../shared/i18n/index.mjs";
import React from "react";
import { GameSelector } from "./GameSelector.jsx";
import { DownloadManagerButton } from "./DownloadManagerButton.jsx";
import { LaunchControls } from "./LaunchControls.jsx";
import { WindowControls } from "./WindowControls.jsx";
import { Icon } from "./Icon.jsx";
import { useSortableOrder } from "../hooks/useSortableOrder.js";
import { useGameUpdates } from "../hooks/useGameUpdates.js";
import { openSettings } from "../features/settings/settingsPreferences.js";

const TopBar = React.memo(function TopBar({
  activeTab,
  setActiveTab,
  activeGame,
  games,
  onGameSwitch,
  onHome,
}) {
  const updates = useGameUpdates(activeGame?.id);
  const updateLabel =
    updates.count > 0
      ? t("games.updates.availableCount", { count: updates.count })
      : t(updates.state?.checking ? "games.updates.checking" : "games.updates.check");
  const menuItems = [
    {
      id: "characters",
      label: t("navigation.charactersOverview"),
      icon: "users",
    },
    {
      id: "modmarket",
      label: t("navigation.modDownloads"),
      icon: "store",
    },
    {
      id: "presets",
      label: t("navigation.presetSettings"),
      icon: "layers",
    },
    ...(activeGame?.id === "wuthering-waves"
      ? [{ id: "gacha", label: t("gacha.title"), icon: "sparkles" }]
      : []),
  ];
  const sorting = useSortableOrder(menuItems, "qaqm.navigationOrder", true, void 0, "x");
  const gameSettingsActive = activeTab === "game-settings";
  return (
    <header className="app-topbar">
      <div className="window-drag-region" aria-hidden={true} />
      <button
        type="button"
        className="logo"
        onClick={onHome}
        title={t("navigation.charactersOverview")}
      >
        {"Q"}
        <span className="logo-mouth">{"A"}</span>
        {"QR"}
      </button>
      <GameSelector
        games={games}
        activeGame={activeGame}
        onSwitch={async () => {
          await onGameSwitch();
          if (!["settings", "game-settings", "modmarket"].includes(activeTab))
            setActiveTab("characters");
        }}
      />
      {activeGame?.id && (
        <button
          type="button"
          className={`icon-btn topbar-game-settings ${gameSettingsActive ? "is-active" : ""}`}
          aria-label={t("games.settingsLabel", { name: activeGame.name })}
          aria-current={gameSettingsActive ? "page" : void 0}
          title={t("games.settingsLabel", { name: activeGame.name })}
          onClick={() => setActiveTab("game-settings")}
        >
          <Icon name="sliders" size={16} />
        </button>
      )}
      <span className="topbar-divider" aria-hidden={true} />
      <nav className="nav-menu" aria-label={t("navigation.mainNavigation")}>
        {sorting.items.map((item) => (
          <button
            {...sorting.itemProps(item.id)}
            type="button"
            className={`nav-item ${activeTab === item.id ? "active" : ""}`}
            aria-label={item.label}
            aria-current={activeTab === item.id ? "page" : void 0}
            onClick={() => setActiveTab(item.id)}
            title={t("navigation.tabSortHint", { label: item.label })}
            key={item.id}
          >
            <Icon name={item.icon} className="nav-icon" />
            <span className="nav-label">{item.label}</span>
          </button>
        ))}
      </nav>
      <div className="sort-announcement sr-only" role="status">
        {sorting.announcement}
      </div>
      {sorting.error && (
        <div className="topbar-error" role="alert">
          {sorting.error}
        </div>
      )}
      <div className="topbar-actions">
        <DownloadManagerButton />
        <button
          type="button"
          className={`icon-btn topbar-update-button${updates.count > 0 ? " has-updates" : ""}`}
          aria-label={updateLabel}
          title={updateLabel}
          disabled={!activeGame?.id || updates.state?.checking}
          onClick={() => {
            if (updates.count > 0) {
              openSettings({
                section: updates.clientCount ? "game-updates" : "loader-components",
              });
            } else {
              updates.check(true);
              openSettings({ section: "game-updates" });
            }
          }}
        >
          <Icon
            name="refresh"
            size={17}
            className={updates.state?.checking ? "is-spinning" : ""}
          />
          {updates.count > 0 && (
            <span className="topbar-download-count">{updates.count}</span>
          )}
        </button>
        <button
          type="button"
          className={`icon-btn topbar-settings ${activeTab === "settings" ? "is-active" : ""}`}
          aria-label={t("navigation.systemSettings")}
          aria-current={activeTab === "settings" ? "page" : void 0}
          title={t("navigation.systemSettings")}
          onClick={() => setActiveTab("settings")}
        >
          <Icon name="gear" size={18} />
        </button>
        <LaunchControls activeGame={activeGame} />
      </div>
      <WindowControls />
    </header>
  );
});
export { TopBar };
