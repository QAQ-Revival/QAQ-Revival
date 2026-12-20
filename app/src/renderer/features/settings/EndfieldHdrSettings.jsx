import React from "react";
import { useUpdateSource } from "../../hooks/useGameUpdates.js";
import { t } from "../../../shared/i18n/index.mjs";
import {
  Button,
  Checks,
  Choices,
  ComponentCard,
  Notice,
  PageHead,
  Range,
  Row,
  Section,
  Switch,
  VersionRow,
  forkRelease,
  ForkUpdateButton,
  UpdateCheckButton,
} from "./SettingsControls.jsx";

const text = (key, values) => t("settings.endfieldHdr." + key, values);

// What the EFMR log says about the last swapchain. Missing for runtimes or logs without the line.
function useLastRun(ready, mode) {
  const [hdr, setHdr] = React.useState(null);
  React.useEffect(() => {
    if (!ready) {
      setHdr(null);
      return undefined;
    }
    let current = true;
    window.api.efmrRuntime().then(
      (result) => { if (current) setHdr(result?.success ? result.runtime?.hdr || null : null); },
      () => { if (current) setHdr(null); },
    );
    return () => { current = false; };
  }, [ready, mode]);
  if (!hdr) return null;
  if (hdr.state === "on") return hdr.peak ? text("lastRunOn", { peak: hdr.peak }) : text("lastRunOnDefault");
  return text("lastRunOff", { reason: text("lastRunReasons." + hdr.reason) });
}

function VulkanTuning({ settings, disabled, run }) {
  const save = (change) => run(() => window.api.endfieldHdrSetVulkan(change), text("tuningSaved"));
  const nits = text("nits");
  return (
    <Section id="endfield-hdr-vulkan" title={text("vulkanTuning")} description={text("vulkanTuningHint")}>
      {settings.ui_white === undefined ? (
        <Row title={text("paperWhite")} description={text("paperWhiteHint")}>
          <Range label={text("paperWhite")} value={settings.paper_white} min={80} max={500}
            suffix={nits} disabled={disabled} onChange={(value) => save({ paper_white: value })} />
        </Row>
      ) : [["paper_white", "sceneWhite"], ["ui_white", "uiWhite"]].map(([field, label]) => (
        <Row key={field} title={text(label)} description={text(label + "Hint")}>
          <Choices label={text(label)} value={settings[field] === "auto" ? "auto" : "manual"} disabled={disabled}
            options={[{ value: "auto", label: text("peakAuto") }, { value: "manual", label: text("peakManual") }]}
            onChange={(value) => save({ [field]: value === "auto" ? "auto" : (typeof settings.paper_white === "number" ? settings.paper_white : 280) })} />
          {settings[field] !== "auto" && (
            <Range label={text(label)} value={settings[field]} min={80} max={500}
              suffix={nits} disabled={disabled} onChange={(value) => save({ [field]: value })} />
          )}
        </Row>
      ))}
      <Row title={text("peak")} description={text("peakHint")}>
        <Choices label={text("peak")} value={settings.peak === "auto" ? "auto" : "manual"} disabled={disabled}
          options={[{ value: "auto", label: text("peakAuto") }, { value: "manual", label: text("peakManual") }]}
          onChange={(value) => value !== (settings.peak === "auto" ? "auto" : "manual") && save({ peak: value === "auto" ? "auto" : 1000 })} />
        {settings.peak !== "auto" && (
          <Range label={text("peak")} value={settings.peak} min={400} max={10000}
            suffix={nits} disabled={disabled} onChange={(value) => save({ peak: value })} />
        )}
      </Row>
      <Row title={text("highlights")} description={text("highlightsHint")}>
        <Range label={text("highlights")} value={settings.highlights} min={0} max={2} step={0.05}
          suffix="×" disabled={disabled} onChange={(value) => save({ highlights: value })} />
      </Row>
      <Row title={text("curve")} description={text("curveHint")}>
        <Choices label={text("curve")} value={settings.curve} disabled={disabled}
          options={[{ value: "gamma22", label: "Gamma 2.2" }, { value: "srgb", label: "sRGB" }]}
          onChange={(value) => value !== settings.curve && save({ curve: value })} />
      </Row>
    </Section>
  );
}

