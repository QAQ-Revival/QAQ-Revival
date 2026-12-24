import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { useLoaderStatus } from "../../hooks/useLoaderStatus.js";
import {
  Button,
  Checks,
  Notice,
  PageHead,
  PathControl,
  Row,
  Section,
} from "./SettingsControls.jsx";

const text = (key, values) => t("settings.apmi." + key, values);
const read = () => window.api.apmiStatus();

function ComponentRow({ title, description, component }) {
  return (
    <Row title={title} description={description}>
      <span className="version-local">
        <span className="version-number">{component?.version || t("common.status.notInstalled")}</span>
        {component?.build && (
          <span className="version-build" title={t("settings.versions.build")}>{component.build}</span>
        )}
      </span>
    </Row>
  );
}

// APMI, Azur Promilia's 3DMigoto loader. The manager installs it into its data folder and starts the game with it.
function ApmiSettings({ game, onPathsChanged }) {
  const { data, busy, notice, error, run } = useLoaderStatus(read);
  // APMI reads its own folder only. A game set to another one from elsewhere is put back here; the right one is
  // shown under the folders already.
  const elsewhere = !!data?.checks?.some((item) => item.id === "mods" && !item.ok);
  const checks = (data?.checks || []).filter((item) => item.id !== "mods" || elsewhere);
  return (
    <React.Fragment>
      <PageHead
        title="APMI"
        description={text("summary")}
        actions={
          <Button disabled={busy} onClick={() => run()}>
            {t("settings.loaders.detectAgain")}
          </Button>
        }
      />
      <Section id="apmi">
        {data && (!data.installed || data.outdated) && (
          <Row
            title={text(data.installed ? "update" : "install")}
            description={text(data.installed ? "updateHint" : "installHint")}
          >
            <Button
              primary={true}
              data-action="install"
              disabled={busy}
              onClick={() => run(() => window.api.apmiInstall(), text("installed"))}
            >
              {t(data.installed ? "common.actions.update" : "common.actions.install")}
            </Button>
          </Row>
        )}
        {checks.length > 0 && (
          <Checks
            title={t(checks.every((item) => item.ok) ? "settings.loaders.ready" : "settings.loaders.needsCheck", { loader: "APMI" })}
            items={checks}
          />
        )}
        {!data && !error && (
          <div className="settings-state" role="status">
            <span className="spinner" />
            {t("settings.status.loading")}
          </div>
        )}
        {notice && <Notice kind="success" role="status">{notice}</Notice>}
        {error && <Notice kind="danger" role="alert">{error}</Notice>}
      </Section>
      {data?.installed && (
        <Section id="apmi-components" title={t("settings.game.components")}>
          <ComponentRow title="XXMI-Libs" description={text("runtimeHint")} component={data.runtime} />
          <ComponentRow title="APMI-Package" description={text("coreHint")} component={data.core} />
        </Section>
      )}
      {data?.paths && (
        <Section id="apmi-folders" title={text("folders")}>
          <Row title={text("dataFolder")} hint={text("dataFolderHint")} path={true}>
            <PathControl label={text("dataFolder")} value={data.paths.root} disabled={busy} />
          </Row>
          <Row title={t("settings.game.modsFolder")} hint={text("modsFolderHint")} path={true}>
            <PathControl
              label={t("settings.game.modsFolder")}
              value={elsewhere ? game.modFolderPath : data.paths.mods}
              disabled={busy}
            >
              {elsewhere && (
                <Button
                  disabled={busy}
                  onClick={() =>
                    run(async () => {
                      const result = await window.api.gameUpdate(game.id, { modFolderPath: data.paths.mods });
                      if (result?.success) onPathsChanged();
                      return result;
                    }, t("common.status.saved"))
                  }
                >
                  {t("common.actions.restoreDefault")}
                </Button>
              )}
            </PathControl>
          </Row>
        </Section>
      )}
    </React.Fragment>
  );
}

export { ApmiSettings };
