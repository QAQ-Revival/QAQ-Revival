import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import {
  check,
  Button,
  Choices,
  Dialog,
  Notice,
  PageHead,
  Row,
  Section,
  Switch,
} from "./SettingsControls.jsx";

function formatBytes(value) {
  const bytes = Math.abs(Number(value || 0));
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}
function memoryReference(gpu) {
  if (!gpu) return t("settings.textures.gpuUnknown");
  const mib = value => Math.round(value / (1024 ** 2));
  if (gpu.source === "dxgiRange") {
    const low = mib(gpu.minBudget), high = mib(gpu.maxBudget);
    const size = low === high ? `${low} MiB` : `${low}–${high} MiB`;
    return [gpu.name, t("settings.textures.adapterBudgets", { count: gpu.count, sampled: gpu.sampled, size })]
      .filter(Boolean).join(" · ");
  }
  if (gpu.source === "dxgi") return t("settings.textures.processBudget", { name: gpu.name, size: `${mib(gpu.budget)} MiB` });
  return t(gpu.source === "capacity" ? "settings.textures.capacity" : "settings.textures.gpu", {
    name: gpu.name, size: formatBytes(gpu.bytes),
  });
}
const FLAGS = ["huge", "noMips", "uncompressed", "oversized"];
// The kinds of change the user can switch off, in the order of the plan keys the main process sends ("101").
const STEPS = ["compress", "downscale", "mips"];
const STEPS_KEY = "qaqm.textures.steps";
function rememberedSteps() {
  try {
    const saved = JSON.parse(localStorage.getItem(STEPS_KEY) || "{}");
    return Object.fromEntries(STEPS.map((step) => [step, saved[step] !== false]));
  } catch {
    return Object.fromEntries(STEPS.map((step) => [step, true]));
  }
}
const planKey = (steps) => STEPS.map((step) => (steps[step] ? "1" : "0")).join("");
const change = (saving) =>
  saving >= 0
    ? t("settings.textures.saves", { size: formatBytes(saving) })
    : t("settings.textures.costs", { size: formatBytes(saving) });
const planText = (item) => {
  const parts = [];
  if (item.plan.format !== item.format) parts.push(t("settings.textures.planFormat", { format: item.plan.format }));
  if (item.plan.width !== item.width || item.plan.height !== item.height)
    parts.push(t("settings.textures.planResize", { width: item.plan.width, height: item.plan.height }));
  if (item.plan.mips > item.mips) parts.push(t("settings.textures.planMips"));
  return parts.join(" · ");
};

// A ranked list with a bar per entry, scaled to the largest.
function Ranking({ title, rows, label }) {
  const top = rows[0]?.vram || 1;
  return (
    <div className="texture-ranking">
      <div className="texture-ranking-title">{title}</div>
      {rows.map((row, index) => (
        <div className="texture-ranking-row" key={index} title={t("settings.textures.files", { count: row.files })}>
          <span className="texture-ranking-name">{label(row)}</span>
          <span className="texture-ranking-bar" aria-hidden="true">
            <span style={{ width: `${Math.max(2, (row.vram / top) * 100)}%` }} />
          </span>
          <span className="texture-ranking-value">{formatBytes(row.vram)}</span>
        </div>
      ))}
    </div>
  );
}

