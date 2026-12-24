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
const UPSCALERS = [{ value: "dlss", label: "DLSS" }, { value: "xess", label: "XeSS" }];
const SCALES = [0.5, 0.75, 1];
const modelName = (id) => (/^[a-z]$/i.test(id) ? text("preset", { name: id.toUpperCase() }) : text("models." + id));
// Chinese sentences follow each other without a space, English ones do not.
const sentences = (...parts) => parts.filter(Boolean).reduce((first, next) => text("joined", { first, next }));
const framesName = (id) => (/^\d$/.test(id) ? `${id}×` : text("frames." + id));

// A value of the NVIDIA profile. One another tool wrote that has no button here is said in words.
function DriverRow({ field, ids, name, profile, disabled, save }) {
  return (
    <Row
      title={text(field + "Title")}
      description={sentences(text(field + "Hint"), profile?.global[field] && text("globalNow", { value: name(profile.global[field]) }))}
      details={profile?.[field] === "custom" && <p className="settings-footnote">{text("custom")}</p>}
    >
      <span data-enhance={field}>
        <Choices
          label={text(field + "Title")}
          value={profile?.[field]}
          disabled={disabled || !profile}
          options={ids.map((id) => ({ value: id, label: name(id) }))}
          onChange={(value) => value !== profile[field] && save({ [field]: value })}
        />
      </span>
    </Row>
  );
}

const footnote = (words) => words && <p className="settings-footnote">{words}</p>;
function lastUpscaler({ lastRun: run }) {
  if (!run) return "";
  const time = new Date(run.time).toLocaleString();
  return run.upscaler ? text("lastRun.upscaler", { time, name: run.upscaler === "xess" ? "XeSS" : "DLSS" }) : text("lastRun.idle", { time });
}

// DLSS and XeSS do the same job, so they are one choice. What the driver can tune belongs to DLSS alone: with XeSS
// the game's own DLSS mode decides the render resolution.
function Upscaling({ data, disabled, saveDriver, saveOptions }) {
  const { profile, gpu, driver, error } = data.driver;
  const { available, blocked, enabled, settings } = data.injection;
  const xess = available && settings.upscaler === "xess";
  return (
    <Section id="enhance-upscaling" title={text("upscalingTitle")}
      description={sentences(text(available ? "upscalingSummary" : "upscalingDlss"), gpu && [gpu, driver].filter(Boolean).join(" · "))}>
      {(error || !profile) && <Notice kind="warning" role="status">{error || text("noProfile")}</Notice>}
      {available && (
        <Row title={text("upscalerTitle")} description={text(xess ? "upscalerXess" : "upscalerHint")}
          details={blocked ? footnote(t("backend.enhance." + blocked)) : enabled && footnote(lastUpscaler(data.injection))}>
          <span data-enhance="upscaler">
            <Choices label={text("upscalerTitle")} value={settings.upscaler} disabled={disabled}
              options={UPSCALERS.map((option) => ({ ...option, disabled: !!blocked && option.value === "xess" }))}
              onChange={(value) => value !== settings.upscaler && saveOptions({ upscaler: value })} />
          </span>
        </Row>
      )}
      {!xess && <DriverRow field="model" ids={MODELS} name={modelName} profile={profile} disabled={disabled} save={saveDriver} />}
      {!xess && <DriverRow field="quality" ids={QUALITIES} name={(id) => text("qualities." + id)} profile={profile} disabled={disabled} save={saveDriver} />}
    </Section>
  );
}

function FrameGeneration({ data, disabled, save }) {
  const { profile, maxFrames } = data.driver;
  if (!data.files.frameGeneration || maxFrames <= 1) return null;
  const ids = ["inherit", "game", ...["2", "3", "4", "5", "6"].filter((id) => Number(id) <= maxFrames), ...(maxFrames > 2 ? ["dynamic"] : [])];
  return (
    <Section id="enhance-frames" title={text("frameGenerationTitle")}>
      <DriverRow field="frames" ids={ids} name={framesName} profile={profile} disabled={disabled} save={save} />
    </Section>
  );
}

