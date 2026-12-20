import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { horizontalStrip } from "../../lib/horizontalStrip.js";
import PawchiveView from "./PawchiveView.jsx";
import ModSiteView from "./ModSiteView.jsx";
function getSources() {
  return [
    ["kemono", "Kemono"],
    ["pawchive", "Pawchive"],
    ["gamebanana", t("downloads.sources.gamebanana")],
  ];
}
function rememberedSource() {
  try {
    const saved = localStorage.getItem("qaqm.downloadSource");
    if (getSources().some(([id]) => id === saved)) return saved;
  } catch {
    /* Storage is optional. */
  }
  return "kemono";
}
function SourceTabs({ value, onChange }) {
  const sources = getSources();
  function navigate(event) {
    const index = sources.findIndex(([id]) => id === value);
    const target = {
      ArrowRight: (index + 1) % sources.length,
      ArrowLeft: (index - 1 + sources.length) % sources.length,
      Home: 0,
      End: sources.length - 1,
    }[event.key];
    if (target === void 0) return;
    event.preventDefault();
    onChange(sources[target][0]);
  }
  return (
    <div
      className="segmented source-tabs"
      ref={horizontalStrip}
      role="tablist"
      aria-label={t("downloads.sources.title")}
      onKeyDown={navigate}
    >
      {sources.map(([id, label]) => (
        <button
          key={id}
          type="button"
          role="tab"
          className={`mod-download-source-option ${value === id ? "active" : ""}`}
          aria-selected={value === id}
          tabIndex={value === id ? 0 : -1}
          data-source={id}
          onClick={() => onChange(id)}
        >
          <strong className="mod-download-source-name">{label}</strong>
        </button>
      ))}
    </div>
  );
}
function ModDownloadView({
  isActive = true,
  onQaqmActiveChange,
  activeGameId,
  games,
}) {
  const loaders =
    games?.find((game) => game.id === activeGameId)?.modLoaders || [];
  const [source, setSource] = React.useState(rememberedSource);
  const [visited, setVisited] = React.useState(() => new Set([source]));
  const current = source;
  const restoreTabFocus = React.useRef(false);
  React.useEffect(() => {
    onQaqmActiveChange?.(false);
    return () => onQaqmActiveChange?.(false);
  }, [onQaqmActiveChange]);
  function selectSource(value) {
    setSource(value);
    setVisited((items) => new Set([...items, value]));
    try {
      localStorage.setItem("qaqm.downloadSource", value);
    } catch {
      /* Keep the session selection. */
    }
  }
  function chooseSource(value) {
    restoreTabFocus.current = true;
    selectSource(value);
  }
  // Each provider renders the switcher into its own header, so focus has to follow the switch.
  React.useLayoutEffect(() => {
    if (!restoreTabFocus.current) return;
    restoreTabFocus.current = false;
    document
      .querySelector(`.mod-download-source-option[data-source="${current}"]`)
      ?.focus({ preventScroll: true });
  }, [current]);
  const tabs = <SourceTabs value={current} onChange={chooseSource} />;
  return (
    <section
      className="mod-download-view"
      aria-label={t("navigation.modDownloads")}
    >
      <h1 className="sr-only">{t("navigation.modDownloads")}</h1>
      {getSources()
        .filter(([id]) => visited.has(id) || id === current)
        .map(([id]) => (
          <div
            key={id}
            className="mod-download-provider"
            hidden={current !== id}
            data-source={id}
          >
            {["kemono", "pawchive"].includes(id) ? (
              <PawchiveView
                source={id}
                isActive={isActive && current === id}
                sourceTabs={current === id ? tabs : null}
              />
            ) : (
              <ModSiteView
                key={`${id}:${activeGameId}`}
                source={id}
                gameId={activeGameId}
                loaders={loaders}
                isActive={isActive && current === id}
                sourceTabs={current === id ? tabs : null}
              />
            )}
          </div>
        ))}
    </section>
  );
}
export { ModDownloadView as default };
