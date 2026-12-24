import React from "react";
import { usePageResult, PageShown } from "../../hooks/usePageResult.js";
import { t } from "../../../shared/i18n/index.mjs";
import {
  check,
  Button,
  Choices,
  Dialog,
  Notice,
  PageHead,
  Range,
  Row,
  Section,
  Switch,
} from "./SettingsControls.jsx";

const text = (key, values) => t("settings.enhance." + key, values);
const MODELS = ["inherit", "latest", "k", "l", "m", "game"];
const QUALITIES = ["inherit", "game", "dlaa", "quality", "balanced", "performance", "ultra"];
const SCALES = [0.5, 0.75, 1];
const modelName = (id) => (/^[a-z]$/i.test(id) ? text("preset", { name: id.toUpperCase() }) : text("models." + id));
// Chinese sentences follow each other without a space, English ones do not.
const sentences = (...parts) => parts.filter(Boolean).reduce((first, next) => text("joined", { first, next }));
const framesName = (id) => (/^\d$/.test(id) ? `${id}×` : text("frames." + id));

// The driver's overrides. A value another tool wrote that has no button here is said in words.
function DriverSettings({ data, disabled, save }) {
  const { profile, maxFrames, gpu, driver, supported, error } = data.driver;
  if (!supported) return <Section id="enhance-driver" title={text("driverTitle")}><Notice>{text("nvidiaOnly")}</Notice></Section>;
  if (!data.files.upscaling) return null;
  const multipliers = ["inherit", "game", ...["2", "3", "4", "5", "6"].filter((id) => Number(id) <= maxFrames), ...(maxFrames > 2 ? ["dynamic"] : [])];
  const locked = disabled || !profile;
  const row = (field, ids, name) => (
    <Row
      stacked
      title={text(field + "Title")}
      description={sentences(text(field + "Hint"), profile?.global[field] && text("globalNow", { value: name(profile.global[field]) }))}
      details={profile?.[field] === "custom" && <p className="settings-footnote">{text("custom")}</p>}
    >
      <Choices
        label={text(field + "Title")}
        value={profile?.[field]}
        disabled={locked}
        options={ids.map((id) => ({ value: id, label: name(id) }))}
        onChange={(value) => value !== profile[field] && save({ [field]: value })}
      />
    </Row>
  );
  return (
    <Section
      id="enhance-driver"
      title={text("driverTitle")}
      description={sentences(text("driverSummary"), gpu && [gpu, driver].filter(Boolean).join(" · "))}
    >
      {(error || !profile) && <Notice kind="warning" role="status">{error || text("noProfile")}</Notice>}
      {row("model", MODELS, modelName)}
      {row("quality", QUALITIES, (id) => text("qualities." + id))}
      {data.files.frameGeneration && maxFrames > 1 && row("frames", multipliers, framesName)}
    </Section>
  );
}

function LastRun({ run, wanted }) {
  if (!run) return null;
  const when = new Date(run.time).toLocaleString();
  const parts = [run.upscaler ? text("lastRun.upscaler", { time: when, name: run.upscaler === "xess" ? "XeSS" : "DLSS" }) : text("lastRun.idle", { time: when })];
  if (run.upscaler && wanted.neural) parts.push(text("lastRun.neural." + run.neural, { detail: run.detail }));
  return <p className="settings-footnote">{sentences(...parts)}</p>;
}

function InjectionSettings({ gameName, data, disabled, save, enable, importModel }) {
  const { injection } = data;
  if (!injection.available || !data.driver.supported) return null;
  const { settings, blocked, neuralBlocked, model } = injection;
  const locked = disabled || !!blocked;
  const percent = (field, max) => (
    <Row title={text(field + "Title")} description={text(field + "Hint")}>
      <Range label={text(field + "Title")} value={Math.round(settings[field] * 100)} min={0} max={max} step={5} disabled={locked}
        onChange={(value) => save({ [field]: value / 100 })} />
    </Row>
  );
  return (
    <Section id="enhance-injection" title={text("injectionTitle")} description={text("injectionSummary")}>
      <Row
        title={text("enableTitle")}
        description={text(injection.kind === "proxy" ? "enableProxy" : "enableLoader")}
        details={injection.enabled && <LastRun run={injection.lastRun} wanted={settings} />}
      >
        <Switch label={text("enableTitle")} checked={injection.enabled} disabled={disabled || (!injection.enabled && !!blocked)} onChange={enable} />
      </Row>
      {blocked && <Notice>{t("backend.enhance." + blocked)}</Notice>}
      <Row title={text("upscalerTitle")} description={text("upscalerHint", { game: gameName })}>
        <Choices
          label={text("upscalerTitle")}
          value={settings.upscaler}
          disabled={locked}
          options={[{ value: "dlss", label: "DLSS" }, { value: "xess", label: "XeSS" }]}
          onChange={(value) => value !== settings.upscaler && save({ upscaler: value })}
        />
      </Row>
      <Row
        title="DLSS 5"
        description={text("neuralHint")}
        details={neuralBlocked && <p className="settings-footnote">{t("backend.enhance.neural." + neuralBlocked, { driver: 616.56 })}</p>}
      >
        <Switch label="DLSS 5" checked={settings.neural} disabled={locked || (!settings.neural && !!neuralBlocked)} onChange={(neural) => save({ neural })} />
      </Row>
      {settings.neural && (
        <React.Fragment>
          {percent("strength", 150)}
          {percent("colour", 100)}
          <Row title={text("scaleTitle")} description={text("scaleHint")}>
            <Choices
              label={text("scaleTitle")}
              value={settings.scale}
              disabled={locked}
              options={SCALES.map((value) => ({ value, label: `${value * 100}%` }))}
              onChange={(value) => value !== settings.scale && save({ scale: value })}
            />
          </Row>
        </React.Fragment>
      )}
      <Row title={text("modelFileTitle")} description={model ? text("modelFileReady", { version: model.version || "—" }) : text("modelFileHint")}>
        <Button disabled={disabled} onClick={importModel}>{text(model ? "replaceModel" : "chooseModel")}</Button>
      </Row>
    </Section>
  );
}