function NeuralRendering({ data, disabled, save, importModel }) {
  const { available, enabled, blocked, settings, neuralBlocked, model, lastRun } = data.injection;
  if (!available) return null;
  const locked = disabled || !!blocked;
  const reason = blocked ? t("backend.enhance." + blocked) : neuralBlocked && t("backend.enhance.neural." + neuralBlocked, { driver: 616.56 });
  const percent = (field, max) => (
    <Row title={text(field + "Title")} description={text(field + "Hint")}>
      <Range label={text(field + "Title")} value={Math.round(settings[field] * 100)} min={0} max={max} step={5} disabled={locked}
        onChange={(value) => save({ [field]: value / 100 })} />
    </Row>
  );
  return (
    <Section id="enhance-neural" title="DLSS 5" description={text("neuralSummary")}>
      <Row title={text("neuralTitle")} description={text("neuralHint")}
        details={reason ? footnote(reason) : enabled && settings.neural && lastRun &&
          footnote(lastRun.upscaler ? text("lastRun.neural." + lastRun.neural, { detail: lastRun.detail }) : lastUpscaler(data.injection))}>
        <span data-enhance="neural">
          <Switch label={text("neuralTitle")} checked={settings.neural} disabled={disabled || (!settings.neural && !!reason)} onChange={(neural) => save({ neural })} />
        </span>
      </Row>
      <Row title={text("modelFileTitle")} description={model ? text("modelFileReady", { version: model.version || "—" }) : text("modelFileHint")}>
        <Button disabled={disabled} onClick={importModel}>{text(model ? "replaceModel" : "chooseModel")}</Button>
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
    </Section>
  );
}

function EnhanceSettings({ gameId, gameName, primaryLoader }) {
  const shown = React.useContext(PageShown);
  const [data, setData] = React.useState(null);
  const [error, setError] = usePageResult("");
  const [notice, setNotice] = usePageResult("");
  const [busy, setBusy] = React.useState(true);
  // The change that would bring OptiScaler into the game for the first time.
  const [confirming, setConfirming] = React.useState(null);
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
  const supported = data?.driver.supported;
  const plain = data && supported && !data.files.upscaling;
  const saveDriver = (change) => run(() => window.api.enhanceSetDriver(gameId, change), saved);
  const applyOptions = (change) => run(() => window.api.enhanceSetOptions(gameId, change), saved);
  const saveOptions = (change) =>
    !data.injection.enabled && (change.upscaler === "xess" || change.neural) ? setConfirming(change) : applyOptions(change);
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
      {(error || notice || plain || (data && !supported)) && (
        <Section id="enhance-result" plain>
          {error && <Notice kind="danger" role="alert">{error}</Notice>}
          {notice && <Notice kind="success" role="status">{notice}</Notice>}
          {plain && <Notice>{text("noDlss", { game: gameName })}</Notice>}
          {data && !supported && <Notice>{text("nvidiaOnly")}</Notice>}
        </Section>
      )}
      {data && supported && !plain && (
        <React.Fragment>
          <Upscaling data={data} disabled={busy} saveDriver={saveDriver} saveOptions={saveOptions} />
          <FrameGeneration data={data} disabled={busy} save={saveDriver} />
          <NeuralRendering data={data} disabled={busy} save={saveOptions}
            importModel={() => run(() => window.api.enhanceImportModel(gameId), text("modelImported"))} />
        </React.Fragment>
      )}
      {confirming && (
        <Dialog
          title={text("confirmTitle", { game: gameName, feature: confirming.neural ? "DLSS 5" : "XeSS" })}
          description={sentences(text("confirmBody"), text(data.injection.kind === "proxy" ? "confirmProxy" : "confirmLoader"))}
          onClose={() => setConfirming(null)}
          actions={
            <React.Fragment>
              <Button onClick={() => setConfirming(null)}>{t("common.actions.cancel")}</Button>
              <Button primary onClick={() => { setConfirming(null); applyOptions(confirming); }}>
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
