import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { useLoaderStatus } from "../../hooks/useLoaderStatus.js";
import { Icon } from "../../components/Icon.jsx";
import {
  Button,
  Checks,
  Notice,
  PageHead,
  PathControl,
  Row,
  Section,
} from "./SettingsControls.jsx";

const text = (key, values) => t("settings.pak." + key, values);

// The facts the page leads with. Where the main process found something wrong, its own words are the more exact ones.
function facts({ engine, client, loader, mods, checks = [] }) {
  const problem = (id) => checks.find((item) => item.id === id && !item.ok);
  const fact = (id, title, found, message) => ({
    id,
    title,
    ok: found && !problem(id),
    message: problem(id)?.message || (found ? message || text("found") : text("missing")),
  });
  const region = client.region && t(`games.updates.regions.${client.region}`);
  const own = [
    fact("client", text("client"), client.found, [region, client.version].filter(Boolean).join(" ")),
    fact("loader", engine === "aurora" ? "Aurora" : text("loader"), loader.found, loader.version),
    fact("mods", "Mod", true, text("modCount", mods)),
  ];
  return [...own, ...checks.filter((item) => !item.ok && !own.some(({ id }) => id === item.id))];
}

// The Pak loader of a game: Neverness to Everness runs the one QAQR ships, Silver Palace the user's own Aurora, which
// QAQR starts without a window.
// Either way the Mods stay in QAQR's folder and are in the game folder only while the game runs.
function PakSettings({ game, onPathsChanged }) {
  const gameId = game.id;
  const read = React.useCallback(() => window.api.pakStatus(gameId), [gameId]);
  const { data, busy, notice, error, run } = useLoaderStatus(read);
  const aurora = data?.engine === "aurora";
  const items = data && facts(data);
  const { running = false, deployed = 0 } = data?.session || {};
  const program = aurora ? "Aurora.exe" : text("program");
  return (
    <React.Fragment>
      <PageHead
        title="Pak"
        description={text("summary")}
        actions={
          <Button disabled={busy} onClick={() => run()}>
            {t("settings.loaders.detectAgain")}
          </Button>
        }
      />
      <Section id="pak">
        {items && (
          <Checks
            title={t(items.every((item) => item.ok) ? "settings.loaders.ready" : "settings.loaders.needsCheck", { loader: "Pak" })}
            items={items}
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
        <Notice>{text("risk")}</Notice>
      </Section>
      {data && (
        <Section id="pak-loader" title={aurora ? "Aurora" : text("loader")}>
          {aurora && (
            <Row title={text("getAurora")} description={text("getAuroraHint")}>
              <Button onClick={() => run(() => window.api.pakOpenLoaderPage(gameId))}>
                <Icon name="external" size={14} />
                {text("openReleases")}
              </Button>
            </Row>
          )}
          <Row title={program} hint={text(aurora ? "auroraProgramHint" : "programHint")} path={true}>
            <PathControl
              label={program}
              value={data.loader.path}
              disabled={busy}
              onSelect={() => run(() => window.api.pakSelectLoader(gameId))}
            >
              {data.loader.custom && (
                <Button disabled={busy} onClick={() => run(() => window.api.pakResetLoader(gameId))}>
                  {text(aurora ? "useDetected" : "useBundled")}
                </Button>
              )}
            </PathControl>
          </Row>
        </Section>
      )}
      {data && (
        <Section id="pak-folders" title={text("folders")}>
          <Row title={t("settings.game.modsFolder")} hint={text("modsFolderHint")} path={true}>
            <PathControl
              label={t("settings.game.modsFolder")}
              value={data.mods.root}
              disabled={busy}
              onOpen={() => run(() => window.api.pakOpenModsFolder(gameId))}
              onSelect={() =>
                run(async () => {
                  const result = await window.api.selectModsFolder(gameId);
                  if (result?.success && !result.canceled) onPathsChanged();
                  return result;
                }, t("common.status.saved"))
              }
            />
          </Row>
          <Row
            title={text("leftovers")}
            description={running ? text("leftoversRunning") : deployed > 0 ? text("leftoversCount", { count: deployed }) : text("leftoversNone")}
          >
            <Button
              data-action="restore-game"
              disabled={busy || running || !deployed}
              onClick={() => run(() => window.api.pakRestoreGame(gameId), text("restored"))}
            >
              {text("restore")}
            </Button>
          </Row>
        </Section>
      )}
    </React.Fragment>
  );
}

export { PakSettings };
