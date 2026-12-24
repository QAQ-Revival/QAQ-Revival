import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { LocalPackageUpdate } from "./LocalPackageUpdate.jsx";
import { XxmiSettings } from "./XxmiSettings.jsx";
import { loaderName } from "./gamePages.js";
import {
  Button,
  ComponentCard,
  Notice,
  PageHead,
  Row,
  Section,
  Switch,
  VersionRow,
  UpdateCheckActions,
  UpdateCheckButton,
  lastChecked,
  check as checkResult,
} from "./SettingsControls.jsx";

const CLIENT_STATUS = { current: "current", available: "update", error: "error" };
// States that need the user to do something read as warnings; the rest are plain notes.
const CLIENT_WARNINGS = ["available", "incomplete", "verify", "regionRequired", "unconfigured"];

// The components of a game's XXMI loader: what is installed, what is available, and an update from a file. One check
// reads the client and the components together, so its button is the same as on the client's version.
function LoaderComponents({ gameId, updates, notify, onPathsChanged }) {
  const { state } = updates;
  return (
    <React.Fragment>
      <PageHead
        title={t("settings.game.componentsTitle", { name: loaderName(gameId) })}
        description={lastChecked(state)}
        actions={<UpdateCheckButton />}
      />
      <XxmiSettings
        gameId={gameId}
        notify={notify}
        onPathsChanged={onPathsChanged}
        checkFailed={!!state?.miError}
      />
      <LocalPackageUpdate notify={notify} />
    </React.Fragment>
  );
}

// The game client's version and how its updates are checked, below the paths it is read from.
function GameClientSettings({ gameId, gameName, updates, notify }) {
  const { state, error, configure } = updates;
  const [opening, setOpening] = React.useState(false);
  const client = state?.client;
  const clientState = client?.state || "unchecked";
  async function openOfficial() {
    setOpening(true);
    try {
      checkResult(
        await window.api.launchGame({ gameId, launchMode: "OFFICIAL" }),
      );
    } catch (failure) {
      notify("error", failure.message);
    } finally {
      setOpening(false);
    }
  }
  return (
    <React.Fragment>
      <Section
        id="game-updates"
        title={t("settings.game.clientVersion")}
        actions={<UpdateCheckActions />}
        plain
      >
        {(error || state?.storageError) && (
          <Notice kind="danger" role="alert">
            {error || t("games.updates.storageError")}
          </Notice>
        )}
        <ComponentCard
          data-component="client"
          name={gameName}
          tag={t("games.updates.client")}
          rows={
            <VersionRow
              updateId="client"
              loading={!state && !error}
              channel="client"
              name={
                client?.region
                  ? t(`games.updates.regions.${client.region}`)
                  : t("settings.versions.official")
              }
              local={client && (client.installed || t("games.updates.unknown"))}
              latest={client?.latest}
              status={CLIENT_STATUS[clientState]}
              actions={
                <Button
                  small
                  disabled={opening}
                  onClick={openOfficial}
                >
                  {t("games.updates.openOfficial")}
                </Button>
              }
            />
          }
        >
          {!["current", "unchecked"].includes(clientState) && (
            <p
              className={
                CLIENT_WARNINGS.includes(clientState)
                  ? "settings-warning-text"
                  : clientState === "error"
                    ? "settings-error"
                    : undefined
              }
            >
              {t(`games.updates.states.${clientState}`)}
            </p>
          )}
          {client?.preDownload && (
            <p>
              {t("games.updates.preDownload", { version: client.preDownload })}
            </p>
          )}
        </ComponentCard>
      </Section>
      <Section id="update-options" title={t("settings.game.updateOptions")}>
        <Row
          title={t("games.updates.automatic")}
          description={t("games.updates.automaticHint")}
        >
          <Switch
            label={t("games.updates.automatic")}
            checked={state?.enabled !== false}
            disabled={!state || state.checking}
            onChange={(enabled) => configure({ enabled })}
          />
        </Row>
        <Row
          title={t("games.updates.region")}
          description={t("games.updates.regionHint")}
        >
          <select
            className="select settings-compact-select"
            aria-label={t("games.updates.region")}
            value={state?.region || "auto"}
            disabled={!state || state.checking}
            onChange={(event) => configure({ region: event.target.value })}
          >
            {["auto", "cn", "global", "bilibili"].map((region) => (
              <option key={region} value={region}>
                {t(`games.updates.regions.${region}`)}
              </option>
            ))}
          </select>
        </Row>
      </Section>
    </React.Fragment>
  );
}

export { GameClientSettings, LoaderComponents };
