import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { useUpdateSource } from "../../hooks/useGameUpdates.js";
import { Icon } from "../../components/Icon.jsx";
import { Menu, MenuItem } from "../../components/Menu.jsx";
import { NativeUidSettings } from "./NativeUidSettings.jsx";
import { NativeOptions } from "./NativeOptions.jsx";
import { NativeRuntimeStatus } from "./NativeRuntimeStatus.jsx";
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
} from "./SettingsControls.jsx";
const QAQR_FORK = "https://github.com/QAQ-Revival/XXMI-Libs-Vulkan";
const NATIVE_SOURCE = "https://github.com/QAQ-Revival/EF-Vulkan-Libs";
const UPSTREAM = "https://github.com/myparsleycat/XXMI-Libs-Package-Forked";

// All three backends use the same importer slot. Browsing the inactive build only
// exposes its package updates. Applying it goes through the existing checks.
function EfmiRuntimeCard({ dx11, locked }) {
  const { data, busy, error, notice, run, updates: controller } = useUpdateSource("vulkan");
  const [confirming, setConfirming] = React.useState(false);
  const preview = controller.backend !== controller.activeBackend;
  const native = controller.backend === "vulkan-native";
  const checks = native ? data?.nativeChecks : data?.bridgeChecks;
  function toggle(backend, confirmed = false) {
    if (backend !== "dx11" && data?.confirmReplace && !confirmed) {
      setConfirming(backend);
      return;
    }
    setConfirming(false);
    run(
      () => window.api.efmiSetBackend({ backend, confirmed }),
      t("settings.efmiVulkan.switched", { target: { dx11: "DX11", vulkan: "Vulkan over DX12", "vulkan-native": "Vulkan" }[backend] }),
    );
  }
  const switcher = (
    <BackendSwitch
      label={t("settings.efmiVulkan.backendLabel")}
      options={[
        { value: "dx11", label: "DX11", desc: t("settings.efmiVulkan.dx11Hint") },
        { value: "vulkan", label: "Vulkan over DX12", desc: t("settings.efmiVulkan.vulkanHint") },
        { value: "vulkan-native", label: "Vulkan", desc: t("settings.efmiVulkan.nativeHint") },
      ]}
      disabled={locked || !data || (native && (!data.sources.native || checks?.some(item => item.id === "gpu" && !item.ok)))}
      onApply={toggle}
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
          <Button danger={true} onClick={() => toggle(confirming, true)}>
            {t("settings.efmiVulkan.confirmAction")}
          </Button>
        </React.Fragment>
      }
    />
  );
  if (controller.backend === "dx11")
    return (
      <React.Fragment>
        {dx11({ switcher, preview, locked: locked || !data, children: said || null })}
        {dialog}
      </React.Fragment>
    );
  const loading = !data && !error;
  const nativeBuild = data?.sources.native;
  const nativeRelease = forkRelease(data?.nativeUpdates, nativeBuild?.version, data?.nativeOutdated ? "update" : "current");
  const updates = data?.updates;
  const channel = data?.channel;
  const fork = data?.sources.fork;
  const release = forkRelease(
    data?.forkUpdates,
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
    data && !preview && channel !== target && (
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
        data-backend={controller.backend}
        name={native ? "EF-Vulkan-Libs" : "XXMI-Libs"}
        tag={t(native ? "settings.efmiVulkan.nativeTag" : "settings.efmiVulkan.runtimeTag")}
        description={t(native ? "settings.efmiVulkan.nativeDescription" : "settings.efmiVulkan.runtimeDescription")}
        actions={
          <React.Fragment>
            {switcher}
            <Button ghost={true} small={true} onClick={() => open(native ? NATIVE_SOURCE : QAQR_FORK)}>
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
                disabled={!data?.paths.mi}
                onClick={() => window.api.openPathInExplorer(data.paths.mi)}
              >
                {t("settings.efmiVulkan.openMiDirectory")}
              </MenuItem>
              {!native && <MenuItem
                icon={<Icon name="external" size={15} />}
                onClick={() => open(UPSTREAM)}
              >
                {t("settings.efmiVulkan.upstreamInfo")}
              </MenuItem>}
            </Menu>
          </React.Fragment>
        }
        rows={native ? (
          <VersionRow
            updateId="ef-vulkan-libs"
            loading={loading}
            channel="native"
            name={t("settings.efmiVulkan.nativeRow")}
            inUse={!preview}
            local={data?.nativeVersion || (data?.nativeOutdated ? t("settings.efmiVulkan.olderNative") : nativeBuild?.version)}
            build={data?.nativeOutdated ? undefined : nativeBuild?.build}
            latest={nativeRelease.latest}
            status={nativeRelease.status}
            actions={(nativeRelease.released || data?.nativeOutdated) && (
              <Button small primary data-action="update" disabled={busy || locked}
                onClick={() => run(() => window.api.efmiVulkanUpdateNative(), (result) =>
                  t(result.applied ? "settings.efmiVulkan.nativeUpdated" : "settings.efmiVulkan.nativeDownloaded"))}>
                {t("settings.mi.update")}
              </Button>
            )}
          />
        ) : (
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
              updateId="vulkan-official"
              loading={loading}
              channel="official"
              name={t("settings.mi.fork.kinds.official")}
              inUse={channel === "official"}
              local={data?.sources.official.version}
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
                  {updates?.updateAvailable && <Button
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
                    onClick={() => run(() => window.api.efmiVulkanUpdate())}
                  >
                    {t("settings.mi.update")}
                  </Button>}
                </React.Fragment>
              }
            />
            {(fork || loading || release.released) && (
              <VersionRow
                updateId="vulkan-fork"
                loading={loading}
                channel="fork"
                name={t("settings.mi.fork.kinds.fork")}
                inUse={["fork", "outdated"].includes(channel)}
                local={
                  channel === "outdated"
                    ? t("settings.efmiVulkan.kinds.outdated")
                    : fork?.version || fork?.build
                }
                build={
                  channel === "outdated" || !fork?.version ? undefined : fork.build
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
        )}
      >
        {native && !preview && data?.options && (
          <NativeOptions settings={data.options} disabled={busy || locked} run={run} />
        )}
        {native && !preview && data?.uid && (
          <NativeUidSettings settings={data.uid} names={data.names} disabled={busy || locked} run={run} />
        )}
        {native && !preview && data?.backend === "vulkan-native" && (
          <NativeRuntimeStatus key={data.nativeVersion} disabled={busy || locked} />
        )}
        {native && data && !nativeBuild && <p className="settings-warning-text">{t("backend.efmiVulkan.nativeMissing")}</p>}
        {!native && data && !fork && (
          <p className="settings-warning-text">
            {t("settings.efmiVulkan.forkMissing")}
          </p>
        )}
        {(native ? data?.nativeUpdates?.error : updates?.error) && (
          <p className="settings-error" role="status">
            {native ? data.nativeUpdates.error : updates.error}
          </p>
        )}
        {checks?.some((item) => !item.ok) && (
          <Checks
            title={t("settings.efmiVulkan.needsCheck")}
            items={checks.filter((item) => !item.ok)}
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