// EFMR's native HDR and RenoDX for EFMI on DX11. Each applies only while its loader is the current one.
function EndfieldHdrSettings({ primaryLoader }) {
  const { data, error, busy, notice, run, updates } = useUpdateSource("hdr");
  const choose = (mode) => run(() => window.api.endfieldHdrSetMode(mode), text("saved"));
  const release = forkRelease(data?.forkUpdates, data?.available?.version);
  const vulkanHdr = data?.vulkanHdr;
  const dx11 = !data?.backend || data.backend === "dx11";
  const lastRun = useLastRun(!!vulkanHdr?.ready, data?.mode);
  // Each unavailable method names what it is missing.
  const vulkanDescription = text(!data || vulkanHdr?.ready ? "vulkanDescription" : "vulkanNeedsEfmr");
  // A chosen method stays saved while the other loader is current, but that launch does not use it.
  const idle = (mode) =>
    data?.[mode] && primaryLoader === (mode === "vulkan" ? "efmi" : "efmr") && (
      <p className="settings-footnote">{text(mode === "vulkan" ? "vulkanIdle" : "renodxIdle")}</p>
    );
  const output = !!data?.native || !!data?.vulkan;
  return (
    <React.Fragment>
      <PageHead
        title="HDR"
        description={text("summary")}
        actions={<UpdateCheckButton />}
      />
      <Section id="endfield-hdr">
        <Row
          title={text("vulkanTitle")}
          description={vulkanDescription}
          details={
            <React.Fragment>
              {data?.vulkan && lastRun && <p className="settings-footnote">{lastRun}</p>}
              {idle("vulkan")}
            </React.Fragment>
          }
        >
          <Switch
            label={text("vulkanTitle")}
            checked={!!data?.vulkan}
            disabled={busy || !data || (!data.vulkan && !vulkanHdr?.canUse)}
            onChange={(enabled) => choose(enabled ? "vulkan" : "off")}
          />
        </Row>
        <Row
          title={text("nativeTitle")}
          description={text(data && !dx11 ? "renodxNeedsDx11" : "nativeDescription")}
          details={idle("native")}
        >
          <Switch
            label={text("nativeTitle")}
            checked={!!data?.native}
            disabled={busy || !data || (!data.native && !data.canUseNative)}
            onChange={(enabled) => choose(enabled ? "native" : "off")}
          />
        </Row>
        <Row
          title="Windows Auto HDR"
          description={text(output ? "autoOverridden" : "autoDescription")}
        >
          <Switch
            label="Windows Auto HDR"
            checked={!!data?.auto && !output}
            disabled={busy || !data?.paths.game}
            onChange={(enabled) => choose(enabled ? "auto" : "off")}
          />
        </Row>
        {data?.conflict && (
          <Notice kind="danger">{text("conflict")}</Notice>
        )}
        {vulkanHdr?.settings?.readOnly && (
          <Notice kind="warning" role="status">{t("backend.endfieldHdr.vulkanProtected")}</Notice>
        )}
        {data?.needsApproval && (
          <Notice>{text("approval")}</Notice>
        )}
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
        {updates.working === "hdr" && (
          <span className="settings-busy" role="status">
            <span className="spinner" />
            {text("processing")}
          </span>
        )}
      </Section>
      {data?.vulkan && vulkanHdr?.settings && !vulkanHdr.settings.readOnly && (
        <VulkanTuning settings={vulkanHdr.settings} disabled={busy} run={run} />
      )}
        <Section
          id="endfield-hdr-components"
          title={text("components")}
          plain
        >
          <ComponentCard
            name="RenoDX + ReShade"
            description={text("componentDescription")}
            actions={
              <Button
                disabled={busy || !data?.available}
                onClick={() => run(() => window.api.endfieldHdrInstall(), text("saved"))}
              >
                {text(data?.installed ? "reinstall" : "install")}
              </Button>
            }
            rows={
              <VersionRow
                name={text("bundled")}
                updateId="hdr"
                loading={!data && !error}
                channel="fork"
                local={data?.local?.version || data?.available?.version}
                build={data?.local?.build || data?.available?.build}
                latest={release.latest}
                status={release.status}
                inUse={data?.native && data.installed}
                actions={
                  release.released && (
                    <ForkUpdateButton
                      label={text("updateLabel")}
                      hint={text("updateHint")}
                      disabled={busy}
                      onClick={() =>
                        run(
                          () => window.api.endfieldHdrUpdateFork(),
                          (result) =>
                            text(result.applied ? "updated" : "downloaded", { version: result.updated }),
                        )
                      }
                    />
                  )
                }
              />
            }
          >
            {data && !data.available && (
              <p className="settings-warning-text">
                {text("bundleMissing")}
              </p>
            )}
          </ComponentCard>
          {/* Off DX11 the RenoDX row already says what is missing. */}
          {dx11 && data?.checks.some((item) => !item.ok) && (
            <Checks
              title={text("requirements")}
              items={data.checks.filter((item) => !item.ok)}
            />
          )}
          <Button
            small
            ghost
            disabled={busy || !data?.installed}
            onClick={() => window.api.openPathInExplorer(data.paths.root)}
          >
            {text("openFolder")}
          </Button>
          <Button
            small
            ghost
            onClick={() =>
              window.api.openExternalUrl(
                "https://github.com/QAQ-Revival/renodx",
              )
            }
          >
            {text("source")}
          </Button>
        </Section>
    </React.Fragment>
  );
}
export { EndfieldHdrSettings };
