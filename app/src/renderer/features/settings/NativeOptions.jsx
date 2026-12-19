import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Choices, Notice, Range, Row, Section, Switch } from "./SettingsControls.jsx";

const text = key => t("settings.efmr.options." + key);
// A runtime only lists the switches it reads, so a group can come out shorter or empty.
const groups = {
  mod: ["menu", "menu_only", "proportions", "lod0", "no_fade", "block_log_upload"],
  material: ["glow", "rain", "translucency", "texture_max_size"],
  screen: ["radial_blur", "hud_key", "mods_key"],
  outline: ["outline", "outline_key", "outline_color", "outline_width"],
  weather: ["squad_wet", "squad_rain", "squad_snow"],
};
// Groups with a note under their title.
const summaries = { weather: "weatherSummary" };
// Strengths that are either left to the game (`off`) or set from 0 to 1; 0 keeps the squad dry.
const strengths = ["squad_wet", "squad_rain", "squad_snow"];
// The strength offered when one is first set.
const STRENGTH = "1";
// Rows shown only while the option they belong to is on.
const under = { outline_key: "outline", outline_color: "outline", outline_width: "outline" };
// Options picked from a list rather than switched on and off.
const lists = {
  hud_key: ["off", "f6", "f7", "f8", "f9"],
  mods_key: ["off", "f6", "f7", "f8", "f9", "f11"],
  texture_max_size: ["off", "1024", "2048", "4096"],
  outline_key: ["off", "f6", "f7", "f8", "f9"],
};
// The shortcuts cannot share a key.
const shortcuts = ["hud_key", "mods_key", "outline_key"];

// A colour picker beside its hexadecimal value, as the accent colour on the appearance page. Saved when the picker
// closes or the text is confirmed, not on every step of a drag.
function ColorControl({ label, value, disabled, onChange }) {
  const shown = "#" + value.toLowerCase();
  const [draft, setDraft] = React.useState(value);
  const picker = React.useRef(null);
  React.useEffect(() => setDraft(value), [value]);
  React.useEffect(() => {
    const input = picker.current;
    const changed = () => onChange(input.value.slice(1).toUpperCase());
    input.addEventListener("change", changed);
    return () => input.removeEventListener("change", changed);
  }, [onChange]);
  const valid = /^#?[0-9a-fA-F]{6}$/.test(draft);
  const commit = () => valid && onChange(draft.replace(/^#/, "").toUpperCase());
  return (
    <span className="accent-control">
      <input ref={picker} type="color" className="accent-swatch" aria-label={label} defaultValue={shown} key={shown} disabled={disabled} />
      <input type="text" className="input settings-mono-input accent-hex" spellCheck={false} autoComplete="off" maxLength={7}
        aria-label={text("outlineColorHex")} aria-invalid={!valid} title={valid ? undefined : text("outlineColorInvalid")}
        value={draft} disabled={disabled}
        onChange={(event) => setDraft(event.target.value.trim())}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") commit();
          if (event.key === "Escape") setDraft(value);
        }} />
    </span>
  );
}

// `camera` is the free camera's settings, whose switch and hold keys give way to the outline key.
export function NativeOptions({ settings, camera, disabled, run }) {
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
  const control = field => lists[field] ? (
    <span data-native-option={field}>
      <Choices label={text(field)} value={settings[field]} disabled={disabled}
        options={lists[field].map(value => ({
          value,
          label: value === "off" ? text(field === "texture_max_size" ? "unlimited" : "off") : value.toUpperCase(),
          disabled: value !== "off" && shortcuts.some(other => other !== field && settings[other] === value),
        }))}
        onChange={value => save(field, value)} />
    </span>
  ) : strengths.includes(field) ? (
    <span data-native-option={field}>
      <Choices label={text(field)} value={settings[field] === "off" ? "off" : "custom"} disabled={disabled}
        options={[{ value: "off", label: text("strengthGame") }, { value: "custom", label: text("strengthCustom") }]}
        onChange={value => value !== (settings[field] === "off" ? "off" : "custom") && save(field, value === "off" ? "off" : STRENGTH)} />
      {settings[field] !== "off" && (
        <Range label={text(field)} value={Number(settings[field])} min={0} max={1} step={0.05} suffix="" disabled={disabled}
          onChange={value => save(field, String(value))} />
      )}
    </span>
  ) : field === "outline_color" ? (
    <span data-native-option={field}>
      <ColorControl label={text(field)} value={settings[field]} disabled={disabled} onChange={value => save(field, value)} />
    </span>
  ) : field === "outline_width" ? (
    <span data-native-option={field}>
      <Range label={text(field)} value={Number(settings[field])} min={0.01} max={1} step={0.01} suffix="" disabled={disabled}
        onChange={value => save(field, String(value))} />
    </span>
  ) : (
    <Switch data-native-option={field} label={text(field)} checked={settings[field] === "on"}
      disabled={disabled} onChange={on => save(field, on ? "on" : "off")} />
  );
  return Object.entries(groups).map(([group, fields]) => {
    const shown = fields.filter(field => settings[field] !== undefined && (!under[field] || settings[under[field]] === "on"));
    // While the outline is on, the free camera gives up a switch or hold key that the outline key also uses.
    const outlineKey = settings.outline === "on" && settings.outline_key !== "off" ? settings.outline_key : null;
    const yielded = outlineKey && camera?.exists && camera.enabled === "on" ? ["toggle", "hold"].find(action => camera[action] === outlineKey) : null;
    return shown.length > 0 && (
      <Section key={group} id={`efmr-native-${group}`} title={text("groups." + group)}
        description={summaries[group] && text(summaries[group])}>
        {shown.map(field => (
          <React.Fragment key={field}>
            <Row title={text(field)} description={text("hints." + field)}>
              {control(field)}
            </Row>
            {field === "outline_key" && yielded && (
              <Notice kind="warning" role="status">
                {t("settings.efmr.options.outlineCameraKey", { name: t("settings.efmr.camera." + yielded), key: outlineKey.toUpperCase() })}
              </Notice>
            )}
          </React.Fragment>
        ))}
      </Section>
    );
  });
}
