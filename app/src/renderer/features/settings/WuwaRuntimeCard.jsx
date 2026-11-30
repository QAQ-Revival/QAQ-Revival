import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { Icon } from "../../components/Icon.jsx";
import { Menu, MenuItem } from "../../components/Menu.jsx";
import {
  BackendSwitch,
  Button,
  Checks,
  ComponentCard,
  Notice,
  VersionRow,
  forkRelease,
  ForkUpdateButton,
  check,
} from "./SettingsControls.jsx";
const sourceLabel = (item) =>
  item?.source === "user"
    ? t("settings.wuwaDx12.userSource")
    : item?.source === "managed"
      ? t("settings.wuwaDx12.bundledSource", {
          status: item.active
            ? t("common.status.enabled")
            : t("common.status.disabled"),
        })
      : t("settings.wuwaDx12.missingSource");
const sourceBadge = (item) =>
  item?.source === "user"
    ? "badge-info"
    : item?.source === "managed" && item.active
      ? "badge-success"
      : "";
const SOURCES = {
  reshade: "https://reshade.me/",
  addon: "https://github.com/lekarsenten/wwmi-dx12",
};

// Wuthering Waves' runtime card. On DX11 the game loads XXMI-Libs; on DX12 it loads the wwmi-dx12 add-on
// through ReShade instead, so the card switches between the two at its head and ReShade follows it.
// `dx11` renders the DX11 card and is absent while the MI folder cannot be read.
// `checkedTick` moves when the user asks the page for a check.
function WuwaRuntimeCard({ dx11, locked = false, checkedTick = 0 }) {
  const [data, setData] = React.useState(null);
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState("");
  const [notice, setNotice] = React.useState("");
  const alive = React.useRef(true),
    inFlight = React.useRef(false);
  // Every action ends on what the disk says, including one that failed part way.
  async function act(action) {
    if (inFlight.current) return;
    inFlight.current = true;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      if (action) {
        const result = check(await action());
        if (alive.current && result.message) setNotice(result.message);
      }
    } catch (e) {
      if (alive.current) setError(e.message);
    } finally {
      try {
        const result = check(await window.api.wuwaDx12Status());
        if (alive.current) setData(result);
      } catch (e) {
        if (alive.current) setError(e.message);
      }
      inFlight.current = false;
      if (alive.current) setBusy(false);
    }
  }
  React.useEffect(() => {
    alive.current = true;
    act();
    return () => {
      alive.current = false;
    };
  }, []);
  // The page's check asks upstream about the MI components; ReShade and the add-on are asked here.
  const seenTick = React.useRef(checkedTick);
  React.useEffect(() => {
    if (checkedTick === seenTick.current) return;
    seenTick.current = checkedTick;
    if (data?.enabled) act(() => window.api.wuwaDx12CheckUpdates());
  }, [checkedTick]);
  const toggle = (enabled) => act(() => window.api.wuwaDx12SetEnabled(enabled));
  const open = (url) => window.api.openExternalUrl(url);
  // Asks upstream first, so one press both finds and installs what is newer.
  const update = (key) =>
    act(async () => {
      const checked = check(await window.api.wuwaDx12CheckUpdates());
      if (checked.updates?.errors[key]) throw Error(checked.updates.errors[key]);
      return checked.updates?.components[key]?.updateAvailable
        ? window.api.wuwaDx12UpdateComponent(key)
        : checked;
    });
  const dx12 = !!data?.enabled;
  const switcher = (
    <BackendSwitch
      label={t("settings.wuwaDx12.backendLabel")}
      value={data ? (dx12 ? "dx12" : "dx11") : undefined}
      options={[
        { value: "dx11", label: "DX11", desc: t("settings.wuwaDx12.dx11Hint") },
        { value: "dx12", label: "DX12", desc: t("settings.wuwaDx12.dx12Hint") },
      ]}
      busy={busy}
      disabled={locked || !data}
      onChange={(next) => toggle(next === "dx12")}
    />
  );
  const said = (notice || error) && (
    <React.Fragment>
      {notice && (
        <Notice kind="success" role="status">
          {notice}
        </Notice>
      )}
      {error && (
        <Notice kind="danger" role="alert">
          {error}
        </Notice>
      )}
    </React.Fragment>
  );
  if (!dx12 && dx11 && (data || error))
    return dx11({ switcher, locked: locked || busy, children: said || null });
  // Nothing to list yet: the backend has not been read, or the MI folder is not set up.
  if (!dx12)
    return (
      <ComponentCard
        data-component="runtime"
        data-backend={data ? "dx11" : undefined}
        name="XXMI-Libs"
        tag={t("settings.mi.fork.runtime.tag")}
        description={t("settings.mi.fork.runtime.description")}
        actions={switcher}
      >
        {said || null}
      </ComponentCard>
    );
  // The add-on is what loads Mods on DX12, so it takes the runtime's place and carries the switch.
  function card(key, name) {
    const runtime = key === "addon";
    const source = data.sources[key];
    const info = data.updates?.components[key];
    const failed = data.updates?.errors[key];
    const managed = source?.source === "managed";
    const fork = runtime ? data.channel?.fork : null;
    const onFork = !!fork && data.channel.current === "fork";
    const release = forkRelease(fork && data.channel.forkUpdates, fork?.version);
    const useButton = (target) => (
      <Button
        small={true}
        data-action="use"
        disabled={busy || locked || !managed}
        aria-label={t("settings.versions.useNamed", {
          name,
          target: t(`settings.mi.fork.kinds.${target}`),
        })}
        onClick={() => act(() => window.api.wuwaDx12SetChannel(target))}
      >
        {t("settings.versions.use")}
      </Button>
    );
    const rows = [];
    if (source?.source === "user")
      rows.push(
        <VersionRow
          key="user"
          channel="user"
          name={t("settings.wuwaDx12.userSource")}
          inUse={true}
          local={t("settings.wuwaDx12.userComponentHint")}
          latest="—"
        />,
      );
    rows.push(
      <VersionRow
        key="official"
        channel="official"
        name={t(
          fork ? "settings.mi.fork.kinds.official" : "settings.versions.official",
        )}
        inUse={!!fork && managed && !onFork}
        local={
          (managed && !onFork ? source.version : info?.bundledVersion) ||
          source?.version
        }
        latest={info?.availableVersion}
        status={
          failed
            ? "error"
            : info?.updateAvailable
              ? "update"
              : info?.availableVersion
                ? "current"
                : undefined
        }
        actions={
          <React.Fragment>
            {onFork && useButton("official")}
            {/* Nothing to update once the check found this version current */}
            {(!info?.availableVersion || info.updateAvailable || failed) && (
              <Button
                small={true}
                data-action="update"
                primary={!!info?.updateAvailable}
                disabled={busy || locked}
                title={onFork ? t("settings.mi.fork.runtime.updateHint") : undefined}
                aria-label={t("settings.mi.fork.updateNamedOfficial", { name })}
                onClick={() => update(key)}
              >
                {t("settings.mi.update")}
              </Button>
            )}
          </React.Fragment>
        }
      />,
    );
    if (fork)
      rows.push(
        <VersionRow
          key="fork"
          channel="fork"
          name={t("settings.mi.fork.kinds.fork")}
          inUse={onFork}
          local={fork.version}
          build={fork.build}
          latest={release.latest}
          status={release.status}
          actions={
            <React.Fragment>
              {!onFork && useButton("fork")}
              {release.released && (
                <ForkUpdateButton
                  name={name}
                  disabled={busy || locked}
                  onClick={() => act(() => window.api.wuwaDx12UpdateFork())}
                />
              )}
            </React.Fragment>
          }
        />,
      );
    return (
      <ComponentCard
        key={key}
        data-component={runtime ? "runtime" : undefined}
        data-backend={runtime ? "dx12" : undefined}
        data-dx12-component={key}
        name={name}
        tag={runtime ? t("settings.wuwaDx12.runtimeTag") : undefined}
        description={t(`settings.wuwaDx12.${key}Description`)}
        badge={
          <span className={`badge ${sourceBadge(source)}`.trim()}>
            {sourceLabel(source)}
          </span>
        }
        actions={
          <React.Fragment>
            {runtime && switcher}
            <Button ghost={true} small={true} onClick={() => open(SOURCES[key])}>
              <Icon name="external" size={13} />
              {t(runtime ? "settings.mi.fork.source" : "settings.mi.source")}
            </Button>
            {runtime && (
              <Menu
                label={t("common.actions.more")}
                trigger={({ props }) => (
                  <button
                    type="button"
                    className="icon-btn icon-btn-sm"
                    title={t("common.actions.more")}
                    aria-label={t("common.actions.more")}
                    {...props}
                  >
                    <Icon name="more" size={15} strokeWidth={2.4} />
                  </button>
                )}
              >
                <MenuItem
                  icon={<Icon name="folder" size={15} />}
                  disabled={!data.paths.win64}
                  onClick={() => window.api.openPathInExplorer(data.paths.win64)}
                >
                  {t("settings.wuwaDx12.openGameDirectory")}
                </MenuItem>
              </Menu>
            )}
          </React.Fragment>
        }
        rows={rows}
      >
        {failed && (
          <p className="settings-error" role="status">
            {failed}
          </p>
        )}
        {runtime && (
          <Checks
            title={t(
              data.ready ? "settings.wuwaDx12.ready" : "settings.wuwaDx12.needsCheck",
            )}
            items={data.checks.map((item) => ({
              ...item,
              message:
                item.ok && ["wwmi", "addon"].includes(item.id)
                  ? t("settings.steam.detected")
                  : item.message,
            }))}
            actions={
              <React.Fragment>
                {!data.ready && (
                  <Button
                    small={true}
                    disabled={busy || locked}
                    onClick={() => toggle(true)}
                  >
                    {t("settings.wuwaDx12.installMissing")}
                  </Button>
                )}
                <Button small={true} ghost={true} disabled={busy} onClick={() => act()}>
                  {t("settings.wuwaDx12.detectAgain")}
                </Button>
              </React.Fragment>
            }
          />
        )}
        {runtime && data.updates?.errors.storage && (
          <Notice kind="danger" role="alert">
            {data.updates.errors.storage}
          </Notice>
        )}
        {runtime && said}
      </ComponentCard>
    );
  }
  return (
    <React.Fragment>
      {card("addon", "wwmi-dx12")}
      {card("reshade", "ReShade")}
    </React.Fragment>
  );
}
export { WuwaRuntimeCard };
