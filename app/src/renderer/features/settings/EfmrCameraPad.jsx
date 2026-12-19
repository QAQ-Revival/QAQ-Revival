import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { isStick, padButtons, padChange, padDefaults, padSticks } from "../../../shared/efmr-camera-pad.mjs";
import { Button, Choices, Row } from "./SettingsControls.jsx";

const text = (name, values) => t("settings.efmrKeys.pad." + name, values);
const title = field => t("settings.efmrKeys.camera." + field);
const arrows = { left: "←", right: "→", up: "↑", down: "↓" };
const button = value => arrows[value] ? "D-Pad " + arrows[value] : ({ l3: "LS", r3: "RS" }[value] || value.toUpperCase());
export function padLabel(field, value) {
  if (value === "off") return t("settings.efmrKeys.off");
  if (value === "on") return t("common.status.enabled");
  if (isStick(field)) return text(value);
  return value.split("+").map(button).join(" + ");
}

export function CameraPadReset({ settings, disabled, save }) {
  if (!Object.keys(padDefaults).some(field => settings[field] !== padDefaults[field])) return null;
  return (
    <Button small ghost data-pad-reset="" disabled={disabled} onClick={() => save({ ...padDefaults })}>
      {text("reset")}
    </Button>
  );
}

// Keep the existing owner usable by swapping its key with the old one in the same save.
export function CameraPadControl({ field, settings, disabled, save }) {
  const current = settings[field];
  const change = value => {
    if (current !== value) save(padChange(settings, field, value));
  };
  const chord = field === "pad_chord";
  const parts = current.split("+");
  const select = (value, index) => {
    const label = chord ? text("part", { index: index + 1 }) : title(field);
    return (
      <select className="select settings-compact-select" aria-label={label} value={value}
        disabled={disabled} data-pad-index={index}
        onChange={event => change(parts.map((part, i) => i === index ? event.target.value : part).join("+"))}>
        {!chord && <option value="off">{padLabel(field, "off")}</option>}
        {padButtons.map(key => {
          const owner = !chord && Object.keys(padChange(settings, field, key)).find(name => name !== field);
          return (
            <option key={key} value={key} disabled={chord && key === parts[1 - index]}>
              {owner ? text("swap", { key: button(key), action: title(owner) }) : button(key)}
            </option>
          );
        })}
      </select>
    );
  };
  return (
    <span data-camera-pad={field} style={{ display: "contents" }}>
      {isStick(field) ? (
        <Choices label={title(field)} value={current} disabled={disabled} onChange={change}
          options={["off", ...padSticks].map(value => ({ value, label: padLabel(field, value) }))} />
      ) : chord ? <>{select(parts[0], 0)} + {select(parts[1], 1)}</> : select(current, 0)}
      {current !== padDefaults[field] && (
        <Button small ghost disabled={disabled} aria-label={t("settings.efmrKeys.restoreNamed", { name: title(field) })}
          onClick={() => change(padDefaults[field])}>{t("common.actions.restoreDefault")}</Button>
      )}
    </span>
  );
}

export function CameraPadSettings({ settings, disabled, save }) {
  return (
    <details className="settings-disclosure" data-camera-pad-settings="">
      <summary>{text("title")}</summary>
      <p className="settings-footnote">{text("hint")}</p>
      <CameraPadReset settings={settings} disabled={disabled} save={save} />
      {Object.keys(padDefaults).map(field => (
        <Row key={field} title={title(field)} description={field === "pad_chord" ? text("chord") : undefined}>
          <CameraPadControl field={field} settings={settings} disabled={disabled} save={save} />
        </Row>
      ))}
    </details>
  );
}
