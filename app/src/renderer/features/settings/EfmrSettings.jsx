import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { useUpdateSource } from "../../hooks/useGameUpdates.js";
import { Icon } from "../../components/Icon.jsx";
import { Menu, MenuItem } from "../../components/Menu.jsx";
import { NativeCamera } from "./NativeCamera.jsx";
import { NativeOptions } from "./NativeOptions.jsx";
import { NativeRuntimeStatus } from "./NativeRuntimeStatus.jsx";
import { NativeUidSettings } from "./NativeUidSettings.jsx";
import {
  Button,
  Checks,
  ComponentCard,
  ForkUpdateButton,
  Notice,
  PageHead,
  PathControl,
  Row,
  Section,
  Switch,
  VersionRow,
  forkRelease,
} from "./SettingsControls.jsx";

const SOURCE = "https://github.com/QAQ-Revival/EFMR";
const text = (key, values) => t("settings.efmr." + key, values);

// EFMR, Endfield's native Vulkan Mod loader. The manager starts the game with it itself, without XXMI.
// `overview` switches, installs and updates it; `native` holds what the runtime reads at start and on F10.
function EfmrSettings({ part = "overview", game, notify }) {
  const source = useUpdateSource("efmr");
  return part === "native"
    ? <EfmrNative {...source} notify={notify} />
    : <EfmrOverview {...source} game={game} />;
}

function EfmrOverview({ data, busy, error, notice, run, updates, game }) {
  const loader = game?.modLoaders?.find((item) => item.id === "efmr");
  const other = game?.modLoaders?.find((item) => item.id === "efmi");
  const loading = !data && !error;
  const release = forkRelease(data?.nativeUpdates, data?.sources?.native?.version, data?.outdated ? "update" : "current");
  const open = (url) => window.api.openExternalUrl(url);
  return (
    <React.Fragment>
      <PageHead
        title="EFMR"
        description={text("summary")}
        actions={
          <Menu
            label={t("common.actions.more")}
            trigger={({ props }) => (
              <button
                type="button"
                className="icon-btn"
                title={t("common.actions.more")}
                aria-label={t("common.actions.more")}
                {...props}
              >
                <Icon name="more" size={16} strokeWidth={2.4} />
              </button>
            )}
          >
            <MenuItem icon={<Icon name="refresh" size={15} />} disabled={busy} onClick={() => run()}>
              {text("detectAgain")}
            </MenuItem>
            <MenuItem icon={<Icon name="external" size={15} />} onClick={() => open(SOURCE)}>
              {t("settings.mi.fork.source")}
            </MenuItem>
          </Menu>
        }
      />
      <Section id="efmr">
        {loader && (
          <Row
            title={t("settings.loaders.toggle", { loader: loader.label })}
            description={text("toggleDescription")}
            details={other && (
              <p className="settings-footnote">
                {t("settings.loaders.exclusive", { loader: loader.label, other: other.label })}
              </p>
            )}
          >
            <Switch
              label={`${game.shortName} ${loader.label}`}
              checked={loader.enabled}
              disabled={busy || !data?.installed}
              onChange={(enabled) =>
                run(
                  () => window.api.gameSetLoaderEnabled({ gameId: game.id, loaderId: loader.id, enabled }),
                  t(enabled ? "settings.loaders.enabled" : "settings.loaders.disabled", { loader: loader.label }),
                )
              }
            />
          </Row>
        )}
        {data && (!data.installed || data.outdated) && (
          <Row
            title={text(data.installed ? "repair" : "install")}
            description={text(data.installed ? "repairDescription" : "installDescription")}
          >
            <Button
              primary={true}
              data-action="install"
              disabled={busy}
              onClick={() => run(() => window.api.efmrInstall(), text("installed"))}
            >
              {text(data.installed ? "repairAction" : "installAction")}
            </Button>
          </Row>
        )}
        {data?.checks?.length > 0 && (
          <Checks
            title={text(data.checks.every((item) => item.ok) ? "ready" : "needsCheck")}
            items={data.checks}
            actions={
              <Button small={true} ghost={true} disabled={busy} onClick={() => run()}>
                {text("detectAgain")}
              </Button>
            }
          />
        )}
        {notice && <Notice kind="success" role="status">{notice}</Notice>}
        {error && <Notice kind="danger" role="alert">{error}</Notice>}
      </Section>
      <Section id="efmr-components" title={text("components")} plain>
        <ComponentCard
          data-component="efmr"
          name="EFMR"
          tag={text("tag")}
          description={text("description")}
          badge={
            data?.installed && (
              <span className={`badge ${data.enabled ? "badge-success" : ""}`.trim()}>
                {t(data.enabled ? "common.status.enabled" : data.current ? "common.status.disabled" : "settings.efmr.parked")}
              </span>
            )
          }
          rows={
            <VersionRow
              updateId="efmr"
              loading={loading}
              channel="native"
              name={text("build")}
              inUse={!!data?.enabled}
              local={data?.installed ? data.version : undefined}
              build={data?.installed && !data.outdated ? data.build : undefined}
              latest={release.latest}
              status={release.status}
              actions={
                release.released && data?.installed && (
                  <ForkUpdateButton
                    label={text("updateLabel")}
                    hint={text("updateHint")}
                    disabled={busy || updates.busy}
                    onClick={() =>
                      run(
                        () => window.api.efmrUpdate(),
                        (result) => text(result.applied ? "updated" : "downloaded", { version: result.updated }),
                      )
                    }
                  />
                )
              }
            />
          }
        >
          {data?.outdated && data.installed && <p className="settings-warning-text">{text("outdated")}</p>}
          {data?.nativeUpdates?.error && (
            <p className="settings-error" role="status">{data.nativeUpdates.error}</p>
          )}
        </ComponentCard>
      </Section>
      {data?.paths && (
        <Section id="efmr-paths" title={text("pathsTitle")}>
          <Row title={text("dataFolder")} hint={text("dataFolderHint")} path={true}>
            <PathControl label={text("dataFolder")} value={data.paths.root} disabled={busy} />
          </Row>
          <Row title={text("modsFolder")} hint={text("modsFolderHint")} path={true}>
            <PathControl label={text("modsFolder")} value={data.paths.mods} disabled={busy} />
          </Row>
        </Section>
      )}
    </React.Fragment>
  );
}

