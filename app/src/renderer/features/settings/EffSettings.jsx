import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { useUpdateSource } from "../../hooks/useGameUpdates.js";
import { Icon } from "../../components/Icon.jsx";
import { Menu, MenuItem } from "../../components/Menu.jsx";
import {
  Button,
  Checks,
  ComponentCard,
  Dialog,
  Notice,
  PageHead,
  PathControl,
  Section,
  Row,
  Switch,
  VersionRow,
  forkRelease,
  ForkUpdateButton,
  forkUpdateNotice,
  UpdateCheckButton,
  lastChecked,
} from "./SettingsControls.jsx";
const UPSTREAM = "https://github.com/ssice-a/EFF";
const QAQR_FORK = "https://github.com/QAQ-Revival/EFF";
const MOD_MANAGER = "https://github.com/ssice-a/EFF-Mod-Manager";
// The EFF module of Endfield's settings. `overview` installs and switches it, `components` holds its versions;
// its Mods are on the Mods page with the character they belong to.
function EffSettings({ part = "overview" }) {
  const { data, error, run, busy, notice, updates: controller } = useUpdateSource("eff");
  const [uninstalling, setUninstalling] = React.useState(false);
  const loading = !data && !error;
  const open = (url) => window.api.openExternalUrl(url);
  const messages = (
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
  if (part === "components") {
    const updates = data?.updates;
    const channel = data?.installed ? data.channel : "off";
    const fork = data?.sources.fork;
    const release = forkRelease(data?.forkUpdates, fork?.version || fork?.build);
    const choose = (target) =>
      run(
        () => window.api.effSetChannel(target),
        t("settings.eff.switched", { target: t(`settings.mi.fork.kinds.${target}`) }),
      );
    const useButton = (target) =>
      data?.installed &&
      (target !== "official" || data.sources.official.externalData) &&
      channel !== target && (
        <Button
          small={true}
          data-action="use"
          disabled={busy}
          aria-label={t("settings.versions.useNamed", {
            name: "EFF",
            target: t(`settings.mi.fork.kinds.${target}`),
          })}
          onClick={() => choose(target)}
        >
          {t("settings.versions.use")}
        </Button>
      );
    return (
      <React.Fragment>
        <PageHead
          title={t("settings.game.componentsTitle", { name: "EFF" })}
          description={lastChecked(controller.state)}
          actions={<UpdateCheckButton />}
        />
          <Section id="eff-components" plain>
            <ComponentCard
              data-eff-component="runtime"
              name="EFF"
              tag={t("settings.eff.runtimeTag")}
              description={t("settings.eff.runtimeDescription")}
              badge={
                data && <span className={`badge ${data.enabled ? "badge-success" : ""}`.trim()}>
                  {t(
                    !data.installed
                      ? "settings.mi.notInstalled"
                      : data.enabled
                        ? "common.status.enabled"
                        : "settings.eff.kinds.off",
                  )}
                </span>
              }
              actions={
                <Button ghost={true} small={true} onClick={() => open(fork ? QAQR_FORK : UPSTREAM)}>
                  <Icon name="external" size={13} />
                  {t("settings.mi.fork.source")}
                </Button>
              }
              rows={
                <React.Fragment>
                  {channel === "other" && (
                    <VersionRow
                      channel="other"
                      name={t("settings.eff.kinds.other")}
                      inUse={true}
                      local={data.version}
                      latest="—"
                    />
                  )}
                  <VersionRow
                    updateId="eff-official"
                    loading={loading}
                    channel="official"
                    name={t("settings.mi.fork.kinds.official")}
                    inUse={channel === "official"}
                    local={channel === "official" ? data.version : data?.sources.official.version}
                    latest={updates?.available}
                    status={
                      updates?.error
                        ? "error"
                        : updates?.updateAvailable
                          ? "update"
                          : updates?.available
                            ? "current"
                            : undefined
                    }
                    actions={
                      <React.Fragment>
                        {useButton("official")}
                        {updates?.updateAvailable && (
                          <Button
                            small={true}
                            data-action="update"
                            primary={!!updates?.updateAvailable}
                            disabled={busy}
                            aria-label={t("settings.eff.updateAria")}
                            onClick={() => run(() => window.api.effUpdate())}
                          >
                            {t("settings.mi.update")}
                          </Button>
                        )}
                      </React.Fragment>
                    }
                  />
                  {(fork || loading || release.released) && (
                    <VersionRow
                      updateId="eff-fork"
                      loading={loading}
                      channel="fork"
                      name={t("settings.mi.fork.kinds.fork")}
                      inUse={channel === "fork"}
                      local={fork?.version || fork?.build}
                      build={fork?.version ? fork.build : undefined}
                      latest={release.latest}
                      status={release.status}
                      actions={
                        <React.Fragment>
                          {useButton("fork")}
                          {release.released && (
                            <ForkUpdateButton
                              name="EFF"
                              disabled={busy}
                              onClick={() =>
                                run(
                                  () => window.api.effUpdateFork(),
                                  (result) => forkUpdateNotice("EFF", result),
                                )
                              }
                            />
                          )}
                        </React.Fragment>
                      }
                    />
                  )}
                </React.Fragment>
              }
            >
              {data && !data.sources.official.externalData && <p className="settings-footnote">{t("settings.eff.externalRequired")}</p>}
              {data && !fork && <p className="settings-warning-text">{t("settings.eff.forkMissing")}</p>}
              {updates?.error && (
                <p className="settings-error" role="status">
                  {updates.error}
                </p>
              )}
            </ComponentCard>
            {messages}
          </Section>
      </React.Fragment>
    );
  }
  const unassigned = data?.unassignedMods || [];
  const issues = (data?.checks || []).filter(
    (item) => !item.ok && item.id !== "backend",
  );
  return (
    <React.Fragment>
      <PageHead
        title="EFF"
        description={t("settings.eff.summary")}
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
            <MenuItem
              icon={<Icon name="refresh" size={15} />}
              disabled={busy}
              onClick={() => run()}
            >
              {t("settings.eff.detectAgain")}
            </MenuItem>
            <MenuItem
              icon={<Icon name="folder" size={15} />}
              disabled={busy || !data?.paths.plugin}
              onClick={() => window.api.openPathInExplorer(data.paths.plugin)}
            >
              {t("settings.eff.openGameDirectory")}
            </MenuItem>
            <MenuItem icon={<Icon name="external" size={15} />} onClick={() => open(UPSTREAM)}>
              {t("settings.eff.upstreamInfo")}
            </MenuItem>
            <MenuItem icon={<Icon name="external" size={15} />} onClick={() => open(MOD_MANAGER)}>
              {t("settings.eff.modManager")}
            </MenuItem>
            <MenuItem
              icon={<Icon name="trash" size={15} />}
              disabled={busy || !data?.installed}
              onClick={() => setUninstalling(true)}
            >
              {t("settings.eff.uninstall")}
            </MenuItem>
          </Menu>
        }
      />
      <Section id="eff">
        {data?.installed ? (
          <Row title={t("settings.eff.toggle")} description={t("settings.eff.description")}>
            <Switch
              label={t("settings.eff.toggleLabel")}
              checked={!!data.enabled}
              disabled={busy}
              onChange={(enabled) =>
                run(
                  () => window.api.effSetEnabled(enabled),
                  t(enabled ? "settings.eff.enabled" : "settings.eff.disabled"),
                )
              }
            />
          </Row>
        ) : (
          <Row title={t("settings.eff.install")} description={t("settings.eff.installDescription")}>
            <Button
              primary={true}
              data-action="install"
              disabled={busy || !data || !data.paths.game}
              onClick={() => run(() => window.api.effSetInstalled(true), t("settings.eff.installed"))}
            >
              {t("settings.eff.installAction")}
            </Button>
          </Row>
        )}
        {issues.length > 0 && (
          <Checks
            title={t("settings.eff.needsCheck")}
            items={issues}
            actions={
              <Button small={true} ghost={true} disabled={busy} onClick={() => run()}>
                {t("settings.eff.detectAgain")}
              </Button>
            }
          />
        )}
        {messages}
      </Section>
      {data?.installed && (
        <Section id="eff-options" title={t("settings.eff.optionsTitle")}>
          <Row title={t("settings.eff.menuOnly")} description={t("settings.eff.menuOnlyHint")}>
            <Switch
              data-eff-option="menu_only"
              label={t("settings.eff.menuOnly")}
              checked={!!data.menuOnly}
              disabled={busy}
              onChange={(enabled) => run(() => window.api.effSetMenuOnly(enabled), t("settings.eff.optionSaved"))}
            />
          </Row>
        </Section>
      )}
      {data && (
        <Section id="eff-paths" title={t("settings.eff.pathsTitle")}>
          <Row title={t("settings.eff.modsFolder")} hint={t("settings.eff.modsFolderHint")} path={true}>
            <PathControl label={t("settings.eff.modsFolder")} value={data.paths.mods} disabled={busy} />
          </Row>
          {unassigned.length > 0 && (
            <Notice kind="warning" role="status">
              {t("settings.eff.unassigned", { count: unassigned.length, names: unassigned.join("、") })}
            </Notice>
          )}
        </Section>
      )}
      {uninstalling && (
        <Dialog
          title={t("settings.eff.uninstallTitle")}
          description={t("settings.eff.uninstallDescription")}
          onClose={() => setUninstalling(false)}
          actions={
            <React.Fragment>
              <Button onClick={() => setUninstalling(false)}>{t("common.actions.cancel")}</Button>
              <Button
                danger={true}
                onClick={() => {
                  setUninstalling(false);
                  run(() => window.api.effSetInstalled(false), t("settings.eff.uninstalled"));
                }}
              >
                {t("settings.eff.uninstall")}
              </Button>
            </React.Fragment>
          }
        >
          {data?.otherPlugins.length > 0 && (
            <p className="settings-warning-text">
              {t("settings.eff.uninstallOthers", { names: data.otherPlugins.join("、") })}
            </p>
          )}
        </Dialog>
      )}
    </React.Fragment>
  );
}
export { EffSettings };
