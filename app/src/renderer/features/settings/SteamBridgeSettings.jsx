import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { usePageResult } from "../../hooks/usePageResult.js";
import {
  Button,
  Checks,
  Notice,
  PageHead,
  PathValue,
  Section,
  Row,
  Choices,
  Switch,
  check,
} from "./SettingsControls.jsx";
function SteamBridgeSettings({ gameId }) {
  const [data, setData] = React.useState(null),
    [options, setOptions] = React.useState(null);
  const [busy, setBusy] = React.useState(false),
    [error, setError] = React.useState(""),
    [message, setMessage] = usePageResult();
  const alive = React.useRef(true),
    inFlight = React.useRef(false);
  async function refresh(draft) {
    const result = check(
      await window.api.steamBridgeStatus({
        gameId,
        ...(draft
          ? {
              options: draft,
            }
          : {}),
      }),
    );
    if (alive.current) {
      setData({
        ...result.games[0],
        automation: result.automation,
      });
      setOptions(result.games[0].options);
    }
  }
  async function act(action) {
    if (inFlight.current) return;
    inFlight.current = true;
    setBusy(true);
    setError("");
    setMessage("");
    try {
      await action();
    } catch (failure) {
      if (alive.current) setError(failure.message);
    } finally {
      inFlight.current = false;
      if (alive.current) setBusy(false);
    }
  }
  React.useEffect(() => {
    alive.current = true;
    act(() => refresh());
    return () => {
      alive.current = false;
    };
  }, [gameId]);
  const edit = (key, value) =>
    setOptions((previous) => ({
      ...previous,
      [key]: value,
    }));
  const apply = (all) =>
    act(async () => {
      const result = await window.api.steamBridgeApply({
        gameId,
        options,
        all,
      });
      if (result?.canceled) return;
      try {
        check(result);
        if (alive.current) setMessage(result.message);
      } finally {
        await refresh();
      }
    });
  const restore = () =>
    act(async () => {
      const result = await window.api.steamBridgeRestore({
        gameId,
      });
      if (result?.canceled) return;
      try {
        check(result);
        if (alive.current) setMessage(result.message);
      } finally {
        await refresh();
      }
    });
  const checks = data && [
    [
      "Steam",
      !!data.steamRoot,
      data.steamRoot
        ? t("settings.steam.detected")
        : t("settings.steam.installAndLogin"),
    ],
    [
      t("settings.steam.library"),
      data.accountKnown && data.owned,
      data.accountKnown
        ? data.owned
          ? t("settings.steam.gameOwned")
          : t("settings.steam.addToLibrary")
        : data.accountError || t("settings.steam.waitingLogin"),
    ],
    [
      t("settings.steam.client"),
      data.clientReady,
      data.clientReady
        ? t("settings.steam.ready")
        : data.clientStatus || t("settings.steam.gamePathRequired"),
    ],
    [
      t("settings.steam.version"),
      data.metadataReady,
      data.metadataReady
        ? t("settings.steam.cacheAvailable")
        : t("settings.steam.refreshMetadataHint"),
    ],
  ];
  const messages = (
    <React.Fragment>
      {message && (
        <Notice kind="success" role="status">
          {message}
        </Notice>
      )}
      {data?.automation?.message && (
        <Notice role="status">{data.automation.message}</Notice>
      )}
      {data?.automation?.warnings?.length > 0 && (
        <Notice kind="warning" role="status">
          {data.automation.warnings.join("；")}
        </Notice>
      )}
      {(error || data?.error || data?.automation?.error) && (
        <Notice kind="danger" role="alert">
          {error || data.error || data.automation.error}
        </Notice>
      )}
    </React.Fragment>
  );
  return (
    <React.Fragment>
      <PageHead
        title={t("settings.game.steamBridge")}
        description={t("settings.steam.description")}
        actions={
          <Button
            disabled={busy}
            onClick={() =>
              act(async () =>
                check(
                  await window.api.steamBridgeOpenLibrary({
                    gameId,
                  }),
                ),
              )
            }
          >
            {t("settings.steam.openLibrary")}
          </Button>
        }
      />
      <Section id="steam-bridge">
        {checks ? (
          <Checks
            grid={true}
            title={
              data.installed
                ? data.phase === "enabled"
                  ? t("settings.steam.configured")
                  : t("settings.steam.incompleteHint")
                : t("settings.steam.title")
            }
            items={checks.map(([label, ready, detail]) => ({
              id: label,
              title: label,
              ok: !!ready,
              message: detail,
            }))}
            actions={
              <React.Fragment>
                {busy && (
                  <span className="settings-busy" role="status">
                    <span className="spinner" />
                    {t("settings.steam.processing")}
                  </span>
                )}
                <Button
                  small={true}
                  ghost={true}
                  disabled={busy}
                  onClick={() => act(() => refresh(options))}
                >
                  {t("settings.steam.detectAgain")}
                </Button>
              </React.Fragment>
            }
          />
        ) : (
          <div className="settings-state" role="status">
            <span className="spinner" />
            {t("settings.steam.processing")}
          </div>
        )}
        {messages}
      </Section>
      {options && (
        <Section id="steam-bridge-options" title={t("settings.steam.options")}>
          <Row
            title={t("settings.steam.launchMode")}
            hint={t("settings.steam.launchDescription")}
          >
            <Choices
              label={t("settings.steam.launchModeLabel")}
              disabled={busy}
              value={options.launchMethod}
              onChange={(value) => edit("launchMethod", value)}
              options={[
                {
                  value: "qaqr",
                  label: "QAQR",
                  desc: t("settings.steam.currentManager"),
                },
                {
                  value: "official",
                  label: t("settings.steam.officialLauncher"),
                  desc: t("settings.steam.officialLauncherHint"),
                },
              ]}
            />
          </Row>
          {gameId === "endfield" && (
            <Row title={t("settings.steam.endfieldServer")}>
              <Choices
                label={t("settings.steam.serverLabel")}
                disabled={busy}
                value={options.channelId}
                onChange={(value) => edit("channelId", value)}
                options={[
                  {
                    value: "official",
                    label: t("settings.steam.officialServer"),
                  },
                  {
                    value: "bilibili",
                    label: t("settings.steam.bilibiliServer"),
                  },
                ]}
              />
            </Row>
          )}
          <Row
            title={t("settings.steam.officialLauncher")}
            hint={t("settings.steam.detectLauncherHint")}
            path={true}
          >
            <div className="path-control">
              <PathValue
                label={t("settings.steam.officialLauncherLabel")}
                value={options.launcher}
                placeholder={t("settings.steam.notDetected")}
              />
              <Button
                disabled={busy}
                onClick={() =>
                  act(async () => {
                    const result = await window.api.steamBridgeSelectLauncher({
                      gameId,
                    });
                    if (result?.canceled) return;
                    check(result);
                    if (alive.current) edit("launcher", result.launcher);
                  })
                }
              >
                {t("common.actions.select")}
              </Button>
            </div>
          </Row>
          <Row
            title={t("settings.game.executable")}
            hint={t("settings.steam.gameExecutableHint")}
            path={true}
          >
            <div className="path-control">
              <PathValue
                label={t("settings.steam.gameExecutableLabel")}
                value={data.gamePath}
                placeholder={t("settings.steam.notDetected")}
              />
            </div>
          </Row>
          {options.launchMethod === "qaqr" && (
            <Row
              title={t("settings.steam.managedSession")}
              description={
                options.qaqrSteamManaged
                  ? t("settings.steam.managedSessionHint")
                  : t("settings.steam.independentSessionHint")
              }
            >
              <Switch
                label={t("settings.steam.managedSessionLabel")}
                disabled={busy}
                checked={!!options.qaqrSteamManaged}
                onChange={(value) => edit("qaqrSteamManaged", value)}
              />
            </Row>
          )}
          <Row
            title={t("settings.steam.autoSync")}
            hint={t("settings.steam.autoSyncHint")}
          >
            <Switch
              label={t("settings.steam.autoSync")}
              disabled={busy}
              checked={options.autoSync !== false}
              onChange={(value) => edit("autoSync", value)}
            />
          </Row>
          <div className="settings-actions">
            <Button primary={true} disabled={busy} onClick={() => apply(false)}>
              {t("settings.steam.applyCurrent")}
            </Button>
            <Button disabled={busy} onClick={() => apply(true)}>
              {t("settings.steam.applyBoth")}
            </Button>
            <Button disabled={busy || !data?.installed} onClick={restore}>
              {t("settings.steam.restoreCurrent")}
            </Button>
          </div>
        </Section>
      )}
    </React.Fragment>
  );
}
export { SteamBridgeSettings };
