import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { useUpdateSource } from "../../hooks/useGameUpdates.js";
import { Icon } from "../../components/Icon.jsx";
import { Menu, MenuItem } from "../../components/Menu.jsx";
import { NativeCamera } from "./NativeCamera.jsx";
import { NativeOptions, hasNativeOptions } from "./NativeOptions.jsx";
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
  UpdateCheckActions,
  VersionRow,
  forkRelease,
} from "./SettingsControls.jsx";

const SOURCE = "https://github.com/QAQ-Revival/EFMR";
const text = (key, values) => t("settings.efmr." + key, values);

// EFMR, Endfield's native Vulkan Mod loader. The manager starts the game with it itself, without XXMI.
// `overview` switches, installs and updates it; the other parts are what the runtime reads at start and on a reload:
// `mods` how it draws Mods, `view` the squad and what the screen shows, `camera` the free camera. Keys have a page of
// their own (EfmrHotkeysSettings.jsx).
function EfmrSettings({ part = "overview", game, notify }) {
  const source = useUpdateSource("efmr");
  return part === "overview"
    ? <EfmrOverview {...source} game={game} notify={notify} />
    : <EfmrNative {...source} part={part} notify={notify} />;
}

function EfmrOverview({ data, busy, error, notice, run, updates, game, notify }) {
  const loader = game?.modLoaders?.find((item) => item.id === "efmr");
  const other = game?.modLoaders?.find((item) => item.id === "efmi");
  const loading = !data && !error;
  const release = forkRelease(data?.nativeUpdates, data?.sources?.native?.version, data?.outdated ? "update" : "current");
  const open = (url) => window.api.openExternalUrl(url);
  // A saved option says so in the toast, as on the pages that hold the other ones.
  const runOption = (action, done) =>
    run(async () => {
      const result = await action();
      if (result?.success) notify("success", done);
      return result;
    }, () => "");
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
      <Section id="efmr-components" title={text("components")} actions={<UpdateCheckActions />} plain>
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
      {data?.installed && (
        <NativeOptions page="overview" settings={data.options || {}} disabled={busy} run={runOption}>
          <NativeRuntimeStatus key={data.version} disabled={busy} />
        </NativeOptions>
      )}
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

// Saving is frequent and changes no layout, so results go to the toast.
function EfmrNative({ part, data, busy, error, notice, run, updates, notify }) {
  const loadError = updates.errors.efmr;
  React.useEffect(() => { if (notice) notify("success", notice); }, [notice, notify]);
  React.useEffect(() => { if (error && error !== loadError) notify("error", error); }, [error, loadError, notify]);
  const installed = !!data?.installed;
  const options = installed && part !== "camera" && hasNativeOptions(data.options, part);
  const supported = part === "camera" ? !!data?.camera : options || (part === "view" && !!data?.uid);
  return (
    <React.Fragment>
      <PageHead title={text("pages." + part)} description={text("pages." + part + "Summary")} />
      {!data && (loadError
        ? <Notice kind="danger" role="alert">{loadError}</Notice>
        : <div className="settings-state" role="status"><span className="spinner" />{t("settings.status.loading")}</div>)}
      {data && !installed && <Notice role="status">{text("native.notInstalled")}</Notice>}
      {installed && !supported && <Notice role="status">{text("native.unsupported")}</Notice>}
      {options && <NativeOptions page={part} settings={data.options} disabled={busy} run={run} />}
      {part === "view" && installed && data.uid && <NativeUidSettings settings={data.uid} names={data.names} disabled={busy} run={run} />}
      {part === "camera" && installed && data.camera && <NativeCamera settings={data.camera} disabled={busy} run={run} />}
    </React.Fragment>
  );
}

export { EfmrSettings };
