import React from "react";
import ReactDOM from "react-dom";
import { t } from "../../shared/i18n/index.mjs";
import { useGameUpdates } from "../hooks/useGameUpdates.js";
import { Icon } from "./Icon.jsx";

const backends = { dx11: "DX11", dx12: "DX12", vulkan: "Vulkan over DX12", "vulkan-native": "Vulkan" };

export function GameUpdateButton({ game }) {
  const { state, check, items, partial, error, perform, working, busy, details } = useGameUpdates();
  const [open, setOpen] = React.useState(false);
  const [anchor, setAnchor] = React.useState({});
  const [failures, setFailures] = React.useState({});
  const [completed, setCompleted] = React.useState(0);
  const trigger = React.useRef(null);
  const panel = React.useRef(null);
  const count = items.length;
  const available = items.filter(item => item.source !== "client" && item.action);
  const title = count
    ? t("games.updates.availableCount", { count })
    : t(state?.checking ? "games.updates.checking" : "games.updates.check");

  React.useLayoutEffect(() => {
    if (!open) return;
    const position = () => {
      const rect = trigger.current.getBoundingClientRect();
      const width = panel.current.offsetWidth;
      setAnchor({
        top: rect.bottom + 12,
        right: Math.max(12, Math.min(window.innerWidth - rect.right, window.innerWidth - width - 12)),
      });
    };
    const dismiss = event => {
      if (event.type === "keydown") {
        if (event.key !== "Escape") return;
        trigger.current.focus();
      } else if (trigger.current.contains(event.target) || panel.current.contains(event.target)) return;
      setOpen(false);
    };
    position();
    window.addEventListener("resize", position);
    document.addEventListener("pointerdown", dismiss);
    document.addEventListener("keydown", dismiss);
    return () => {
      window.removeEventListener("resize", position);
      document.removeEventListener("pointerdown", dismiss);
      document.removeEventListener("keydown", dismiss);
    };
  }, [open]);

  function visit(item) {
    setOpen(false);
    details(item);
  }
  function recheck() {
    setCompleted(0);
    setFailures({});
    check(true);
  }
  async function update(queue) {
    setCompleted(0);
    setFailures({});
    // Launcher and MI write into the same installation. Run one at a time and
    // leave each failed item in the list while continuing the rest.
    for (const item of queue) {
      try {
        await perform(item.source, item.action, item.id);
        if (item.source !== "client") setCompleted(total => total + 1);
      } catch (failure) {
        setFailures(previous => ({ ...previous, [item.id]: failure.message }));
      }
    }
  }
  const checkLabel = t(state?.checking ? "games.updates.checking" : "settings.mi.check");
  return (
    <React.Fragment>
      <button
        ref={trigger}
        type="button"
        className={`icon-btn topbar-update-button${count ? " has-updates" : ""}`}
        aria-expanded={open}
        aria-haspopup="dialog"
        aria-label={title}
        title={title}
        disabled={!game?.id}
        onClick={() => {
          setOpen(!open);
          if (!open && state && !state.lastCheckedAt && !busy) recheck();
        }}
      >
        <Icon name="refresh" size={17} className={state?.checking ? "is-spinning" : ""} />
        {count > 0 && <span className="topbar-download-count">{count}</span>}
      </button>
      {open && ReactDOM.createPortal(
        <div ref={panel} className="qaqm-update-panel" style={anchor}
          role="dialog" aria-label={t("games.updates.panel")}>
          <div className="update-panel-head">
            <div>
              <strong>{t("games.updates.panel")}</strong>
              <span className="update-game-name">{game.name}</span>
            </div>
            <button type="button" className="btn btn-sm btn-ghost" data-action="check-updates"
              disabled={busy || !state} onClick={recheck}>
              <Icon name="refresh" size={14} className={state?.checking ? "is-spinning" : ""} />
              {checkLabel}
            </button>
            <button type="button" className="icon-btn icon-btn-sm" aria-label={t("common.actions.close")}
              onClick={() => { setOpen(false); trigger.current.focus(); }}>
              <Icon name="x" size={16} />
            </button>
          </div>
          <div className="update-panel-list">
            {items.map(item => {
              const label = [item.name, backends[item.backend], item.channel && t(`settings.mi.fork.kinds.${item.channel}`)].filter(Boolean).join(" · ");
              return (
                <div className="update-panel-item" key={item.id} data-update={item.id}>
                  <button type="button" className="update-item-detail" data-action="details"
                    aria-label={t("games.updates.details", { name: label })} onClick={() => visit(item)}>
                    <span>{label} <Icon name="chevron-right" size={13} /></span>
                    <span className="update-item-versions">
                      {item.local || "—"} <Icon name="arrow-right" size={12} /> <strong>{item.latest || "—"}</strong>
                    </span>
                  </button>
                  {item.action && (
                    <button type="button" className="btn btn-sm" data-action="update" disabled={busy}
                      onClick={() => update([item])}>
                      {working === item.id && <span className="spinner" />}
                      {t(item.source === "client" ? "games.updates.openOfficial" : "settings.mi.update")}
                    </button>
                  )}
                  {failures[item.id] && <p role="alert">{failures[item.id]}</p>}
                </div>
              );
            })}
            {!count && (
              <div className="update-panel-empty" role="status">
                {!state || state.checking ? <span className="spinner" /> : <Icon name={partial ? "alert" : "check"} size={18} />}
                {t(!state || state.checking ? "games.updates.checking" : !state.lastCheckedAt
                  ? "games.updates.states.unchecked" : "games.updates.empty")}
              </div>
            )}
            {completed > 0 && <p role="status">{t("games.updates.completed", { count: completed })}</p>}
            {!state?.checking && (partial || error || state?.storageError) && (
              <p className="update-panel-warning" role="status">
                {error || t(state?.storageError ? "games.updates.storageError" : "games.updates.partial")}
              </p>
            )}
          </div>
          <div className="update-panel-foot">
            <button type="button" className="btn btn-sm btn-ghost" onClick={() => visit()}>
              {t("settings.game.gameUpdate")} <Icon name="chevron-right" size={13} />
            </button>
            {available.length > 0 && (
              <button type="button" className="btn btn-sm btn-primary" data-action="update-all"
                disabled={busy} onClick={() => update(available)}>
                {t("games.updates.updateAll", { count: available.length })}
              </button>
            )}
          </div>
        </div>, document.body,
      )}
    </React.Fragment>
  );
}