function EnhanceSettings({ gameId, gameName, primaryLoader }) {
  const shown = React.useContext(PageShown);
  const [data, setData] = React.useState(null);
  const [error, setError] = usePageResult("");
  const [notice, setNotice] = usePageResult("");
  const [busy, setBusy] = React.useState(true);
  const [confirming, setConfirming] = React.useState(false);
  const run = React.useCallback(async (action, message) => {
    setBusy(true);
    setError("");
    setNotice("");
    try {
      const result = await action();
      if (result?.canceled) return;
      setData(check(result));
      if (message) setNotice(message);
    } catch (e) {
      setError(e.message);
    } finally {
      setBusy(false);
    }
  }, [setError, setNotice]);
  // The NVIDIA App and the game's own files change outside QAQR, so every visit reads them again.
  React.useEffect(() => {
    if (shown) run(() => window.api.enhanceStatus(gameId));
  }, [shown, gameId, primaryLoader, run]);
  const saved = text("saved");
  const plain = data && !data.files.upscaling;
  return (
    <React.Fragment>
      <PageHead
        title={text("title")}
        description={text("summary")}
        actions={
          data?.driver.profile && data.files.upscaling && (
            <React.Fragment>
              <Button disabled={busy} onClick={() => run(() => window.api.enhanceSetDriver(gameId, { model: "inherit", quality: "inherit", frames: "inherit" }), text("restored"))}>
                {text("restore")}
              </Button>
              <Button primary disabled={busy} title={text("recommendHint")} onClick={() => run(() => window.api.enhanceRecommend(gameId), text("recommended"))}>
                {text("recommend")}
              </Button>
            </React.Fragment>
          )
        }
      />
      {!data && busy && (
        <div className="settings-state" role="status"><span className="spinner" />{text("loading")}</div>
      )}
      {(error || notice || plain) && (
        <Section id="enhance-result" plain>
          {error && <Notice kind="danger" role="alert">{error}</Notice>}
          {notice && <Notice kind="success" role="status">{notice}</Notice>}
          {plain && <Notice>{text("noDlss", { game: gameName })}</Notice>}
        </Section>
      )}
      {data && (
        <DriverSettings data={data} disabled={busy} save={(change) => run(() => window.api.enhanceSetDriver(gameId, change), saved)} />
      )}
      {data && !plain && (
        <InjectionSettings
          gameName={gameName}
          data={data}
          disabled={busy}
          save={(change) => run(() => window.api.enhanceSetOptions(gameId, change), saved)}
          importModel={() => run(() => window.api.enhanceImportModel(gameId), text("modelImported"))}
          enable={(enabled) => enabled ? setConfirming(true) : run(() => window.api.enhanceSetEnabled(gameId, false), text("disabled"))}
        />
      )}
      {confirming && (
        <Dialog
          title={text("confirmTitle", { game: gameName })}
          description={text("confirmBody")}
          onClose={() => setConfirming(false)}
          actions={
            <React.Fragment>
              <Button onClick={() => setConfirming(false)}>{t("common.actions.cancel")}</Button>
              <Button primary onClick={() => { setConfirming(false); run(() => window.api.enhanceSetEnabled(gameId, true), text("enabled")); }}>
                {text("confirm")}
              </Button>
            </React.Fragment>
          }
        />
      )}
    </React.Fragment>
  );
}
export { EnhanceSettings };
