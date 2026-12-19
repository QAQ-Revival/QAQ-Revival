import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import {
  check,
  Button,
  Section,
  Row,
  Notice,
  Dialog,
} from "./SettingsControls.jsx";

function formatBytes(value) {
  const bytes = Number(value || 0);
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}

// The diagnostic package and the cache buckets on the Maintenance page. The main process decides what each
// bucket holds and whether it can be cleaned now; this only shows that and asks before cleaning.
function MaintenanceTools({ notify, disabled = false }) {
  const [buckets, setBuckets] = React.useState(null);
  const [loadError, setLoadError] = React.useState("");
  const [working, setWorking] = React.useState("");
  const [confirming, setConfirming] = React.useState(null);
  const busy = disabled || !!working;
  const load = React.useCallback(async () => {
    setWorking("scan");
    setLoadError("");
    try {
      setBuckets(check(await window.api.maintenanceListCaches()).buckets);
    } catch (error) {
      setLoadError(error.message);
    } finally {
      setWorking("");
    }
  }, []);
  React.useEffect(() => {
    load();
  }, [load]);
  async function exportDiagnostics() {
    setWorking("export");
    try {
      const result = check(await window.api.maintenanceExportDiagnostics());
      if (!result.canceled)
        notify(
          "success",
          t("settings.maintenance.diagnosticsExported", { path: result.path }),
        );
    } catch (error) {
      notify("error", error.message);
    } finally {
      setWorking("");
    }
  }
  async function clean(bucket) {
    setConfirming(null);
    setWorking(bucket.id);
    try {
      const result = check(await window.api.maintenanceClearCache(bucket.id));
      setBuckets(result.buckets);
      notify(
        "success",
        result.failed
          ? t("settings.maintenance.cleanedPartly", {
              size: formatBytes(result.freed),
              count: result.failed,
            })
          : t("settings.maintenance.cleaned", {
              size: formatBytes(result.freed),
            }),
      );
    } catch (error) {
      notify("error", error.message);
      load();
    } finally {
      setWorking("");
    }
  }
  return (
    <React.Fragment>
      <Section id="diagnostics" title={t("settings.maintenance.diagnostics")}>
        <Row
          title={t("settings.maintenance.exportDiagnostics")}
          description={t("settings.maintenance.exportDiagnosticsHint")}
        >
          <Button disabled={busy} onClick={exportDiagnostics}>
            {working === "export"
              ? t("common.status.processing")
              : t("settings.maintenance.exportDiagnosticsAction")}
          </Button>
        </Row>
      </Section>
      <Section
        id="storage"
        title={t("settings.maintenance.storage")}
        actions={
          <Button small={true} ghost={true} disabled={busy} onClick={load}>
            {working === "scan"
              ? t("settings.maintenance.scanning")
              : t("settings.maintenance.rescan")}
          </Button>
        }
      >
        {loadError && (
          <Notice kind="error" role="alert">
            {loadError}
          </Notice>
        )}
        {!buckets && !loadError && (
          <Row title={t("settings.maintenance.scanning")} />
        )}
        {buckets?.map((bucket) => (
          <Row
            key={bucket.id}
            title={t(`settings.maintenance.cacheNames.${bucket.id}`)}
            hint={t(`settings.maintenance.cacheDetails.${bucket.id}`)}
            description={
              bucket.blocked
                ? t(`settings.maintenance.cacheBlocked.${bucket.blocked}`)
                : bucket.bytes > 0
                  ? t("settings.maintenance.cacheReclaimable", {
                      size: formatBytes(bucket.bytes),
                    })
                  : t("settings.maintenance.cacheEmpty")
            }
          >
            <Button
              disabled={busy || !!bucket.blocked || !(bucket.bytes > 0)}
              data-cache-bucket={bucket.id}
              onClick={() => setConfirming(bucket)}
            >
              {working === bucket.id
                ? t("common.status.processing")
                : t("settings.maintenance.clean")}
            </Button>
          </Row>
        ))}
      </Section>
      {confirming && (
        <Dialog
          title={t("settings.maintenance.cleanTitle", {
            name: t(`settings.maintenance.cacheNames.${confirming.id}`),
          })}
          description={t("settings.maintenance.cleanDescription", {
            size: formatBytes(confirming.bytes),
            detail: t(`settings.maintenance.cacheDetails.${confirming.id}`),
          })}
          onClose={() => setConfirming(null)}
          actions={
            <React.Fragment>
              <Button onClick={() => setConfirming(null)}>
                {t("common.actions.cancel")}
              </Button>
              <Button danger={true} onClick={() => clean(confirming)}>
                {t("settings.maintenance.clean")}
              </Button>
            </React.Fragment>
          }
        />
      )}
    </React.Fragment>
  );
}
export { MaintenanceTools };
