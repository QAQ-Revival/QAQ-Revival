import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { Icon } from "../../components/Icon.jsx";
import { Button, Row, Section, Switch } from "./SettingsControls.jsx";
function useUpdateState() {
  const [state, setState] = React.useState(null),
    [error, setError] = React.useState("");
  React.useEffect(() => {
    let current = true;
    window.api
      .softwareUpdateState()
      .then((result) => {
        if (!current) return;
        if (result.success) setState(result.state);
        else setError(result.error);
      })
      .catch((error) => {
        if (current) setError(error.message);
      });
    const off = window.api.onSoftwareUpdateState((next) => {
      if (current) setState(next);
    });
    return () => {
      current = false;
      off?.();
    };
  }, []);
  return {
    state,
    setState,
    error,
    setError,
  };
}
function LocalConfirmation({ target, review, run }) {
  const [confirmed, setConfirmed] = React.useState(false);
  return (
    <div className="settings-stack">
      <label>
        <input type="checkbox" checked={confirmed} onChange={event => setConfirmed(event.target.checked)} />
        {t("settings.updates.install.localConsent")}
      </label>
      <Button primary disabled={!confirmed} onClick={() => run("confirmLocal", { version: target, review })}>
        {t("settings.updates.install.confirmLocal")}
      </Button>
    </div>
  );
}
function Installation({ state, run }) {
  const update = state.installer;
  if (!update) return null;
  const { phase, target, result, summary, error, restoreVersion, interrupted, waiting } = update;
  const idle = phase === "idle";
  const ready = phase === "ready";
  const local = ready && summary?.local;
  const available = state.updateAvailable && !interrupted;
  if (idle && !available && !restoreVersion && !error && !result) return null;
  const percent = update.total ? Math.floor(100 * update.received / update.total) : 0;
  const title = waiting ? "waiting" : interrupted && idle ? "interrupted" : phase;
  const status = result && ["installed", "restored", "rolledBack", "failed"].includes(result.status)
    ? result.status : null;
  return (
    <>
      <Row
        title={<span role="status">{t("settings.updates.install." + title, { percent, version: target })}</span>}
        description={
          ready && summary ? t("settings.updates.install.plan", summary)
          : phase === "queued" ? t("settings.updates.install.quit")
          : idle && available ? t(state.release.portable ? "settings.updates.install.explain" : "settings.updates.install.missing")
          : ""
        }
        details={
          <>
            {phase === "downloading" && <progress max="100" value={percent} aria-label={t("settings.updates.install.download")} />}
            {local && (
              <>
                <p>{t("settings.updates.install.localPlan", {
                  ...local, version: state.currentVersion, size: Math.ceil(local.bytes / 1048576),
                })}</p>
                {local.components.length > 0 && <p>{t("settings.updates.install.components", {
                  names: local.components.join(", "),
                })}</p>}
              </>
            )}
            {idle && status && <p role="status">{t("settings.updates.install." + status, { version: result.version })}</p>}
            {idle && status === "failed" && result.code === "previewChanged" && (
              <p className="settings-error" role="alert">{t("settings.updates.install.errors.previewChanged")}</p>
            )}
            {error && <p className="settings-error" role="alert">{t("settings.updates.install.errors." + error.code, { file: error.file })}</p>}
          </>
        }
      >
        {idle && available && state.release.portable && (
          <Button primary onClick={() => run("download", state.release.version)}>{t("settings.updates.install.download")}</Button>
        )}
        {ready && (
          <>
            <Button onClick={() => run("dryRun", target)}>{t("settings.updates.install.dryRun")}</Button>
            {!local && <Button primary onClick={() => run("install", target)}>{t("settings.updates.install.schedule")}</Button>}
          </>
        )}
        {!idle && <Button onClick={() => run("cancel")}>{t("common.actions.cancel")}</Button>}
      </Row>
      {local && (
        <Row title={t("settings.updates.install.localTitle")} description={t("settings.updates.install.localHint")} stacked>
          <LocalConfirmation key={update.review} target={target} review={update.review} run={run} />
        </Row>
      )}
      {idle && restoreVersion && !waiting && (
        <Row title={t("settings.updates.install.previous", { version: restoreVersion })}
          description={t("settings.updates.install.restoreHint")}>
          <Button onClick={() => run("restore", restoreVersion)}>{t("settings.updates.install.restore")}</Button>
        </Row>
      )}
    </>
  );
}
function SoftwareUpdateSettings() {
  const { state, setState, error, setError } = useUpdateState();
  const [busy, setBusy] = React.useState(false),
    [days, setDays] = React.useState("1");
  React.useEffect(() => {
    if (state) setDays(String(state.intervalDays));
  }, [state?.intervalDays]);
  const validDays =
    /^\d+$/.test(days) && Number(days) >= 1 && Number(days) <= 365;
  async function request(method, ...args) {
    setBusy(true);
    setError("");
    try {
      const result = await window.api[method](...args);
      if (!result?.success)
        throw Error(result?.error || t("settings.updates.failed"));
      setState(result.state);
    } catch (error) {
      setError(error.message);
    } finally {
      setBusy(false);
    }
  }
  const configure = (enabled) =>
    request("softwareUpdateConfigure", {
      enabled,
      intervalDays: Number(days),
    });
  function saveDays() {
    if (state && validDays && Number(days) !== state.intervalDays && !busy)
      configure(state.enabled);
  }
  return (
    <Section id="software-update" title={t("settings.updates.title")}>
      {!state ? (
        <div className="settings-state" role={error ? "alert" : "status"}>
          {error || t("settings.updates.loading")}
        </div>
      ) : (
        <React.Fragment>
          <Row
            title={
              <span className="software-update-summary" role="status">
                {state.checking
                  ? t("settings.updates.checkingGitHub")
                  : state.updateAvailable
                    ? t("settings.updates.available", {
                        version: state.release.version,
                        currentVersion: state.currentVersion,
                      })
                    : state.noRelease
                      ? t("settings.updates.noReleases")
                      : state.lastCheckedAt
                        ? t("settings.updates.currentVersion", {
                            currentVersion: state.currentVersion,
                          })
                        : t("settings.updates.uncheckedVersion", {
                            currentVersion: state.currentVersion,
                          })}
              </span>
            }
            description={
              state.lastCheckedAt
                ? t("settings.updates.lastChecked", {
                    value: new Date(state.lastCheckedAt).toLocaleString(
                      "zh-CN",
                    ),
                  })
                : ""
            }
            details={
              (error || state.error) && (
                <p className="settings-error" role="alert">
                  {error || state.error}
                </p>
              )
            }
          >
            {state.release && (
              <Button onClick={() => request("softwareUpdateOpenRelease")}>
                {t("settings.updates.openRelease")}
              </Button>
            )}
            <Button
              primary={true}
              disabled={busy || state.checking}
              onClick={() => request("softwareUpdateCheck")}
            >
              {state.checking
                ? t("settings.updates.checking")
                : t("settings.updates.checkNow")}
            </Button>
          </Row>
          <Installation state={state} run={(action, version) => request("softwareUpdateAction", action, version)} />
          <Row
            title={t("settings.updates.automatic")}
            hint={t("settings.updates.automaticDescription")}
          >
            <Switch
              label={t("settings.updates.automaticLabel")}
              checked={state.enabled}
              disabled={busy}
              onChange={(value) =>
                request("softwareUpdateConfigure", {
                  enabled: value,
                  intervalDays: state.intervalDays,
                })
              }
            />
          </Row>
          <Row
            title={t("settings.updates.frequency")}
            details={
              !validDays && (
                <p className="settings-error" role="alert">
                  {t("settings.updates.intervalInvalid")}
                </p>
              )
            }
          >
            <label className="software-update-frequency">
              {t("settings.updates.everyPrefix")}
              <input
                type="text"
                inputMode="numeric"
                className="input"
                aria-label={t("settings.updates.intervalLabel")}
                aria-invalid={!validDays}
                value={days}
                disabled={busy || !state.enabled}
                onChange={(event) => setDays(event.target.value)}
                onBlur={saveDays}
                onKeyDown={(event) => {
                  if (event.key === "Enter") saveDays();
                  if (event.key === "Escape")
                    setDays(String(state.intervalDays));
                }}
              />
              {t("settings.updates.daysSuffix")}
            </label>
          </Row>
        </React.Fragment>
      )}
    </Section>
  );
}
function SoftwareUpdateNotice() {
  const { state, setState } = useUpdateState();
  if (
    !state?.updateAvailable ||
    state.release.version === state.dismissedVersion
  )
    return null;
  return (
    <div className="software-update-notice" role="status">
      <span className="software-update-notice-text">
        {t("settings.updates.notice", {
          version: state.release.version,
        })}
      </span>
      <button
        type="button"
        className="btn btn-sm"
        onClick={() => window.api.softwareUpdateOpenRelease()}
      >
        {t("settings.updates.viewUpdate")}
      </button>
      <button
        type="button"
        className="icon-btn icon-btn-sm"
        title={t("settings.updates.dismissVersion")}
        aria-label={t("settings.updates.dismissVersion")}
        onClick={async () => {
          const result = await window.api.softwareUpdateDismiss(
            state.release.version,
          );
          if (result.success) setState(result.state);
        }}
      >
        <Icon name="x" size={14} />
      </button>
    </div>
  );
}
export { SoftwareUpdateSettings, SoftwareUpdateNotice };
