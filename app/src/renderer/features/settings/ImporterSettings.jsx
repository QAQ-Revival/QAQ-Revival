import React from "react";
import { useGameUpdates } from "../../hooks/useGameUpdates.js";
import { MiForkSettings } from "./MiForkSettings.jsx";
import { loaderName } from "./gamePages.js";
import { t } from "../../../shared/i18n/index.mjs";
import {
  Button,
  Notice,
  Row,
  PathControl,
  Section,
} from "./SettingsControls.jsx";

// The importer of this game: installing it, the versions of its runtime and Core, and where it is.
export function ImporterSettings({ gameId, notify, onPathsChanged, checkFailed }) {
  const updates = useGameUpdates();
  const state = updates.views.mi;
  const name = loaderName(gameId);
  React.useEffect(() => {
    // A local install can also start outside the page between visits.
    if (state && !updates.state?.lastCheckedAt) updates.refresh("mi");
    else updates.ensure("mi");
  }, [gameId, updates.ensure, updates.refresh]);
  const [message, setError] = React.useState("");
  const [progress, setProgress] = React.useState(null);
  const error = message || updates.errors.mi;
  const busy = updates.busy;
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
      await updates.perform("mi", () => window.api.xxmiInstall({ gameId }), "importer");
      onPathsChanged();
      notify("success", t("settings.mi.completed", { name }));
    } catch (error) {
      setError(error.message);
    } finally {
      setProgress(null);
    }
  }
  const locked = busy || !state || state.busy;
  const missing = state && !state.installed;
  return (
    <React.Fragment>
      {(error || checkFailed || progress || missing) && (
        <Section id="importer" plain>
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
          {missing && (
            <Notice kind="info">
              <p>{t("settings.mi.notInstalledHint", { name })}</p>
              <Button
                small={true}
                primary={true}
                data-action="install"
                disabled={locked}
                onClick={install}
              >
                {t(updates.working === "importer" ? "settings.mi.working" : "settings.mi.install")}
              </Button>
            </Notice>
          )}
        </Section>
      )}
      <MiForkSettings
        state={state?.fork}
        gameId={gameId}
        busy={locked}
        notify={notify}
        loading={!state && !error}
      />
      {state?.root && (
        <Section id="importer-directory">
          <Row
            title={t("settings.mi.directory", { importer: name })}
            hint={t("settings.mi.directoryHint")}
            path={true}
          >
            <PathControl
              label={t("settings.mi.directory", { importer: name })}
              value={state.root}
              disabled={busy}
            />
          </Row>
        </Section>
      )}
    </React.Fragment>
  );
}
