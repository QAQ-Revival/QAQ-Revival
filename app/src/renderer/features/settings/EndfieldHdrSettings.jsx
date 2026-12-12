import React from "react";
import { useUpdateSource } from "../../hooks/useGameUpdates.js";
import { t } from "../../../shared/i18n/index.mjs";
import {
  Button,
  Checks,
  ComponentCard,
  Notice,
  PageHead,
  Row,
  Section,
  Switch,
  VersionRow,
  forkRelease,
  ForkUpdateButton,
  UpdateCheckButton,
} from "./SettingsControls.jsx";

function EndfieldHdrSettings() {
  const { data, error, busy, notice, run, updates } = useUpdateSource("hdr");
  const choose = (mode) => run(() => window.api.endfieldHdrSetMode(mode), t("settings.endfieldHdr.saved"));
  const release = forkRelease(data?.forkUpdates, data?.available?.version);
  return (
    <React.Fragment>
      <PageHead
        title="HDR"
        description={t("settings.endfieldHdr.summary")}
        actions={<UpdateCheckButton />}
      />
      <Section id="endfield-hdr">
        <Row
          title="Windows Auto HDR"
          description={t("settings.endfieldHdr.autoDescription")}
        >
          <Switch
            label="Windows Auto HDR"
            checked={!!data?.auto && !data?.native}
            disabled={busy || !data?.paths.game}
            onChange={(enabled) => choose(enabled ? "auto" : "off")}
          />
        </Row>
        <Row
          title={t("settings.endfieldHdr.nativeTitle")}
          description={t("settings.endfieldHdr.nativeDescription")}
        >
          <Switch
            label={t("settings.endfieldHdr.nativeTitle")}
            checked={!!data?.native}
            disabled={busy || !data || (!data.native && !data.canUseNative)}
            onChange={(enabled) => choose(enabled ? "native" : "off")}
          />
        </Row>
        {data?.conflict && (
          <Notice kind="danger">{t("settings.endfieldHdr.conflict")}</Notice>
        )}
        {data?.needsApproval && (
          <Notice>{t("settings.endfieldHdr.approval")}</Notice>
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
            {t("settings.endfieldHdr.processing")}
          </span>
        )}
      </Section>
        <Section
          id="endfield-hdr-components"
          title={t("settings.endfieldHdr.components")}
          plain
        >
          <ComponentCard
            name="RenoDX + ReShade"
            description={t("settings.endfieldHdr.componentDescription")}
            actions={
              <Button
                disabled={busy || !data?.available}
                onClick={() => run(() => window.api.endfieldHdrInstall(), t("settings.endfieldHdr.saved"))}
              >
                {t(
                  data?.installed
                    ? "settings.endfieldHdr.reinstall"
                    : "settings.endfieldHdr.install",
                )}
              </Button>
            }
            rows={
              <VersionRow
                name={t("settings.endfieldHdr.bundled")}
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
                      label={t("settings.endfieldHdr.updateLabel")}
                      hint={t("settings.endfieldHdr.updateHint")}
                      disabled={busy}
                      onClick={() =>
                        run(
                          () => window.api.endfieldHdrUpdateFork(),
                          (result) =>
                            t(
                              result.applied
                                ? "settings.endfieldHdr.updated"
                                : "settings.endfieldHdr.downloaded",
                              { version: result.updated },
                            ),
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
                {t("settings.endfieldHdr.bundleMissing")}
              </p>
            )}
          </ComponentCard>
          {data?.checks.some((item) => !item.ok) && (
            <Checks
              title={t("settings.endfieldHdr.requirements")}
              items={data.checks.filter((item) => !item.ok)}
            />
          )}
          <Button
            small
            ghost
            disabled={busy || !data?.installed}
            onClick={() => window.api.openPathInExplorer(data.paths.root)}
          >
            {t("settings.endfieldHdr.openFolder")}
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
            {t("settings.endfieldHdr.source")}
          </Button>
        </Section>
    </React.Fragment>
  );
}
export { EndfieldHdrSettings };
