import React from "react";
import { usePageResult, PageShown } from "../../hooks/usePageResult.js";
import { t } from "../../../shared/i18n/index.mjs";
import { DLSS5_PARAMETERS, dlss5Defaults, dlss5HotkeyFromEvent, dlss5HotkeyLabel } from "../../../shared/dlss5.mjs";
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
// How often a running game is asked whether its own key changed the switch.
const LIVE_EVERY = 1500;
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

// One value of DLSS 5, as the shared table describes it.
function Parameter({ name, item, settings, disabled, save }) {
  const title = text(`parameters.${name}.title`), value = settings[name], hint = text(`parameters.${name}.hint`);
  const range = (current) => (
    <Range label={title} value={item.percent ? Math.round(current * 100) : current} min={item.percent ? item.min * 100 : item.min} max={item.percent ? item.max * 100 : item.max}
      step={item.percent ? item.step * 100 : item.step} suffix={item.percent ? "%" : "×"} disabled={disabled}
      onChange={(next) => save({ [name]: item.percent ? next / 100 : next })} />
  );
  return (
    <Row title={title} description={hint}>
      <span data-enhance={name} className="enhance-parameter">
        {item.toggle ? (
          <Switch label={title} checked={value} disabled={disabled} onChange={(next) => save({ [name]: next })} />
        ) : item.choices ? (
          <Choices label={title} value={value} disabled={disabled}
            options={item.choices.map((option) => ({ value: option, label: !item.named ? `${Math.round(option * 100)}%` : item.named[option] ? text(`parameters.${name}.options.${item.named[option]}`) : String(option) }))}
            onChange={(next) => next !== value && save({ [name]: next })} />
        ) : item.follow !== undefined ? (
          <React.Fragment>
            <Choices label={title} value={value === item.follow ? "follow" : "own"} disabled={disabled}
              options={[{ value: "follow", label: text("follows") }, { value: "own", label: text("own") }]}
              onChange={(next) => (next === "follow") !== (value === item.follow) && save({ [name]: next === "follow" ? item.follow : settings.structure })} />
            {value !== item.follow && range(value)}
          </React.Fragment>
        ) : range(value)}
      </span>
    </Row>
  );
}

function Hotkey({ hotkey, disabled, save }) {
  const [recording, setRecording] = React.useState(false);
  const shown = React.useContext(PageShown);
  React.useEffect(() => {
    if (!shown) setRecording(false);
  }, [shown]);
  const record = (event) => {
    if (event.code === "Tab") return;
    event.preventDefault();
    event.stopPropagation();
    if (event.code === "Escape") return setRecording(false);
    const next = !event.repeat && dlss5HotkeyFromEvent(event);
    if (!next) return;
    setRecording(false);
    save(next);
  };
  return (
    <Row title={text("hotkeyTitle")} description={text(recording ? "hotkeyRecord" : "hotkeyHint")}>
      {recording ? (
        <React.Fragment>
          <input autoFocus readOnly className="input settings-mono-input" aria-label={text("hotkeyTitle")} placeholder={text("hotkeyPress")} onKeyDown={record} onBlur={() => setRecording(false)} />
          {/* Pressed before the field loses the focus and ends the recording. */}
          <Button small onMouseDown={(event) => { event.preventDefault(); setRecording(false); save({ key: 0, modifiers: 0 }); }}>{text("hotkeyNone")}</Button>
        </React.Fragment>
      ) : (
        <React.Fragment>
          <kbd className="kbd-key">{dlss5HotkeyLabel(hotkey) || text("hotkeyUnset")}</kbd>
          <Button small disabled={disabled} onClick={() => setRecording(true)}>{text("hotkeyChange")}</Button>
        </React.Fragment>
      )}
    </Row>
  );
}

function ModelFile({ data, disabled, progress, importModel, download, cancel }) {
  const { model } = data.injection;
  const offer = data.download;
  const current = model?.version?.startsWith(offer.version);
  return (
    <Row
      title={text("modelFileTitle")}
      description={progress ? text("modelDownloading", { progress }) : model ? text("modelFileReady", { version: model.version || "—" }) : text("modelFileHint")}
      details={!progress && !current && (
        <p className="settings-footnote">
          {text("modelSource")}{" "}
          <button type="button" className="link-btn" onClick={() => window.api.openExternalUrl(offer.page)}>{text("modelSourceLink")}</button>
        </p>
      )}
    >
      {progress ? (
        <Button onClick={cancel}>{t("common.actions.cancel")}</Button>
      ) : (
        <React.Fragment>
          <Button disabled={disabled} onClick={importModel}>{text(model ? "replaceModel" : "chooseModel")}</Button>
          {!current && <Button primary={!model} disabled={disabled} data-action="download-model" onClick={download}>{text("downloadModel", { version: offer.version })}</Button>}
        </React.Fragment>
      )}
    </Row>
  );
}

