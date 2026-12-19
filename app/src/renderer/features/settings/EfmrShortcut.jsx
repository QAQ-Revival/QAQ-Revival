import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { allowsCtrl, legacyChoices, shortcutDefaults, shortcutFromEvent, shortcutTaken } from "../../../shared/efmr-shortcuts.mjs";
import { PageShown } from "../../hooks/usePageResult.js";
import { Button, Choices } from "./SettingsControls.jsx";

const text = (key, values) => t("settings.efmrKeys." + key, values);
const labels = {
  prior: "Page Up", next: "Page Down", subtract: "Num -", add: "Num +", multiply: "Num *", divide: "Num /", decimal: "Num .",
  numpad_enter: "Num Enter", home: "Home", end: "End", insert: "Insert", delete: "Delete",
  up: "↑", down: "↓", left: "←", right: "→", ctrl: "Ctrl",
};
export const shortcutLabel = value => value === "off" ? text("off")
  : value.split(" ").map(key => labels[key] || (/^numpad\d$/.test(key) ? "Num " + key.slice(6) : key.toUpperCase())).join(" + ");

// Keep the quick choices of the older releases. Only .260 and later can record another key.
export function EfmrShortcut({ field, label, value, settings, extended, disabled, onChange, hotkey }) {
  const [recording, setRecording] = React.useState(false);
  const [draft, setDraft] = React.useState("");
  const [invalid, setInvalid] = React.useState(false);
  const shown = React.useContext(PageShown);
  React.useEffect(() => {
    if (!shown) setRecording(false);
    if (!recording) return;
    const cancel = () => setRecording(false);
    window.addEventListener("blur", cancel);
    return () => window.removeEventListener("blur", cancel);
  }, [shown, recording]);

  const taken = key => shortcutTaken(settings, field, key);
  const save = key => {
    setRecording(false);
    if (key !== value) onChange(key);
  };
  const record = event => {
    if (event.code === "Tab") return;
    event.preventDefault();
    event.stopPropagation();
    if (event.repeat) return;
    if (event.code === "Escape") return setRecording(false);
    const key = shortcutFromEvent(field, event);
    setDraft(key || "");
    setInvalid(!key && !(allowsCtrl(field) && event.code.startsWith("Control")));
  };
  const choices = legacyChoices[field];
  const standard = shortcutDefaults[field];
  const conflict = draft && taken(draft);
  const hint = invalid ? "invalidShortcut" : conflict ? "taken" : allowsCtrl(field) ? "captureRecord" : "shortcutRecord";
  if (recording) return (
    <>
      <input autoFocus readOnly className="input settings-mono-input" aria-label={text("changeNamed", { name: label })}
        value={draft ? shortcutLabel(draft) : ""} placeholder={text("pressKey")} onKeyDown={record} />
      <Button small onClick={() => setRecording(false)}>{t("common.actions.cancel")}</Button>
      {field !== "reload_key" && <Button small disabled={disabled} onClick={() => save("off")}>{text("unbind")}</Button>}
      <Button small primary data-shortcut-action="save" disabled={disabled || !draft || !!conflict} onClick={() => save(draft)}>{t("common.actions.save")}</Button>
      <span className={invalid || conflict ? "settings-warning-text" : "settings-footnote"} role="status">{text(hint)}</span>
    </>
  );
  return (
    <>
      {choices ? (
        <Choices label={label} value={value} disabled={disabled}
          options={(choices.includes(value) ? choices : [...choices, value]).map(key => ({
            value: key, label: shortcutLabel(key), disabled: taken(key),
          }))} onChange={save} />
      ) : <kbd className="kbd-key" data-hotkey={hotkey}>{shortcutLabel(value)}</kbd>}
      {extended && (
        <Button small data-shortcut-action="change" disabled={disabled} aria-label={text("changeNamed", { name: label })}
          onClick={() => { setDraft(""); setInvalid(false); setRecording(true); }}>{text("change")}</Button>
      )}
      {extended && !choices && value !== standard && (
        <Button small ghost data-shortcut-action="restore" disabled={disabled || taken(standard)} aria-label={text("restoreNamed", { name: label })}
          onClick={() => save(standard)}>{t("common.actions.restoreDefault")}</Button>
      )}
    </>
  );
}
