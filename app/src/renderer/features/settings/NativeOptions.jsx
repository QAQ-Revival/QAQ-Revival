import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { snowState, snowValues, waterState, waterValues } from "../../../shared/efmr-weather.mjs";
import { openSettings } from "./settingsPreferences.js";
import { Button, Choices, Notice, Range, Row, Section, Switch } from "./SettingsControls.jsx";

const text = (key, values) => t("settings.efmr.options." + key, values);
// Which options a page shows, by section. A runtime only lists the switches it reads, so a section can come out shorter or
// empty. Shortcuts and the menu-only switch are on the keys page, the only place that edits them.
const pages = {
  overview: { diagnostics: ["block_log_upload"] },
  mods: { model: ["menu", "proportions", "lod0", "no_fade"], material: ["glow", "rain", "translucency", "texture_max_size"] },
  view: { screen: ["radial_blur"], outline: ["outline", "outline_color", "outline_width"], weather: ["squad_snow"] },
};
// Rows shown only while the option they belong to is on.
const under = { outline_color: "outline", outline_width: "outline" };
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

// Where a feature's shortcut is changed: the keys page, showing that group.
export function KeysButton({ filter }) {
  return (
    <Button small ghost data-action="open-keys" onClick={() => openSettings({ section: "efmr-hotkeys", focus: filter })}>
      {t("settings.efmr.openKeys")}
    </Button>
  );
}

// Whether the installed runtime has anything for this page.
export const hasNativeOptions = (settings, page) =>
  !!settings && (settings.readOnly || Object.values(pages[page]).flat().some(field => settings[field] !== undefined));

// `children` joins the last section of the page, and stands in it alone when the runtime reads none of its options.
export function NativeOptions({ page, settings, disabled, run, children }) {
  if (settings.readOnly) {
    return (
      <Section id={`efmr-native-options-${page}`} plain={!children}
        title={children && text("groups." + Object.keys(pages[page]).at(-1))}>
        <Notice kind="warning" role="status">{t("backend.efmr.optionsProtected")}</Notice>
        {children}
      </Section>
    );
  }
  function save(field, value) {
    if (value !== settings[field]) {
      run(() => window.api.efmrSetOption({ field, value }), text("saved"));
    }
  }
  const saveAll = values => run(() => window.api.efmrSetOption({ values }), text("saved"));
  const control = field => lists[field] ? (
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
  const groups = Object.entries(pages[page]);
  return groups.map(([group, fields], index) => {
    const last = index === groups.length - 1 ? children : null;
    const shown = fields.filter(field => settings[field] !== undefined && (!under[field] || settings[under[field]] === "on"));
    if (!shown.length && !last) return null;
    if (group === "weather") return <SquadWeather key={group} settings={settings} disabled={disabled} save={saveAll} />;
    return (
      <Section key={group} id={`efmr-native-${group}`} title={text("groups." + group)}
        actions={group === "outline" && settings.outline_key !== undefined && <KeysButton filter="framework" />}>
        {shown.map(field => (
          <Row key={field} title={text(field)} description={text("hints." + field)}>
            {control(field)}
          </Row>
        ))}
        {group === "outline" && settings.outline === "on" && settings.outline_color_1 !== undefined && (
          <OutlineSlots settings={settings} disabled={disabled} save={save} />
        )}
        {last}
      </Section>
    );
  });
}
