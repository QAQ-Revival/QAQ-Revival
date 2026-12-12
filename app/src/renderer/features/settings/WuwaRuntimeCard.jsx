import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { useUpdateSource } from "../../hooks/useGameUpdates.js";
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
function WuwaRuntimeCard({ dx11, locked }) {
  const { data, busy, error, notice, run: act, updates } = useUpdateSource("dx12");
  const toggle = (enabled) => act(() => window.api.wuwaDx12SetEnabled(enabled));
  const open = (url) => window.api.openExternalUrl(url);
  const preview = updates.backend !== updates.activeBackend;
  const loading = !data && !error;
  const switcher = (
    <BackendSwitch
      label={t("settings.wuwaDx12.backendLabel")}
      options={[
        { value: "dx11", label: "DX11", desc: t("settings.wuwaDx12.dx11Hint") },
        { value: "dx12", label: "DX12", desc: t("settings.wuwaDx12.dx12Hint") },
      ]}
      disabled={locked || !data}
      onApply={(next) => toggle(next === "dx12")}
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
  if (updates.backend === "dx11")
    return dx11({ switcher, preview, locked: locked || !data, children: said || null });
  // The add-on is what loads Mods on DX12, so it takes the runtime's place and carries the switch.
  function card(key, name) {
    const runtime = key === "addon";
    const source = data?.sources[key];
    const info = data?.updates?.components[key];
    const failed = data?.updates?.errors[key];
    const managed = source?.source === "managed";
    const fork = runtime ? data?.channel?.fork : null;
    const onFork = !!fork && data.channel.current === "fork";
    const release = forkRelease(runtime && data?.channel?.forkUpdates, fork?.version);
    const useButton = (target) => !preview && (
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
          inUse={!preview}
          local={t("settings.wuwaDx12.userComponentHint")}
          latest="—"
        />,
      );
    rows.push(
      <VersionRow
        key="official"
        updateId={key + "-official"}
        loading={loading}
        channel="official"
        name={t(
          runtime ? "settings.mi.fork.kinds.official" : "settings.versions.official",
        )}
        inUse={!preview && !!fork && managed && !onFork}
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
            {info?.updateAvailable && (
              <Button
                small={true}
                data-action="update"
                primary={!!info?.updateAvailable}
                disabled={busy || locked}
                title={onFork ? t("settings.mi.fork.runtime.updateHint") : undefined}
                aria-label={t("settings.mi.fork.updateNamedOfficial", { name })}
                onClick={() => act(() => window.api.wuwaDx12UpdateComponent(key))}
              >
                {t("settings.mi.update")}
              </Button>
            )}
          </React.Fragment>
        }
      />,
    );
    if (fork || (runtime && loading) || release.released)
      rows.push(
        <VersionRow
          key="fork"
          updateId="addon-fork"
          loading={loading}
          channel="fork"
          name={t("settings.mi.fork.kinds.fork")}
          inUse={!preview && onFork}
          local={fork?.version}
          build={fork?.build}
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
          source && <span className={`badge ${sourceBadge(source)}`.trim()}>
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
                  icon={<Icon name="refresh" size={15} />}
                  disabled={busy}
                  onClick={() => act()}
                >
                  {t("settings.wuwaDx12.detectAgain")}
                </MenuItem>
                <MenuItem
                  icon={<Icon name="folder" size={15} />}
                  disabled={!data?.paths.win64}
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
        {runtime && data && !preview && !data.ready && (
          <Checks
            title={t("settings.wuwaDx12.needsCheck")}
            items={data.checks.filter((item) => !item.ok)}
            actions={
              <React.Fragment>
                <Button
                  small={true}
                  disabled={busy || locked}
                  onClick={() => toggle(true)}
                >
                  {t("settings.wuwaDx12.installMissing")}
                </Button>
                <Button small={true} ghost={true} disabled={busy} onClick={() => act()}>
                  {t("settings.wuwaDx12.detectAgain")}
                </Button>
              </React.Fragment>
            }
          />
        )}
        {runtime && data?.updates?.errors.storage && (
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
