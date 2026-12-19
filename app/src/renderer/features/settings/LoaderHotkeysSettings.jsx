import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { usePageResult } from "../../hooks/usePageResult.js";
import {
  Button,
  Notice,
  PageHead,
  Row,
  Section,
  check,
} from "./SettingsControls.jsx";

const MODIFIER_CODES = new Set([
  "ControlLeft",
  "ControlRight",
  "AltLeft",
  "AltRight",
  "ShiftLeft",
  "ShiftRight",
  "MetaLeft",
  "MetaRight",
]);
const HINTS = { xxmi: ["reload", "wipe", "input"], eff: ["reload", "gui", "toggle_mods"] };
// What the recorder shows before saving; the saved label comes from the main process.
const keyLabel = (code) =>
  code
    .replace(/^Key|^Digit/, "")
    .replace(/^Numpad/, "Num ")
    .replace(/^Arrow/, "");
const chordLabel = (key) =>
  [key.ctrl && "Ctrl", key.alt && "Alt", key.shift && "Shift", keyLabel(key.code)]
    .filter(Boolean)
    .join(" + ");

// The in-game keys of one Mod loader of a game: "xxmi" (d3dx.ini) or "eff". Each shows its current key and can be
// recorded again from a keydown, or put back to the loader's own key.
function LoaderHotkeysSettings({ gameId, loader, name }) {
  const [data, setData] = React.useState(null);
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState("");
  const [notice, setNotice] = usePageResult();
  const [recording, setRecording] = React.useState("");
  const [draft, setDraft] = React.useState(null);
  const [showDebug, setShowDebug] = React.useState(false);
  React.useEffect(() => {
    let alive = true;
    window.api
      .gameHotkeys(gameId, loader)
      .then((result) => alive && setData(check(result)))
      .catch((e) => alive && setError(e.message));
    return () => {
      alive = false;
    };
  }, [gameId, loader]);
  async function save(id, key) {
    if (busy) return;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      setData(check(await window.api.gameSetHotkey({ gameId, loader, id, key })));
      setRecording("");
      setNotice(t(key ? "settings.hotkeys.saved" : "settings.hotkeys.restored"));
    } catch (e) {
      setError(e.message);
    } finally {
      setBusy(false);
    }
  }
  const rowTitle = (row) => row.name || t(`settings.hotkeys.rows.${row.id}`);
  const rowHint = (row) =>
    !row.active
      ? t("settings.hotkeys.huntingOnly")
      : HINTS[loader]?.includes(row.id) && t(`settings.hotkeys.hints.${loader}.${row.id}`);
  const rows = (group) =>
    (data?.rows || [])
      .filter((row) => row.group === group)
      .map((row) => (
        <React.Fragment key={row.id}>
          <Row
            title={rowTitle(row)}
            description={rowHint(row) || undefined}
            details={
              row.customized && (
                <p className="settings-footnote">
                  {t("settings.hotkeys.defaultValue", {
                    value: row.defaultValue || t("common.status.unset"),
                  })}
                </p>
              )
            }
          >
            <kbd className="kbd-key" data-hotkey={row.id}>
              {row.value || t("common.status.unset")}
            </kbd>
            <Button
              small={true}
              disabled={busy}
              aria-label={t("settings.hotkeys.changeNamed", { name: rowTitle(row) })}
              onClick={() => {
                setRecording(row.id);
                setDraft(null);
              }}
            >
              {t("settings.hotkeys.change")}
            </Button>
            {row.customized && (
              <Button
                small={true}
                ghost={true}
                disabled={busy}
                aria-label={t("settings.hotkeys.restoreNamed", { name: rowTitle(row) })}
                onClick={() => save(row.id, null)}
              >
                {t("common.actions.restoreDefault")}
              </Button>
            )}
          </Row>
          {recording === row.id && (
            <Row
              title={t("settings.hotkeys.record")}
              description={t("settings.hotkeys.recordHint")}
              path={true}
            >
              <div className="path-control">
                <input
                  autoFocus={true}
                  readOnly={true}
                  className="input settings-mono-input"
                  aria-label={t("settings.hotkeys.record")}
                  value={draft ? chordLabel(draft) : ""}
                  placeholder={t("settings.hotkeys.pressKey")}
                  onKeyDown={(event) => {
                    if (event.key === "Tab") return;
                    event.preventDefault();
                    event.stopPropagation();
                    if (event.code === "Escape") return setRecording("");
                    if (MODIFIER_CODES.has(event.code)) return;
                    setDraft({
                      code: event.code,
                      ctrl: event.ctrlKey,
                      alt: event.altKey,
                      shift: event.shiftKey,
                    });
                  }}
                />
                <Button onClick={() => setRecording("")}>
                  {t("common.actions.cancel")}
                </Button>
                <Button
                  primary={true}
                  disabled={busy || !draft}
                  onClick={() => save(row.id, draft)}
                >
                  {t("common.actions.save")}
                </Button>
              </div>
            </Row>
          )}
        </React.Fragment>
      ));
  const debugCount = (data?.rows || []).filter((row) => row.group === "debug").length;
  return (
    <React.Fragment>
      <PageHead
        title={t("settings.hotkeys.title", { name })}
        description={t("settings.hotkeys.description")}
      />
      {data && !data.available && (
        <Notice kind="warning" role="status">
          {t(loader === "eff" ? "settings.hotkeys.effMissing" : "settings.hotkeys.xxmiMissing")}
        </Notice>
      )}
      {data?.available && (
        <Section
          id={`${loader}-hotkeys`}
          description={
            loader === "eff"
              ? t("settings.hotkeys.effFootnote", { path: data.file })
              : t("settings.hotkeys.xxmiFootnote", { path: data.overrides })
          }
        >
          {rows("common")}
          {notice && (
            <Notice kind="success" role="status">
              {notice}
            </Notice>
          )}
          {error && (
            <Notice kind="danger" role="alert">
              {error}
            </Notice>
          )}
        </Section>
      )}
      {!data && error && (
        <Notice kind="danger" role="alert">
          {error}
        </Notice>
      )}
      {debugCount > 0 && (
        <Section
          id={`${loader}-hotkeys-debug`}
          title={t("settings.hotkeys.debug")}
          description={!data.hunting ? t("settings.hotkeys.huntingOff") : undefined}
          plain={!showDebug}
          actions={
            <Button small={true} ghost={true} onClick={() => setShowDebug((v) => !v)}>
              {t(showDebug ? "settings.hotkeys.hideDebug" : "settings.hotkeys.showDebug", {
                count: debugCount,
              })}
            </Button>
          }
        >
          {showDebug && rows("debug")}
        </Section>
      )}
    </React.Fragment>
  );
}

export { LoaderHotkeysSettings };
