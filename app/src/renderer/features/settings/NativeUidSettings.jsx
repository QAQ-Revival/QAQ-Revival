import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Choices } from "./SettingsControls.jsx";

export function NativeUidSettings({ settings, disabled, run }) {
  if (settings.readOnly) {
    return <p className="settings-warning-text" role="status">{t("backend.efmiVulkan.uidProtected")}</p>;
  }
  const fields = ["watermark", "menu", "card"];
  const options = ["inherit", "hide", "show"].map(value => ({
    value, label: t(`settings.efmiVulkan.uid.${value}`),
  }));
  function change(field, value) {
    if (value === settings[field]) return;
    run(() => window.api.efmiVulkanSetUid({ field, value }), t("settings.efmiVulkan.uid.saved"));
  }
  return (
    <section className="efmi-uid" aria-label={t("settings.efmiVulkan.uid.title")}>
      <div className="efmi-uid-options">
        {fields.map(field => {
          const label = t(`settings.efmiVulkan.uid.${field}`);
          return (
            <div key={field} data-uid-field={field}>
              <span>{label}</span>
              <Choices label={label} value={settings[field]} options={options}
                disabled={disabled} onChange={value => change(field, value)} />
            </div>
          );
        })}
      </div>
      <p>
        {t("settings.efmiVulkan.uid.hint")}{" "}
        {fields.some(field => settings[field] !== "inherit") && (
          <button type="button" className="link-btn" data-action="uid-inherit-all"
            disabled={disabled} onClick={() => change("all", "inherit")}>
            {t("settings.efmiVulkan.uid.inheritAll")}
          </button>
        )}
      </p>
      <p className="settings-warning-text">{t("settings.efmiVulkan.uid.privacy")}</p>
    </section>
  );
}
