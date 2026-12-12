import React from "react";
import { useGameUpdates } from "../../hooks/useGameUpdates.js";
import { MiForkSettings } from "./MiForkSettings.jsx";
import { Icon } from "../../components/Icon.jsx";
import { t } from "../../../shared/i18n/index.mjs";
import {
  Button,
  ComponentCard,
  Notice,
  Row,
  PathControl,
  Section,
  VersionRow,
  check,
} from "./SettingsControls.jsx";

// The Launcher, the MI components it installs for this game, and where they live.
export function XxmiSettings({ gameId, notify, onPathsChanged, checkFailed }) {
  const updates = useGameUpdates();
  const state = updates.views.mi;
  React.useEffect(() => {
    // A local install can also start outside the page between visits.
    if (state && !updates.state?.lastCheckedAt) updates.refresh("mi");
    else updates.ensure("mi");
  }, [gameId, updates.ensure, updates.refresh]);
  const [opening, setOpening] = React.useState(false);
  const [message, setError] = React.useState("");
  const [progress, setProgress] = React.useState(null);
  const error = message || updates.errors.mi || state?.workerError;
  const busy = opening || updates.busy;
  React.useEffect(() => window.api.onXxmiProgress(value => {
    if (value.gameId === gameId) setProgress(value);
  }), [gameId]);
  React.useEffect(() => {
    if (!updates.working) setProgress(null);
  }, [updates.working]);
  async function install() {
    if (busy) return;
    setError("");
    setProgress(null);
    try {
      await updates.perform("mi", () => window.api.xxmiInstall({ gameId }), "launcher");
      onPathsChanged();
      notify("success", t("settings.mi.completed"));
    } catch (error) {
      setError(error.message);
    } finally {
      setProgress(null);
    }
  }
  async function openLauncher() {
    setOpening(true);
    setError("");
    try {
      check(await window.api.launchGame({ gameId, launchMode: "XXMI" }));
    } catch (error) {
      setError(error.message);
    } finally {
      setOpening(false);
    }
  }
  const locked = busy || !state || state.busy;
  const loading = !state && !error;
  const launcher = updates.state?.components?.find(item => item.id === "Launcher")
    || state?.components?.find(item => item.id === "Launcher") || {};
  const upToDate =
    !!launcher?.installed && !!launcher.latest && !launcher.updateAvailable;
  return (
    <React.Fragment>
      <Section id="xxmi-installer" title={t("settings.mi.section")} plain>
        {error && (
          <Notice kind="danger" role="alert">
            {error}
          </Notice>
        )}
        {checkFailed && !error && (
          <Notice kind="warning">{t("games.updates.miFailed")}</Notice>
        )}
        {progress && (
          <Notice kind="info" role="status">
            {t(`settings.mi.progress.${progress.stage}`, {
              name: progress.package,
            })}
            {progress.total > 0
              ? ` · ${Math.round((progress.downloaded / progress.total) * 100)}%`
              : ""}
          </Notice>
        )}
        <ComponentCard
            data-component="launcher"
            name="XXMI Launcher"
            description={t("settings.mi.launcherDescription")}
            actions={
              <Button
                ghost={true}
                small={true}
                onClick={() => window.api.openExternalUrl(launcher.source || "https://github.com/SpectrumQT/XXMI-Launcher")}
              >
                <Icon name="external" size={13} />
                {t("settings.mi.source")}
              </Button>
            }
            rows={
              <VersionRow
                updateId="launcher"
                loading={loading && !launcher.installed}
                channel="official"
                name={t("settings.versions.official")}
                local={launcher.installed || (state && !state.workerError ? t("settings.mi.notInstalled") : undefined)}
                latest={launcher.latest}
                status={
                  launcher.error
                    ? "error"
                    : launcher.updateAvailable
                      ? "update"
                      : upToDate
                        ? "current"
                        : undefined
                }
                actions={
                  <React.Fragment>
                    {launcher.installed && (
                      <Button small={true} disabled={locked} onClick={openLauncher}>
                        {t("settings.mi.open")}
                      </Button>
                    )}
                    {/* Nothing to update once the check found this version current */}
                    {!upToDate && (!error || launcher.installed) && (
                      <Button
                        small={true}
                        data-action="update"
                        disabled={locked}
                        primary={!launcher.installed || launcher.updateAvailable}
                        onClick={install}
                      >
                        {t(
                          updates.working === "launcher"
                            ? "settings.mi.working"
                            : launcher.installed
                              ? "settings.mi.update"
                              : "settings.mi.install",
                        )}
                      </Button>
                    )}
                  </React.Fragment>
                }
              />
            }
          >
            {launcher.error && (
              <p className="settings-error" role="alert">
                {launcher.error}
              </p>
            )}
        </ComponentCard>
      </Section>
      {/* Stays mounted while the Launcher is read or cannot be: a backend switch keeps its own state. */}
      <MiForkSettings
        state={state?.fork}
        gameId={gameId}
        busy={locked}
        notify={notify}
        onOpenLauncher={openLauncher}
        loading={loading}
      />
      {state && (
        <Section id="xxmi-directories" title={t("settings.mi.directories")}>
          <Row
            title={t("settings.mi.directory")}
            hint={t("settings.mi.directoryHint")}
            path={true}
          >
            <PathControl
              label={t("settings.mi.directory")}
              value={state.root}
              disabled={busy}
            />
          </Row>
          {state.fork?.root && (
            <Row
              title={t("settings.mi.fork.directory", {
                importer: state.fork.importer,
              })}
              path={true}
            >
              <PathControl
                label={t("settings.mi.fork.directory", {
                  importer: state.fork.importer,
                })}
                value={state.fork.root}
                disabled={busy}
              />
            </Row>
          )}
        </Section>
      )}
    </React.Fragment>
  );
}