// Game settings > Texture memory. The main process scans and decides what may be converted; this page shows the
// estimate, lets the user pick from the convertible textures, and lists the backed-up runs.
function TextureMemorySettings({ gameId, notify }) {
  const [scope, setScope] = React.useState("enabled");
  const [data, setData] = React.useState(null);
  const [error, setError] = React.useState("");
  const [working, setWorking] = React.useState("");
  const [filter, setFilter] = React.useState("all");
  const [selected, setSelected] = React.useState(() => new Set());
  const [progress, setProgress] = React.useState(null);
  const [discarding, setDiscarding] = React.useState(null);
  const [steps, setSteps] = React.useState(rememberedSteps);
  const key = planKey(steps);
  const busy = !!working;
  const scan = React.useCallback(async (nextScope) => {
    setWorking("scan");
    setError("");
    try {
      setData(check(await window.api.texturesScan({ gameId, scope: nextScope })));
      setSelected(new Set());
    } catch (e) {
      setError(e.message);
    } finally {
      setWorking("");
    }
  }, [gameId]);
  React.useEffect(() => {
    scan(scope);
  }, [scan, scope]);
  React.useEffect(
    () => window.api.onTexturesProgress?.((next) => next.gameId === gameId && setProgress(next)),
    [gameId],
  );
  // Each texture as the current switches would treat it; the main process sent every combination.
  const planned = React.useMemo(
    () => (data?.items || []).map((item) => ({ ...item, ...(item.plans?.[key] || {}) })),
    [data, key],
  );
  const items = planned.filter((item) => filter === "all" || item.flags.includes(filter));
  const ready = items.filter((item) => item.plan);
  const picked = planned.filter((item) => item.plan && selected.has(item.path));
  // A texture left with nothing to do under the current switches is no longer selected.
  React.useEffect(() => {
    setSelected((current) => {
      const keep = new Set(planned.filter((item) => item.plan && current.has(item.path)).map((item) => item.path));
      return keep.size === current.size ? current : keep;
    });
  }, [planned]);
  function setStep(step, on) {
    const next = { ...steps, [step]: on };
    setSteps(next);
    try {
      localStorage.setItem(STEPS_KEY, JSON.stringify(next));
    } catch {
      // Not remembered; the switch still applies to this visit.
    }
  }
  const backendReady = !!data?.backend?.available;
  // Why converting is off: the bundled converter is missing or failed its checksum, or there is none.
  const backendNotice =
    data?.backend?.reason === "missing"
      ? t("settings.textures.backendMissing")
      : data?.backend?.reason === "checksum"
        ? t("settings.textures.backendChecksum")
        : t("settings.textures.noBackend");
  function toggle(path, on) {
    setSelected((current) => {
      const next = new Set(current);
      if (on) next.add(path);
      else next.delete(path);
      return next;
    });
  }
  async function optimize() {
    setWorking("optimize");
    setProgress(null);
    try {
      const { result, runs } = check(
        await window.api.texturesOptimize({ gameId, paths: picked.map((item) => item.path), steps }),
      );
      setData((current) => ({ ...current, runs }));
      notify("success", [
        t("settings.textures.converted", { count: result.replaced }),
        result.skipped ? t("settings.textures.skippedChanged", { count: result.skipped }) : "",
      ].filter(Boolean).join(" "));
    } catch (e) {
      notify("error", e.message);
    } finally {
      setWorking("");
      setProgress(null);
      scan(scope);
    }
  }
  async function runAction(kind, run) {
    setDiscarding(null);
    setWorking(kind);
    try {
      const response = check(
        await (kind === "restore"
          ? window.api.texturesRestore({ gameId, runId: run.runId })
          : window.api.texturesDiscard({ gameId, runId: run.runId })),
      );
      setData((current) => ({ ...current, runs: response.runs }));
      if (kind === "restore") {
        const { restored, conflicts } = response.result;
        notify(conflicts.length ? "warning" : "success", [
          t("settings.textures.restored", { count: restored }),
          conflicts.length ? t("settings.textures.conflicts", { count: conflicts.length }) : "",
        ].filter(Boolean).join(" "));
        scan(scope);
      } else notify("success", t("settings.textures.discarded"));
    } catch (e) {
      notify("error", e.message);
    } finally {
      setWorking("");
    }
  }
  const totals = data?.totals;
  const gpu = data?.gpu;
  const gpuBytes = gpu?.minBudget || gpu?.budget || gpu?.bytes || 0;
  const share = gpuBytes && totals ? totals.vram / gpuBytes : 0;
  const shareLabel = t(gpu?.minBudget ? "settings.textures.rangeShare" : "settings.textures.share", {
    percent: (share * 100).toFixed(1),
  });
  const pickedChange = picked.reduce((sum, item) => sum + item.saving, 0);
  return (
    <React.Fragment>
      <PageHead
        title={t("settings.textures.page")}
        description={t("settings.textures.description")}
        actions={
          <React.Fragment>
            <Choices
              label={t("settings.textures.scopeLabel")}
              value={scope}
              disabled={busy}
              options={[
                { value: "enabled", label: t("settings.textures.scopeEnabled") },
                { value: "all", label: t("settings.textures.scopeAll") },
              ]}
              onChange={setScope}
            />
            <Button disabled={busy} data-action="rescan" onClick={() => scan(scope)}>
              {working === "scan" ? t("settings.textures.scanning") : t("settings.textures.rescan")}
            </Button>
          </React.Fragment>
        }
      />
      {error && (
        <Notice kind="danger" role="alert">
          {error}
        </Notice>
      )}
      {!data && !error && (
        <div className="settings-state" role="status">
          <span className="spinner" />
          {t("settings.textures.scanning")}
        </div>
      )}
      {data && (
        <React.Fragment>
          <Section id="texture-budget" title={t("settings.textures.budgetTitle")}>
            <div className="texture-budget" data-source={gpu?.source} data-over={share > 1 || undefined}>
              <div className="texture-budget-figures">
                <strong>{t("settings.textures.estimate", { size: formatBytes(totals.vram) })}</strong>
                <span>{memoryReference(gpu)}</span>
              </div>
              {gpuBytes > 0 && (
                <div
                  className="progress-track texture-budget-track"
                  role="meter"
                  aria-valuemin={0}
                  aria-valuemax={gpuBytes}
                  aria-valuenow={Math.min(totals.vram, gpuBytes)}
                  aria-valuetext={shareLabel}
                  aria-label={t("settings.textures.budgetTitle")}
                >
                  <div className="progress-fill" style={{ width: `${Math.min(100, share * 100)}%` }} />
                </div>
              )}
              {gpuBytes > 0 && (
                <p className="settings-footnote">
                  {shareLabel} · {t(gpu.budget || gpu.minBudget ? "settings.textures.processHint" : "settings.textures.capacityHint")}
                </p>
              )}
              {share > 1 && <p className="settings-footnote">{t("settings.textures.overBudget")}</p>}
              <p className="settings-footnote">
                {t("settings.textures.summary", {
                  counted: totals.counted,
                  uncounted: totals.uncounted,
                  seconds: (data.durationMs / 1000).toFixed(1),
                })}
                {data.problems.malformed + data.problems.unsupported + data.problems.unreadable > 0 &&
                  " " + t("settings.textures.problems", {
                    count: data.problems.malformed + data.problems.unsupported + data.problems.unreadable,
                  })}
              </p>
              <p className="settings-footnote">{t("settings.textures.basis")}</p>
            </div>
            <div className="texture-rankings">
              <Ranking title={t("settings.textures.byCharacter")} rows={data.byCharacter} label={(row) => row.character} />
              <Ranking
                title={t("settings.textures.byMod")}
                rows={data.byMod}
                label={(row) => `${row.character} / ${row.mod}`}
              />
            </div>
          </Section>
          <Section
            id="texture-items"
            title={t("settings.textures.itemsTitle")}
            actions={
              <Choices
                label={t("settings.textures.filterLabel")}
                value={filter}
                options={[
                  { value: "all", label: t("settings.textures.filterAll") },
                  ...FLAGS.map((flag) => ({ value: flag, label: t(`settings.textures.flags.${flag}`) })),
                ]}
                onChange={setFilter}
              />
            }
          >
            {!items.length ? (
              <Row title={t("settings.textures.empty")} />
            ) : (
              <div className="texture-table" role="table">
                <div className="texture-row is-head" role="row">
                  <span role="columnheader">
                    <input
                      type="checkbox"
                      aria-label={t("settings.textures.selectAll")}
                      title={t("settings.textures.selectAll")}
                      disabled={busy || !backendReady || !ready.length}
                      checked={ready.length > 0 && ready.every((item) => selected.has(item.path))}
                      onChange={(e) => setSelected(e.target.checked ? new Set(ready.map((item) => item.path)) : new Set())}
                    />
                  </span>
                  <span role="columnheader">{t("settings.textures.columnTexture")}</span>
                  <span role="columnheader">{t("settings.textures.columnSize")}</span>
                  <span role="columnheader">{t("settings.textures.columnFormat")}</span>
                  <span role="columnheader">{t("settings.textures.columnMemory")}</span>
                  <span role="columnheader">{t("settings.textures.columnChange")}</span>
                </div>
                {items.map((item) => (
                  <div className="texture-row" role="row" key={item.path} data-ready={!!item.plan || undefined}>
                    <span role="cell">
                      <input
                        type="checkbox"
                        aria-label={t("settings.textures.selectRow", { name: item.relative })}
                        disabled={busy || !backendReady || !item.plan}
                        checked={selected.has(item.path)}
                        onChange={(e) => toggle(item.path, e.target.checked)}
                      />
                    </span>
                    <span role="cell" className="texture-name" title={item.path}>
                      <span className="texture-file">{item.relative}</span>
                      <span className="texture-owner">
                        {item.loaderLabel && <span className="badge">{item.loaderLabel}</span>}
                        {`${item.character} / ${item.mod}`}
                      </span>
                      <span className="texture-flags">
                        {item.flags.map((flag) => (
                          <span className="badge badge-warning" key={flag}>
                            {t(`settings.textures.flags.${flag}`)}
                          </span>
                        ))}
                      </span>
                    </span>
                    <span role="cell">{`${item.width}×${item.height}`}</span>
                    <span role="cell" className="texture-format">
                      {item.format}
                      {item.kind === "dds" && <small>{`Mip ${item.mips}`}</small>}
                    </span>
                    <span role="cell">{formatBytes(item.vram)}</span>
                    <span role="cell" className="texture-change">
                      {item.plan ? (
                        <React.Fragment>
                          <span className={item.saving >= 0 ? "is-saving" : "is-cost"}>{change(item.saving)}</span>
                          <small>{planText(item)}</small>
                        </React.Fragment>
                      ) : (
                        <small>{t(`settings.textures.reasons.${item.reason || "nothingToDo"}`)}</small>
                      )}
                    </span>
                  </div>
                ))}
              </div>
            )}
            {data.truncated > 0 && (
              <p className="settings-footnote">
                {t("settings.textures.truncated", { count: data.items.length, rest: data.truncated })}
              </p>
            )}
            {!backendReady && (
              <Notice kind="warning" role="status">
                {backendNotice}
              </Notice>
            )}
            {working === "optimize" && progress && (
              <div className="texture-progress" role="status">
                <span>{t("settings.textures.progress", { done: progress.done, total: progress.total })}</span>
                <div className="progress-track">
                  <div className="progress-fill" style={{ width: `${(progress.done / Math.max(1, progress.total)) * 100}%` }} />
                </div>
              </div>
            )}
            <div className="texture-steps">
              {STEPS.map((step) => (
                <Row
                  key={step}
                  title={t(`settings.textures.steps.${step}`)}
                  description={t(`settings.textures.steps.${step}Hint`)}
                >
                  <Switch
                    label={t(`settings.textures.steps.${step}`)}
                    data-step={step}
                    checked={steps[step]}
                    disabled={busy}
                    onChange={(on) => setStep(step, on)}
                  />
                </Row>
              ))}
            </div>
            <div className="texture-actions">
              <span>
                {t("settings.textures.selected", { count: picked.length, size: change(pickedChange) })}
              </span>
              {working === "optimize" ? (
                <Button onClick={() => window.api.texturesCancel()}>{t("settings.textures.stop")}</Button>
              ) : (
                <Button
                  primary={true}
                  data-action="optimize"
                  disabled={busy || !backendReady || !picked.length}
                  title={backendReady ? undefined : backendNotice}
                  onClick={optimize}
                >
                  {t("settings.textures.optimize")}
                </Button>
              )}
            </div>
          </Section>
          <Section id="texture-runs" title={t("settings.textures.runsTitle")}>
            {!data.runs.length && <Row title={t("settings.textures.runsEmpty")} />}
            {data.runs.map((run) => (
              <Row
                key={run.runId}
                title={t("settings.textures.run", {
                  time: new Date(run.createdAt).toLocaleString(),
                  count: run.replaced,
                })}
                description={[
                  t("settings.textures.runSizes", { before: formatBytes(run.sizeBefore), after: formatBytes(run.sizeAfter) }),
                  t(`settings.textures.runStatus.${run.status}`),
                ].filter(Boolean).join(" · ")}
              >
                <Button disabled={busy} data-action="restore" onClick={() => runAction("restore", run)}>
                  {t("settings.textures.restore")}
                </Button>
                <Button disabled={busy} danger={true} onClick={() => setDiscarding(run)}>
                  {t("settings.textures.discard")}
                </Button>
              </Row>
            ))}
          </Section>
        </React.Fragment>
      )}
      {discarding && (
        <Dialog
          title={t("settings.textures.discardTitle")}
          description={t("settings.textures.discardDescription")}
          onClose={() => setDiscarding(null)}
          actions={
            <React.Fragment>
              <Button onClick={() => setDiscarding(null)}>{t("common.actions.cancel")}</Button>
              <Button danger={true} onClick={() => runAction("discard", discarding)}>
                {t("settings.textures.discard")}
              </Button>
            </React.Fragment>
          }
        />
      )}
    </React.Fragment>
  );
}

export { TextureMemorySettings };
