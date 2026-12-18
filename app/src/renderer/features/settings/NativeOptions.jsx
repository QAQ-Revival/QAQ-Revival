import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Choices, Switch } from "./SettingsControls.jsx";

const text = key => t("settings.efmiVulkan.options." + key);
const fields = ["menu", "glow", "rain", "translucency", "proportions", "no_fade", "radial_blur", "lod0"];

export function NativeOptions({ settings, disabled, run }) {
  if (settings.readOnly) {
    return <p className="settings-warning-text" role="status">{t("backend.efmiVulkan.optionsProtected")}</p>;
  }
  function save(field, value) {
    if (value !== settings[field]) {
      run(() => window.api.efmiVulkanSetOption({ field, value }), text("saved"));
    }
  }
  const keys = ["off", "f6", "f7", "f8", "f9"].map(value => ({
    value, label: value === "off" ? text("off") : value.toUpperCase(),
  }));
  return (
    <section className="efmi-native-options" aria-label={text("title")}>
      <div className="effects">
        {fields.filter(field => settings[field] !== undefined).map(field => (
          <label key={field}>
            {text(field)}
            <Switch data-native-option={field} label={text(field)} checked={settings[field] === "on"}
              disabled={disabled} onChange={on => save(field, on ? "on" : "off")} />
          </label>
        ))}
      </div>
      {settings.proportions !== undefined && <p>{text("proportionHint")}</p>}
      {settings.no_fade !== undefined && <p>{text("noFadeHint")}</p>}
      {settings.radial_blur !== undefined && <p>{text("radialBlurHint")}</p>}
      {settings.lod0 !== undefined && <p>{text("lod0Hint")}</p>}
      <div className="hud-key" data-native-option="hud_key">
        <span>{text("hudKey")}</span>
        <Choices label={text("hudKey")} value={settings.hud_key} options={keys}
          disabled={disabled} onChange={value => save("hud_key", value)} />
      </div>
      <p>{text("hint")}</p>
    </section>
  );
}
