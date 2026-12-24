import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { evaluateXxmiImporterPathConsistency } from "../../lib/xxmiPaths.js";
import { WuwaTuningSettings } from "./WuwaTuningSettings.jsx";
import { EndfieldHdrSettings } from "./EndfieldHdrSettings.jsx";
import { EnhanceSettings } from "./EnhanceSettings.jsx";
import { EfmrSettings } from "./EfmrSettings.jsx";
import { EfmrHotkeysSettings } from "./EfmrHotkeysSettings.jsx";
import { EffSettings } from "./EffSettings.jsx";
import { PakSettings } from "./PakSettings.jsx";
import { ApmiSettings } from "./ApmiSettings.jsx";
import { SteamBridgeSettings } from "./SteamBridgeSettings.jsx";
import { GenshinCompatibilitySettings } from "./GenshinCompatibilitySettings.jsx";
import { GenshinAntiErrorSettings } from "./GenshinAntiErrorSettings.jsx";
import {
  ArknightsInputSettings,
  ArknightsLoaderSettings,
  ArknightsQualitySettings,
} from "../arknights/ArknightsTools.jsx";
import { GameClientSettings, LoaderComponents } from "./GameVersionSettings.jsx";
import { LoaderHotkeysSettings } from "./LoaderHotkeysSettings.jsx";
import { TextureMemorySettings } from "./TextureMemorySettings.jsx";
import { loaderName, moduleLoader } from "./gamePages.js";
import {
  check,
  Button,
  Notice,
  Row,
  PathControl,
  Switch,
  Page,
  PageHead,
  Section,
} from "./SettingsControls.jsx";

