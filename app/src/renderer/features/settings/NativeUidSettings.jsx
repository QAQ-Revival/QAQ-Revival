import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Choices } from "./SettingsControls.jsx";

const text = key => t(`settings.efmiVulkan.uid.${key}`);

function VisibilityGroup({ settings, nicknames, disabled, run }) {
  if (settings.readOnly) {
    const error = nicknames ? "namesProtected" : "uidProtected";
    return <p className="settings-warning-text" role="status">{t(`backend.efmiVulkan.${error}`)}</p>;
  }
  const fields = nicknames ? ["menu", "card"] : ["watermark", "menu", "card"];
  const options = ["inherit", "hide", "show"].map(value => ({
    value, label: text(value),
  }));
  function change(field, value) {
    if (value === settings[field]) return;
    const key = nicknames ? (field === "all" ? "allNames" : field + "Name") : field;
    run(() => window.api.efmiVulkanSetUid({ field: key, value }), text(nicknames ? "namesSaved" : "saved"));
  }
  return (
    <>
      <div className="efmi-uid-options">
        {fields.map(field => {
          const label = text(nicknames ? field + "Name" : field);
          return (
            <div key={field} data-uid-field={nicknames ? undefined : field} data-name-field={nicknames ? field : undefined}>
              <span>{label}</span>
              <Choices label={label} value={settings[field]} options={options}
                disabled={disabled} onChange={value => change(field, value)} />
            </div>
          );
        })}
      </div>
      {fields.some(field => settings[field] !== "inherit") && (
        <p>
          <button type="button" className="link-btn" data-action={nicknames ? "names-inherit-all" : "uid-inherit-all"}
            disabled={disabled} onClick={() => change("all", "inherit")}>
            {text(nicknames ? "inheritNames" : "inheritAll")}
          </button>
        </p>
      )}
    </>
  );
}

export function NativeUidSettings({ settings, names, disabled, run }) {
  return (
    <section className="efmi-uid" aria-label={text("title")}>
      <VisibilityGroup settings={settings} disabled={disabled} run={run} />
      {names && <VisibilityGroup settings={names} nicknames disabled={disabled} run={run} />}
      <p>{text("hint")}</p>
      <p className="settings-warning-text">{text("privacy")}</p>
    </section>
  );
}
