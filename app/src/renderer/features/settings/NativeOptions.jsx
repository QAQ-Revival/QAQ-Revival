import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { shortcutDefaults } from "../../../shared/efmr-shortcuts.mjs";
import { EfmrShortcut, shortcutLabel } from "./EfmrShortcut.jsx";
import { Choices, Notice, Range, Row, Section, Switch } from "./SettingsControls.jsx";

const text = key => t("settings.efmr.options." + key);
// A runtime only lists the switches it reads, so a group can come out shorter or empty.
const groups = {
  mod: ["menu", "menu_only", "proportions", "lod0", "no_fade", "block_log_upload"],
  material: ["glow", "rain", "translucency", "texture_max_size"],
  screen: ["radial_blur", "hud_key", "mods_key"],
  shortcuts: ["reload_key", "capture_key", "skip_key"],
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
const lists = { texture_max_size: ["off", "1024", "2048", "4096"] };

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

// The camera's switch and hold keys yield to these shortcuts, including the outline only while enabled.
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
  function cameraWarning(field) {
    if (!["hud_key", "mods_key", "outline_key", "reload_key"].includes(field) || settings[field] === "off" ||
        !camera?.exists || camera.enabled !== "on") return null;
    const action = ["toggle", "hold"].find(name => camera[name] === settings[field]);
    return action && (
      <Notice kind="warning" role="status">
        {t("settings.efmr.options.cameraKey", { name: t("settings.efmr.camera." + action), key: shortcutLabel(settings[field]) })}
      </Notice>
    );
  }
  const control = field => Object.hasOwn(shortcutDefaults, field) ? (
    <span data-native-option={field} style={{ display: "contents" }}>
      <EfmrShortcut field={field} label={text(field)} value={settings[field]} settings={settings}
        extended={settings.reload_key !== undefined} disabled={disabled} onChange={value => save(field, value)} />
    </span>
  ) : lists[field] ? (
    <span data-native-option={field}>
      <Choices label={text(field)} value={settings[field]} disabled={disabled}
        options={lists[field].map(value => ({
          value,
          label: value === "off" ? text("unlimited") : value,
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
    return shown.length > 0 && (
      <Section key={group} id={`efmr-native-${group}`} title={text("groups." + group)}
        description={summaries[group] && text(summaries[group])}>
        {shown.map(field => (
          <React.Fragment key={field}>
            <Row title={text(field)} description={text("hints." + field)}>
              {control(field)}
            </Row>
            {cameraWarning(field)}
          </React.Fragment>
        ))}
      </Section>
    );
  });
}
