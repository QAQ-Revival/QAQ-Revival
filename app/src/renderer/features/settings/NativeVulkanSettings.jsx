import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { useUpdateSource } from "../../hooks/useGameUpdates.js";
import { NativeOptions } from "./NativeOptions.jsx";
import { NativeRuntimeStatus } from "./NativeRuntimeStatus.jsx";
import { NativeUidSettings } from "./NativeUidSettings.jsx";
import { Notice, PageHead } from "./SettingsControls.jsx";

const text = key => t("settings.efmiVulkan.page." + key);

// What the native Vulkan runtime reads at start and on F10. The page is listed only while that runtime is in use.
function NativeVulkanSettings({ notify }) {
  const { data, busy, error, notice, run, updates } = useUpdateSource("vulkan");
  const loadError = updates.errors.vulkan;
  // Saving is frequent and changes no layout, so results go to the toast.
  React.useEffect(() => { if (notice) notify("success", notice); }, [notice, notify]);
  React.useEffect(() => { if (error && error !== loadError) notify("error", error); }, [error, loadError, notify]);
  const active = data?.backend === "vulkan-native";
  return (
    <React.Fragment>
      <PageHead title={text("title")} description={text("summary")} />
      {!data && (loadError
        ? <Notice kind="danger" role="alert">{loadError}</Notice>
        : <div className="settings-state" role="status"><span className="spinner" />{t("settings.status.loading")}</div>)}
      {active && data.options && <NativeOptions settings={data.options} disabled={busy} run={run} />}
      {active && data.uid && <NativeUidSettings settings={data.uid} names={data.names} disabled={busy} run={run} />}
      {active && !data.options && !data.uid && <Notice role="status">{text("unsupported")}</Notice>}
      {active && <NativeRuntimeStatus key={data.nativeVersion} disabled={busy} />}
    </React.Fragment>
  );
}

export { NativeVulkanSettings };
