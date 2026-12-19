import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Button, Choices, Notice, Section } from "./SettingsControls.jsx";

const text = key => t(`settings.efmiVulkan.uid.${key}`);
const places = ["watermark", "menu", "card"];

// Where the profile shows up, against what it shows: UIDs in every place, nicknames in the menu and on the card.
export function NativeUidSettings({ settings, names, disabled, run }) {
  const columns = [
    { id: "uid", values: settings, fields: places, key: field => field, all: "all", saved: "saved", locked: "uidProtected" },
    names && { id: "name", values: names, fields: ["menu", "card"], key: field => field + "Name", all: "allNames", saved: "namesSaved", locked: "namesProtected" },
  ].filter(Boolean);
  const editable = columns.filter(column => !column.values.readOnly);
  const changed = editable.filter(column => column.fields.some(field => column.values[field] !== "inherit"));
  const options = ["inherit", "hide", "show"].map(value => ({ value, label: text(value), desc: text("hints." + value) }));
  function change(column, field, value) {
    if (value === column.values[field]) return;
    run(() => window.api.efmiVulkanSetUid({ field: column.key(field), value }), text(column.saved));
  }
  function inheritAll() {
    run(async () => {
      let result;
      for (const column of changed) {
        result = await window.api.efmiVulkanSetUid({ field: column.all, value: "inherit" });
        if (!result?.success) break;
      }
      return result;
    }, text("inherited"));
  }
  return (
    <Section
      id="efmi-native-uid"
      title={text("title")}
      description={text("privacy")}
      actions={changed.length > 0 && (
        <Button small ghost data-action="uid-inherit-all" disabled={disabled} onClick={inheritAll}>
          {text("inheritAll")}
        </Button>
      )}
    >
      {editable.length > 0 && (
        <div className="efmi-uid-table" style={{ "--columns": editable.length }}>
          <span />
          {editable.map(column => <span key={column.id} className="efmi-uid-head">{text("columns." + column.id)}</span>)}
          {places.map(place => (
            <React.Fragment key={place}>
              <span className="efmi-uid-place">{text("places." + place)}</span>
              {editable.map(column => column.fields.includes(place) ? (
                <span key={column.id} data-uid-field={column.id === "uid" ? place : undefined}
                  data-name-field={column.id === "name" ? place : undefined}>
                  <Choices label={text(column.key(place))} value={column.values[place]} options={options}
                    disabled={disabled} onChange={value => change(column, place, value)} />
                </span>
              ) : <span key={column.id} className="efmi-uid-none">—</span>)}
            </React.Fragment>
          ))}
        </div>
      )}
      {columns.filter(column => column.values.readOnly).map(column => (
        <Notice key={column.id} kind="warning" role="status">{t(`backend.efmiVulkan.${column.locked}`)}</Notice>
      ))}
    </Section>
  );
}
