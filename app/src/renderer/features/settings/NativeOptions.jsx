import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { shortcutDefaults } from "../../../shared/efmr-shortcuts.mjs";
import { snowState, snowValues, waterState, waterValues } from "../../../shared/efmr-weather.mjs";
import { EfmrShortcut, shortcutLabel } from "./EfmrShortcut.jsx";
import { Choices, Notice, Range, Row, Section, Switch } from "./SettingsControls.jsx";

const text = (key, values) => t("settings.efmr.options." + key, values);
// A runtime only lists the switches it reads, so a group can come out shorter or empty.
const groups = {
  mod: ["menu", "menu_only", "proportions", "lod0", "no_fade", "block_log_upload"],
  material: ["glow", "rain", "translucency", "texture_max_size"],
  screen: ["radial_blur", "hud_key", "mods_key"],
  shortcuts: ["reload_key", "capture_key", "skip_key"],
  outline: ["outline", "outline_key", "outline_color", "outline_width"],
};
// Rows shown only while the option they belong to is on.
const under = { outline_key: "outline", outline_color: "outline", outline_width: "outline" };
// Options picked from a list rather than switched on and off.
const lists = { texture_max_size: ["off", "1024", "2048", "4096"] };

// A colour picker beside its hexadecimal value, as the accent colour on the appearance page. Saved when the picker
// closes or the text is confirmed, not on every step of a drag.
function ColorControl({ label, value, disabled, onChange, hexLabel = text("outlineColorHex") }) {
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
        aria-label={hexLabel} aria-invalid={!valid} title={valid ? undefined : text("outlineColorInvalid")}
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

function OutlineSlots({ settings, disabled, save }) {
  const [slot, setSlot] = React.useState("1");
  const title = text("slot", { slot });
  return (
    <details className="settings-disclosure" data-outline-slots="">
      <summary>{text("slotStyles")}</summary>
      <Row title={text("slotPosition")} description={text("slotHint")}>
        <Choices label={text("slotPosition")} value={slot} disabled={disabled} onChange={setSlot}
          options={["1", "2", "3", "4"].map(value => {
            const color = settings["outline_color_" + value];
            const custom = color !== "inherit" || settings["outline_width_" + value] !== "inherit";
            return { value, label: text("slot", { slot: value }) + (custom ? " •" : "") };
          })} />
      </Row>
      {["outline_color", "outline_width"].map(base => {
        const field = base + "_" + slot;
        const inherited = settings[field] === "inherit";
        const value = inherited ? settings[base] : settings[field];
        const label = title + " · " + text(base);
        const props = { label, disabled: disabled || inherited, onChange: next => save(field, String(next)) };
        return (
          <Row key={field} title={label}>
            <span data-native-option={field} style={{ display: "contents" }}>
              <Choices label={label} value={inherited ? "inherit" : "custom"} disabled={disabled}
                options={[{ value: "inherit", label: text("inherit") }, { value: "custom", label: text("slotCustom") }]}
                onChange={mode => {
                  if (mode === "inherit") save(field, "inherit");
                  else if (inherited) save(field, settings[base]);
                }} />
              {base === "outline_color"
                ? <ColorControl {...props} value={value} hexLabel={title + " · " + text("outlineColorHex")} />
                : <Range {...props} value={Number(value)} min={0.001} max={1} step={0.001} suffix="" />}
            </span>
          </Row>
        );
      })}
    </details>
  );
}

// Water and snow, the two layers seen on a character, over the four channels the runtime sets.
function SquadWeather({ settings, disabled, save }) {
  const layers = [
    { id: "water", state: waterState(settings), modes: ["game", "dry", "still", "running"], shown: ["still", "running"],
      values: (mode, strength) => waterValues(settings, mode, strength) },
    { id: "snow", state: snowState(settings), modes: ["game", "none", "snow"], shown: ["snow"], values: snowValues },
  ];
  return (
    <Section id="efmr-native-weather" title={text("groups.weather")} description={text("weatherSummary")}>
      {layers.map(({ id, state, modes, shown, values }) => {
        const name = "weather." + id;
        return (
          <React.Fragment key={id}>
            <Row title={text(name + ".title")} description={text(name + ".hint")}>
              <span data-squad-weather={id}>
                <Choices label={text(name + ".title")} value={state.mode} disabled={disabled}
                  options={modes.map(value => ({ value, label: text(name + "." + value) }))}
                  onChange={mode => mode !== state.mode && save(values(mode, state.strength))} />
              </span>
            </Row>
            {shown.includes(state.mode) && (
              <Row title={text(name + ".strength")} description={text(name + ".strengthHint")}>
                <span data-squad-weather={id + "-strength"}>
                  <Range label={text(name + ".strength")} value={state.strength} min={0.001} max={1} step={0.001} suffix=""
                    disabled={disabled} onChange={strength => save(values(state.mode, strength))} />
                </span>
              </Row>
            )}
          </React.Fragment>
        );
      })}
    </Section>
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
  const saveAll = values => run(() => window.api.efmrSetOption({ values }), text("saved"));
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
  ) : field === "outline_color" ? (
    <span data-native-option={field}>
      <ColorControl label={text(field)} value={settings[field]} disabled={disabled} onChange={value => save(field, value)} />
    </span>
  ) : field === "outline_width" ? (
    <span data-native-option={field}>
      <Range label={text(field)} value={Number(settings[field])} min={0.001} max={1} step={0.001} suffix="" disabled={disabled}
        onChange={value => save(field, String(value))} />
    </span>
  ) : (
    <Switch data-native-option={field} label={text(field)} checked={settings[field] === "on"}
      disabled={disabled} onChange={on => save(field, on ? "on" : "off")} />
  );
  const sections = Object.entries(groups).map(([group, fields]) => {
    const shown = fields.filter(field => settings[field] !== undefined &&
      (!under[field] || settings[under[field]] === "on" || (field === "outline_key" && settings.outline_saved)));
    return shown.length > 0 && (
      <Section key={group} id={`efmr-native-${group}`} title={text("groups." + group)}>
        {shown.map(field => (
          <React.Fragment key={field}>
            <Row title={text(field)} description={text("hints." + field + (field === "outline_key" && settings.outline_saved ? "_saved" : ""))}>
              {control(field)}
            </Row>
            {cameraWarning(field)}
          </React.Fragment>
        ))}
        {group === "outline" && settings.outline === "on" && settings.outline_color_1 !== undefined && (
          <OutlineSlots settings={settings} disabled={disabled} save={save} />
        )}
      </Section>
    );
  });
  return (
    <>
      {sections}
      {settings.squad_snow !== undefined && <SquadWeather settings={settings} disabled={disabled} save={saveAll} />}
    </>
  );
}
