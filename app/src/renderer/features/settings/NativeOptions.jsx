import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Choices, Notice, Row, Section, Switch } from "./SettingsControls.jsx";

const text = key => t("settings.efmr.options." + key);
// A runtime only lists the switches it reads, so a group can come out shorter or empty.
const groups = {
  mod: ["menu", "proportions", "lod0", "no_fade", "block_log_upload"],
  material: ["glow", "rain", "translucency"],
  screen: ["radial_blur", "hud_key"],
};
const keys = ["off", "f6", "f7", "f8", "f9"];

export function NativeOptions({ settings, disabled, run }) {
  if (settings.readOnly) {
    return (
      <Section id="efmr-native-options" plain>
        <Notice kind="warning" role="status">{t("backend.efmr.optionsProtected")}</Notice>
      </Section>
    );
  }
  function save(field, value) {
    if (value !== settings[field]) {
      run(() => window.api.efmrSetOption({ field, value }), text("saved"));
    }
  }
  const control = field => field === "hud_key" ? (
    <span data-native-option={field}>
      <Choices label={text(field)} value={settings[field]} disabled={disabled}
        options={keys.map(value => ({ value, label: value === "off" ? text("off") : value.toUpperCase() }))}
        onChange={value => save(field, value)} />
    </span>
  ) : (
    <Switch data-native-option={field} label={text(field)} checked={settings[field] === "on"}
      disabled={disabled} onChange={on => save(field, on ? "on" : "off")} />
  );
  return Object.entries(groups).map(([group, fields]) => {
    const shown = fields.filter(field => settings[field] !== undefined);
    return shown.length > 0 && (
      <Section key={group} id={`efmr-native-${group}`} title={text("groups." + group)}>
        {shown.map(field => (
          <Row key={field} title={text(field)} description={text("hints." + field)}>
            {control(field)}
          </Row>
        ))}
      </Section>
    );
  });
}