function NeuralRendering({ data, live, disabled, save, setLive, setHotkey, progress, importModel, download, cancel }) {
  const { available, enabled, blocked, settings, neuralBlocked, lastRun, hotkey } = data.injection;
  const [all, setAll] = React.useState(false);
  if (!available) return null;
  const locked = disabled || !!blocked;
  const reason = blocked ? t("backend.enhance." + blocked) : neuralBlocked && t("backend.enhance.neural." + neuralBlocked, { driver: 616.56 });
  const list = Object.entries(DLSS5_PARAMETERS).filter(([, item]) => all || item.basic);
  const changed = Object.entries(dlss5Defaults).some(([name, value]) => settings[name] !== value);
  return (
    <Section id="enhance-neural" title="DLSS 5" description={text("neuralSummary")}>
      <Row title={text("neuralTitle")} description={text("neuralHint")}
        details={reason ? footnote(reason) : !live && enabled && settings.neural && lastRun &&
          footnote(lastRun.upscaler ? text("lastRun.neural." + lastRun.neural, { detail: lastRun.detail }) : lastUpscaler(data.injection))}>
        <span data-enhance="neural">
          <Switch label={text("neuralTitle")} checked={settings.neural} disabled={disabled || (!settings.neural && !!reason)} onChange={(neural) => save({ neural })} />
        </span>
      </Row>
      {live && (
        <Row title={text("live.title")} description={text("live.hint")}
          details={footnote(live.reason ? text("live.failed", { detail: live.reason }) : !live.enabled ? text("live.off") : !live.running ? text("live.starting") : live.cost ? text("live.cost", { cost: live.cost.toFixed(1) }) : text("live.on"))}>
          <span data-enhance="live"><Switch label={text("live.title")} checked={live.enabled} disabled={disabled} onChange={setLive} /></span>
        </Row>
      )}
      <ModelFile data={data} disabled={disabled || !!live} progress={progress} importModel={importModel} download={download} cancel={cancel} />
      {(settings.neural || live) && (
        <React.Fragment>
          <Hotkey hotkey={hotkey} disabled={locked} save={setHotkey} />
          {list.map(([name, item]) => <Parameter key={name} name={name} item={item} settings={settings} disabled={locked} save={save} />)}
          <Row title={text("moreTitle")} description={text("moreHint")}>
            {changed && <Button ghost disabled={locked} onClick={() => save({ ...dlss5Defaults })}>{text("resetParameters")}</Button>}
            <Button aria-expanded={all} onClick={() => setAll(!all)}>{text(all ? "less" : "more")}</Button>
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
  const [live, setLiveState] = React.useState(null);
  const [progress, setProgress] = React.useState("");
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
  React.useEffect(() => {
    if (!shown || !data?.injection.available) return undefined;
    let current = true;
    const read = () => window.api.enhanceLive(gameId).then((result) => { if (current) setLiveState(result?.live || null); }, () => {});
    read();
    const timer = setInterval(read, LIVE_EVERY);
    return () => { current = false; clearInterval(timer); };
  }, [shown, gameId, data]);
  const saved = text(live ? "savedLive" : "saved");
  async function download() {
    setProgress("…");
    // The job list carries the bytes; the call itself ends when the file is in place.
    const off = window.api.onJobsChanged?.(({ jobs = [] } = {}) => {
      const step = jobs.find((job) => job.kind === "component-update" && job.status === "running" && job.progress?.total)?.progress;
      if (step) setProgress(`${Math.floor((100 * step.done) / step.total)}%`);
    });
    try {
      await run(() => window.api.enhanceDownloadModel(gameId), text("modelImported"));
    } finally {
      off?.();
      setProgress("");
    }
  }
  const supported = data?.driver.supported;
  const plain = data && supported && !data.files.upscaling;
  const saveDriver = (change) => run(() => window.api.enhanceSetDriver(gameId, change), text("saved"));
  // Another upscaler is taken by the next launch, the rest by a running game at once.
  const applyOptions = (change) => run(() => window.api.enhanceSetOptions(gameId, change), Object.hasOwn(change, "upscaler") ? text("saved") : saved);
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
          <NeuralRendering data={data} live={live} disabled={busy} save={saveOptions} progress={progress} download={download}
            cancel={() => window.api.enhanceCancelDownload()}
            setHotkey={(hotkey) => run(() => window.api.enhanceSetHotkey(gameId, hotkey), saved)}
            setLive={async (enabled) => {
              try { setLiveState(check(await window.api.enhanceSetLive(gameId, enabled)).injection.live); } catch (e) { setError(e.message); }
            }}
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
