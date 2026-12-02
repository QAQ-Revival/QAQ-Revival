import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { Icon } from "../../components/Icon.jsx";
import { Menu, MenuItem } from "../../components/Menu.jsx";
import {
  BackendSwitch,
  Button,
  Checks,
  ComponentCard,
  Dialog,
  Notice,
  VersionRow,
  forkRelease,
  ForkUpdateButton,
  forkUpdateNotice,
  check,
} from "./SettingsControls.jsx";
const QAQR_FORK = "https://github.com/QAQ-Revival/XXMI-Libs-Vulkan";
const UPSTREAM = "https://github.com/myparsleycat/XXMI-Libs-Package-Forked";

// Endfield's XXMI-Libs card. DX11 and Vulkan are builds of the same d3d11.dll, so the card switches
// between them at its head and lists the variants of the one on disk.
// `dx11` renders the DX11 card and is absent while the MI folder cannot be read; `dx11Kind` is what
// that side last found on disk. `checkedTick` moves when the user asks the page for a check.
function EfmiRuntimeCard({ dx11, dx11Kind, locked = false, checkedTick = 0 }) {
  const [data, setData] = React.useState(null);
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState("");
  const [notice, setNotice] = React.useState("");
  const [confirming, setConfirming] = React.useState(false);
  const alive = React.useRef(true),
    inFlight = React.useRef(false);
  async function refresh() {
    const result = check(await window.api.efmiVulkanStatus());
    if (alive.current) setData(result);
  }
  // Every action ends on what the disk says, including one that failed part way.
  async function run(action, done) {
    if (inFlight.current) return;
    inFlight.current = true;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      if (action) {
        const result = check(await action());
        if (alive.current && done) setNotice(typeof done === "function" ? done(result) : done);
      }
    } catch (e) {
      if (alive.current) setError(e.message);
    } finally {
      try {
        await refresh();
      } catch (e) {
        if (alive.current) setError(e.message);
      }
      inFlight.current = false;
      if (alive.current) setBusy(false);
    }
  }
  React.useEffect(() => {
    alive.current = true;
    run();
    const off = window.api.onXxmiChanged(() => {
      if (!inFlight.current) refresh().catch(() => {});
    });
    return () => {
      alive.current = false;
      off();
    };
  }, []);
  // The page's check asks upstream about the MI components; the Vulkan packages are asked here.
  const seenTick = React.useRef(checkedTick);
  React.useEffect(() => {
    if (checkedTick === seenTick.current) return;
    seenTick.current = checkedTick;
    if (data?.enabled) run(() => window.api.efmiVulkanCheckUpdates());
  }, [checkedTick]);
  function toggle(enabled, confirmed = false) {
    if (enabled && data?.confirmReplace && !confirmed) {
      setConfirming(true);
      return;
    }
    setConfirming(false);
    run(
      () => window.api.efmiVulkanSetEnabled({ enabled, confirmed }),
      t(enabled ? "settings.efmiVulkan.enabled" : "settings.efmiVulkan.disabled"),
    );
  }
  // Until the Vulkan side has answered, the DX11 side knows which build is on disk.
  const vulkan = data ? data.enabled : dx11Kind === "vulkan";
  const switcher = (
    <BackendSwitch
      label={t("settings.efmiVulkan.backendLabel")}
      value={data || dx11Kind ? (vulkan ? "vulkan" : "dx11") : undefined}
      options={[
        { value: "dx11", label: "DX11", desc: t("settings.efmiVulkan.dx11Hint") },
        { value: "vulkan", label: "Vulkan", desc: t("settings.efmiVulkan.vulkanHint") },
      ]}
      busy={busy}
      disabled={locked || !data}
      onChange={(next) => toggle(next === "vulkan")}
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
  const dialog = confirming && (
    <Dialog
      title={t("settings.efmiVulkan.confirmTitle")}
      description={t("settings.efmiVulkan.confirmDescription")}
      onClose={() => setConfirming(false)}
      actions={
        <React.Fragment>
          <Button onClick={() => setConfirming(false)}>
            {t("common.actions.cancel")}
          </Button>
          <Button danger={true} onClick={() => toggle(true, true)}>
            {t("settings.efmiVulkan.confirmAction")}
          </Button>
        </React.Fragment>
      }
    />
  );
  if (!vulkan && dx11 && dx11Kind !== "vulkan")
    return (
      <React.Fragment>
        {dx11({ switcher, locked: locked || busy, children: said || null })}
        {dialog}
      </React.Fragment>
    );
  // Nothing to list yet: one side has not been read, or the MI folder is not set up.
  if (!vulkan || !data)
    return (
      <React.Fragment>
        <ComponentCard
          data-component="runtime"
          data-backend={data || dx11Kind ? (vulkan ? "vulkan" : "dx11") : undefined}
          name="XXMI-Libs"
          tag={t("settings.mi.fork.runtime.tag")}
          description={t("settings.mi.fork.runtime.description")}
          actions={switcher}
        >
          {said || null}
        </ComponentCard>
        {dialog}
      </React.Fragment>
    );
  const updates = data.updates;
  const channel = data.channel;
  const fork = data.sources.fork;
  const release = forkRelease(
    data.forkUpdates,
    fork?.version || fork?.build,
    channel === "outdated" ? "update" : "current",
  );
  const open = (url) => window.api.openExternalUrl(url);
  const choose = (target) =>
    run(
      () => window.api.efmiVulkanSetChannel(target),
      t(
        channel === "outdated" && target === "fork"
          ? "settings.versions.forkUpdated"
          : "settings.efmiVulkan.switched",
        { name: "XXMI-Libs", target: t(`settings.efmiVulkan.${target}`) },
      ),
    );
  const useButton = (target) =>
    channel !== target && (
      <Button
        small={true}
        data-action="use"
        disabled={busy || locked}
        aria-label={t("settings.versions.useNamed", {
          name: "XXMI-Libs",
          target: t(`settings.mi.fork.kinds.${target}`),
        })}
        onClick={() => choose(target)}
      >
        {t("settings.versions.use")}
      </Button>
    );
  return (
    <React.Fragment>
      <ComponentCard
        data-component="runtime"
        data-backend="vulkan"
        name="XXMI-Libs"
        tag={t("settings.efmiVulkan.runtimeTag")}
        description={t("settings.efmiVulkan.runtimeDescription")}
        actions={
          <React.Fragment>
            {switcher}
            <Button ghost={true} small={true} onClick={() => open(QAQR_FORK)}>
              <Icon name="external" size={13} />
              {t("settings.mi.fork.source")}
            </Button>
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
                onClick={() => run()}
              >
                {t("settings.efmiVulkan.detectAgain")}
              </MenuItem>
              <MenuItem
                icon={<Icon name="folder" size={15} />}
                disabled={!data.paths.mi}
                onClick={() => window.api.openPathInExplorer(data.paths.mi)}
              >
                {t("settings.efmiVulkan.openMiDirectory")}
              </MenuItem>
              <MenuItem
                icon={<Icon name="external" size={15} />}
                onClick={() => open(UPSTREAM)}
              >
                {t("settings.efmiVulkan.upstreamInfo")}
              </MenuItem>
            </Menu>
          </React.Fragment>
        }
        rows={
          <React.Fragment>
            {channel === "other" && (
              <VersionRow
                channel="other"
                name={t("settings.efmiVulkan.kinds.other")}
                inUse={true}
                latest="—"
              />
            )}
            <VersionRow
              channel="official"
              name={t("settings.mi.fork.kinds.official")}
              inUse={channel === "official"}
              local={data.sources.official.version}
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
                  {/* Nothing to update once the check found this version current */}
                  {(!updates?.available || updates.updateAvailable || updates.error) && <Button
                    small={true}
                    data-action="update"
                    primary={!!updates?.updateAvailable}
                    disabled={busy || locked}
                    title={
                      channel === "fork"
                        ? t("settings.mi.fork.runtime.updateHint")
                        : undefined
                    }
                    aria-label={t("settings.efmiVulkan.updateAria")}
                    onClick={() =>
                      run(async () => {
                        const checked = check(
                          await window.api.efmiVulkanCheckUpdates(),
                        );
                        if (checked.updates?.error)
                          throw Error(checked.updates.error);
                        return checked.updates?.updateAvailable
                          ? window.api.efmiVulkanUpdate()
                          : checked;
                      })
                    }
                  >
                    {t("settings.mi.update")}
                  </Button>}
                </React.Fragment>
              }
            />
            {fork && (
              <VersionRow
                channel="fork"
                name={t("settings.mi.fork.kinds.fork")}
                inUse={["fork", "outdated"].includes(channel)}
                local={
                  channel === "outdated"
                    ? t("settings.efmiVulkan.kinds.outdated")
                    : fork.version || fork.build
                }
                build={
                  channel === "outdated" || !fork.version ? undefined : fork.build
                }
                latest={release.latest}
                status={release.status}
                actions={
                  release.released ? (
                    <React.Fragment>
                      {channel !== "outdated" && useButton("fork")}
                      <ForkUpdateButton
                        name="XXMI-Libs"
                        disabled={busy || locked}
                        onClick={() =>
                          run(
                            () => window.api.efmiVulkanUpdateFork(),
                            (result) => forkUpdateNotice("XXMI-Libs", result),
                          )
                        }
                      />
                    </React.Fragment>
                  ) : channel === "outdated" ? (
                    <Button
                      small={true}
                      data-action="update"
                      primary={true}
                      disabled={busy || locked}
                      title={t("settings.versions.updateForkHint")}
                      aria-label={t("settings.versions.updateNamedFork", {
                        name: "XXMI-Libs",
                      })}
                      onClick={() => choose("fork")}
                    >
                      {t("settings.mi.update")}
                    </Button>
                  ) : (
                    useButton("fork")
                  )
                }
              />
            )}
          </React.Fragment>
        }
      >
        {!fork && (
          <p className="settings-warning-text">
            {t("settings.efmiVulkan.forkMissing")}
          </p>
        )}
        {updates?.error && (
          <p className="settings-error" role="status">
            {updates.error}
          </p>
        )}
        {data.checks.some((item) => !item.ok) && (
          <Checks
            title={t("settings.efmiVulkan.needsCheck")}
            items={data.checks.filter((item) => !item.ok)}
            actions={
              <Button small={true} ghost={true} disabled={busy} onClick={() => run()}>
                {t("settings.efmiVulkan.detectAgain")}
              </Button>
            }
          />
        )}
        {said}
      </ComponentCard>
      {dialog}
    </React.Fragment>
  );
}
export { EfmiRuntimeCard };