// What the native runtime reads at start and on F10. Saving is frequent and changes no layout, so results go to
// the toast.
function EfmrNative({ data, busy, error, notice, run, updates, notify }) {
  const loadError = updates.errors.efmr;
  React.useEffect(() => { if (notice) notify("success", notice); }, [notice, notify]);
  React.useEffect(() => { if (error && error !== loadError) notify("error", error); }, [error, loadError, notify]);
  const installed = !!data?.installed;
  return (
    <React.Fragment>
      <PageHead title={text("native.title")} description={text("native.summary")} />
      {!data && (loadError
        ? <Notice kind="danger" role="alert">{loadError}</Notice>
        : <div className="settings-state" role="status"><span className="spinner" />{t("settings.status.loading")}</div>)}
      {data && !installed && <Notice role="status">{text("native.notInstalled")}</Notice>}
      {installed && data.options && <NativeOptions settings={data.options} camera={data.camera} disabled={busy} run={run} />}
      {installed && data.camera && <NativeCamera settings={data.camera} disabled={busy} run={run} />}
      {installed && data.uid && <NativeUidSettings settings={data.uid} names={data.names} disabled={busy} run={run} />}
      {installed && !data.options && !data.uid && <Notice role="status">{text("native.unsupported")}</Notice>}
      {installed && <NativeRuntimeStatus key={data.version} disabled={busy} />}
    </React.Fragment>
  );
}

export { EfmrSettings };