function GameSettings({ gameId, initialGame, page, focus, active = true, updates, notify }) {
  const [data, setData] = React.useState(null);
  const [error, setError] = React.useState("");
  const [busy, setBusy] = React.useState(false);
  const [revision, setRevision] = React.useState(0);
  // A page mounts on its first visit and is only hidden afterwards.
  const visited = React.useRef(new Set());
  visited.current.add(page);
  React.useEffect(() => {
    let canceled = false;
    setError("");
    Promise.all([
      window.api.gameGetSettings(gameId),
      window.api.fixGetExePath(gameId),
    ])
      .then(([result, fixer]) => {
        check(result);
        if (!canceled)
          setData({
            ...result,
            fixer: fixer?.exePath || "",
          });
      })
      .catch((e) => {
        if (!canceled) setError(e.message);
      });
    return () => {
      canceled = true;
    };
  }, [gameId, revision]);
  const reload = React.useCallback(() => setRevision((v) => v + 1), []);
  // A loader can also be switched from the launch menu while this page is open.
  React.useEffect(() => window.api.onGamesChanged?.(reload), [reload]);
  // The general pages can change what is shown here, so read again when coming back from them.
  const wasActive = React.useRef(active);
  React.useEffect(() => {
    if (active && !wasActive.current) reload();
    wasActive.current = active;
  }, [active, reload]);
  async function act(action, message) {
    if (busy) return;
    setBusy(true);
    try {
      const result = await action();
      if (result?.canceled) return;
      check(result);
      reload();
      notify("success", result.message || message || t("common.status.saved"));
    } catch (e) {
      notify("error", e.message);
    } finally {
      setBusy(false);
    }
  }
  if (error && !data)
    return (
      <div className="settings-state" role="alert">
        {error}
        <Button onClick={reload}>{t("common.actions.reload")}</Button>
      </div>
    );
  // Version cards already know their rows and do not depend on the paths form.
  if (!data && !["loader-components", "efmr", "efmr-native", "efmr-view", "efmr-camera", "efmr-hotkeys", "pak", "apmi", "eff", "endfield-hdr", "enhance", "texture-memory"].includes(page))
    return (
      <div className="settings-state" role="status">
        <span className="spinner" />
        {t("settings.game.loading")}
      </div>
    );
  const game = data?.game || initialGame,
    loader = moduleLoader(game),
    // Endfield's EFMI and EFMR take turns: switching one on parks the other.
    peer = game.id === "endfield" && game.modLoaders?.find((item) => item.id === "efmr");
  const consistency =
    data?.xxmiImporterInfo?.supported && game.modFolderPath && game.modLoaderPath
      ? evaluateXxmiImporterPathConsistency({
          modsPath: game.modFolderPath,
          importerPath: data.xxmiImporterInfo.importerPath,
        })
      : null;
  const pathRow = (title, hint, value, action, extra) => (
    <Row title={title} hint={hint} path={true}>
      <PathControl
        label={title}
        value={value}
        disabled={busy}
        onSelect={action && (() => act(action))}
      >
        {extra}
      </PathControl>
    </Row>
  );
  const pageOf = (id, render) =>
    visited.current.has(id) && (data || id === page) && (
      <Page key={id} id={id} active={active && page === id}>
        {render()}
      </Page>
    );
  return (
    <div className="system-game-detail" data-game-id={game.id} aria-busy={busy}>
      {pageOf("game-paths", () => (
        <React.Fragment>
          <PageHead title={t("settings.game.pathAndUpdate")} />
          <Section
            id="game-paths"
            title={t("settings.game.paths")}
            actions={
              <Button
                small={true}
                disabled={busy}
                onClick={() => act(() => window.api.autoDetectPaths(game.id))}
              >
                {t("settings.game.detectPaths")}
              </Button>
            }
          >
            {pathRow(
              t("settings.game.executable"),
              game.id === "neverness-to-everness"
                ? t("settings.game.nteExecutableHint")
                : t("settings.game.executableHint", {
                    executableHint:
                      game.executableHint || t("settings.game.mainExecutable"),
                  }),
              game.gamePath,
              () => window.api.selectGamePath(game.id),
            )}
            {pathRow(
              t("settings.game.officialLauncher"),
              t("settings.game.officialLauncherHint"),
              game.officialLauncherPath,
              () => window.api.selectOfficialLauncherPath(game.id),
            )}
          </Section>
          <GameClientSettings
            gameId={game.id}
            gameName={game.name}
            updates={updates}
            notify={notify}
          />
        </React.Fragment>
      ))}
      {pageOf("loader-overview", () => (
        <React.Fragment>
          <PageHead
            title={loaderName(game.id)}
            description={t("settings.game.loaderSummary")}
            actions={
              <Button
                disabled={busy}
                onClick={() => act(() => window.api.autoDetectPaths(game.id))}
              >
                {t("settings.game.detectPaths")}
              </Button>
            }
          />
          {loader?.switchable && (
            <Section id="loader-switch">
              <Row
                title={t("settings.loaders.toggle", { loader: loader.label })}
                description={t("settings.loaders.description", { loader: loader.label })}
                details={peer && (
                  <p className="settings-footnote">
                    {t("settings.loaders.exclusive", { loader: loader.label, other: peer.label })}
                  </p>
                )}
              >
                <Switch
                  label={`${game.shortName} ${loader.label}`}
                  checked={loader.enabled}
                  disabled={busy}
                  onChange={(enabled) =>
                    act(
                      () =>
                        window.api.gameSetLoaderEnabled({
                          gameId: game.id,
                          loaderId: loader.id,
                          enabled,
                        }),
                      t(enabled ? "settings.loaders.enabled" : "settings.loaders.disabled", {
                        loader: loader.label,
                      }),
                    )
                  }
                />
              </Row>
            </Section>
          )}
          <Section id="loader-paths">
            {game.id !== "arknights" &&
              pathRow(
                t("settings.game.xxmiLauncher"),
                t("settings.game.xxmiHint"),
                game.modLoaderPath,
                () => window.api.selectXxmiPath(game.id),
              )}
            {pathRow(
              t("settings.game.modsFolder"),
              game.id === "arknights"
                ? t("arknights.settings.libraryHint")
                : t("settings.game.modsFolderHint"),
              game.modFolderPath,
              () => window.api.selectModsFolder(game.id),
            )}
            {consistency && consistency.status !== "match" && (
              <Notice kind="warning" role="status">
                {consistency.status === "unconfigured"
                  ? t("settings.game.xxmiUnconfigured")
                  : t("settings.game.xxmiPathMismatch")}
                {data.xxmiImporterInfo.importerPath && (
                  <div className="settings-mono-line">
                    {t("settings.game.xxmiImporterPath", {
                      importerPath: data.xxmiImporterInfo.importerPath,
                    })}
                  </div>
                )}
              </Notice>
            )}
          </Section>
          {game.id !== "arknights" && (
            <Section id="fixer" title={t("settings.game.fixer")}>
              {pathRow(
                t("settings.game.fixerExecutable"),
                t("settings.game.fixerHint"),
                data.fixer,
                () => window.api.fixSelectCustomExe(game.id),
              )}
            </Section>
          )}
          {game.id === "arknights" && <ArknightsLoaderSettings notify={notify} gamePath={game.gamePath} />}
        </React.Fragment>
      ))}
      {pageOf("loader-components", () => (
        <LoaderComponents
          gameId={game.id}
          updates={updates}
          notify={notify}
          onPathsChanged={reload}
        />
      ))}
      {pageOf("efmr", () => <EfmrSettings part="overview" game={game} notify={notify} />)}
      {pageOf("efmr-native", () => <EfmrSettings part="mods" notify={notify} />)}
      {pageOf("efmr-view", () => <EfmrSettings part="view" notify={notify} />)}
      {pageOf("efmr-camera", () => <EfmrSettings part="camera" notify={notify} />)}
      {pageOf("efmr-hotkeys", () => <EfmrHotkeysSettings focus={focus} />)}
      {pageOf("pak", () => <PakSettings game={game} onPathsChanged={reload} />)}
      {pageOf("apmi", () => <ApmiSettings game={game} onPathsChanged={reload} />)}
      {pageOf("loader-hotkeys", () => (
        <LoaderHotkeysSettings gameId={game.id} loader="xxmi" name={loaderName(game.id)} />
      ))}
      {pageOf("arknights-input", () => (
        <ArknightsInputSettings notify={notify} gamePath={game.gamePath} />
      ))}
      {pageOf("arknights-quality", () => (
        <ArknightsQualitySettings notify={notify} gamePath={game.gamePath} />
      ))}
      {pageOf("genshin-anticrash", () => (
        <GenshinAntiErrorSettings />
      ))}
      {pageOf("genshin-compatibility", () => (
        <GenshinCompatibilitySettings onPathsChanged={reload} />
      ))}
      {pageOf("enhance", () => (
        <EnhanceSettings gameId={game.id} gameName={game.shortName || game.name} primaryLoader={game.primaryLoader} />
      ))}
      {pageOf("endfield-hdr", () => <EndfieldHdrSettings primaryLoader={game.primaryLoader} />)}
      {pageOf("eff", () => <EffSettings />)}
      {pageOf("eff-hotkeys", () => (
        <LoaderHotkeysSettings gameId={game.id} loader="eff" name="EFF" />
      ))}
      {pageOf("texture-memory", () => (
        <TextureMemorySettings gameId={game.id} notify={notify} />
      ))}
      {pageOf("wuwa-tuning", () => (
        <WuwaTuningSettings />
      ))}
      {pageOf("steam-bridge", () => (
        <SteamBridgeSettings
          key={`${game.id}:${game.gamePath}`}
          gameId={game.id}
        />
      ))}
    </div>
  );
}
export { GameSettings as GameSettingsPanel };
