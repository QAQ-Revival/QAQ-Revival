import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import { Icon } from "../../components/Icon.jsx";

const RUNNING = "running";

function formatBytes(value) {
  const bytes = Number(value || 0);
  if (bytes >= 1024 * 1024 * 1024)
    return `${(bytes / 1024 / 1024 / 1024).toFixed(1)} GB`;
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${bytes} B`;
}
function formatDuration(ms) {
  const seconds = Math.max(0, Math.round(Number(ms || 0) / 1000));
  if (seconds < 60) return t("downloads.jobs.seconds", { value: seconds });
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60)
    return t("downloads.jobs.minutes", { minutes, seconds: seconds % 60 });
  return t("downloads.jobs.hours", {
    hours: Math.floor(minutes / 60),
    minutes: minutes % 60,
  });
}

// The task list's running and recent jobs, as the main process reports them.
function useBackgroundJobs() {
  const [jobs, setJobs] = React.useState([]);
  React.useEffect(() => {
    let live = true;
    window.api.jobsList?.()
      .then((result) => {
        if (live && result?.success) setJobs(result.jobs || []);
      })
      .catch(() => {});
    const off = window.api.onJobsChanged?.((data) => setJobs(data?.jobs || []));
    return () => {
      live = false;
      off?.();
    };
  }, []);
  return jobs;
}
const runningJobCount = (jobs) => jobs.filter((job) => job.status === RUNNING).length;

function JobLog({ id }) {
  const [lines, setLines] = React.useState([]);
  const ref = React.useRef(null);
  React.useEffect(() => {
    let live = true;
    // `end` counts the lines the job has written; a batch only adds the lines past the ones already shown.
    let shown = -1;
    const add = (lines, end) => {
      if (shown < 0 || end <= shown) return;
      const fresh = lines.slice(Math.max(0, lines.length - (end - shown)));
      shown = end;
      setLines((previous) => [...previous, ...fresh].slice(-500));
    };
    const early = [];
    const off = window.api.onJobsLog?.((data) => {
      if (data?.id !== id) return;
      if (shown < 0) early.push(data);
      else add(data.lines || [], Number(data.end) || 0);
    });
    window.api.jobsLog?.(id)
      .then((result) => {
        if (!live) return;
        shown = Number(result?.end) || 0;
        setLines((result?.lines || []).slice(-500));
        for (const data of early) add(data.lines || [], Number(data.end) || 0);
      })
      .catch(() => {});
    return () => {
      live = false;
      off?.();
    };
  }, [id]);
  React.useLayoutEffect(() => {
    if (ref.current) ref.current.scrollTop = ref.current.scrollHeight;
  }, [lines]);
  return (
    <pre ref={ref} className="qaqm-job-log" aria-label={t("downloads.jobs.log")}>
      {lines.join("\n")}
    </pre>
  );
}

function BackgroundJobItem({ job }) {
  const [expanded, setExpanded] = React.useState(false);
  const [error, setError] = React.useState("");
  const [, tick] = React.useState(0);
  const running = job.status === RUNNING;
  React.useEffect(() => {
    if (!running) return void 0;
    const timer = window.setInterval(() => tick((value) => value + 1), 1e3);
    return () => window.clearInterval(timer);
  }, [running]);
  const progress = job.progress || {};
  const total = Number(progress.total || 0);
  const done = Number(progress.done || 0);
  const percent = total > 0 ? Math.min(100, Math.round((done / total) * 100)) : null;
  const elapsed = (job.endedAt || Date.now()) - job.startedAt;
  const status = {
    running: { label: percent === null ? t("downloads.jobs.status.running") : `${percent}%`, className: percent === null ? "badge badge-info" : "qaqm-download-percent" },
    completed: { label: t("downloads.status.completed"), className: "badge badge-success" },
    error: { label: t("common.status.failed"), className: "badge badge-danger" },
    canceled: { label: t("downloads.status.canceled"), className: "badge" },
  }[job.status] || { label: job.status, className: "badge" };
  const meta = running
    ? [
        progress.phase ? t(progress.phase, progress.values || {}) : "",
        total > 0
          ? progress.bytes
            ? `${formatBytes(done)} / ${formatBytes(total)}`
            : `${done} / ${total}`
          : "",
        formatDuration(elapsed),
      ]
    : [t("downloads.jobs.took", { duration: formatDuration(elapsed) })];
  async function act(call, failure) {
    setError("");
    try {
      const result = await call();
      if (!result?.success) setError(result?.error || failure);
    } catch (reason) {
      setError(reason?.message || failure);
    }
  }
  return (
    <div className={`qaqm-download-item status-${job.status}`}>
      <div className="qaqm-download-item-top">
        <Icon name="activity" size={14} />
        <span className="qaqm-download-name" title={t(job.title, job.values || {})}>
          {t(job.title, job.values || {})}
        </span>
        <span className={status.className}>{status.label}</span>
        {!running && (
          <button
            type="button"
            className="icon-btn icon-btn-sm qaqm-download-task-delete"
            title={t("downloads.jobs.remove")}
            aria-label={t("downloads.jobs.remove")}
            onClick={() => act(() => window.api.jobsRemove(job.id), t("downloads.jobs.errors.remove"))}
          >
            <Icon name="x" size={14} />
          </button>
        )}
      </div>
      {(running || job.status === "completed") && (
        <div className="progress-track">
          <div
            className="progress-fill"
            style={{ width: `${job.status === "completed" ? 100 : percent || 0}%` }}
          />
        </div>
      )}
      <div className="qaqm-download-meta">{meta.filter(Boolean).join(" · ")}</div>
      {job.status === "error" && job.error && (
        <div className="qaqm-download-meta is-error">{job.error}</div>
      )}
      {error && (
        <div className="qaqm-download-tip is-danger" role="alert">
          {error}
        </div>
      )}
      {(job.cancelable || job.logCount > 0) && (
        <div className="qaqm-download-task-actions">
          {job.cancelable && (
            <button
              type="button"
              className="btn btn-sm btn-ghost"
              onClick={() => act(() => window.api.jobsCancel(job.id), t("downloads.jobs.errors.cancel"))}
            >
              {t("common.actions.cancel")}
            </button>
          )}
          {job.logCount > 0 && (
            <button
              type="button"
              className="btn btn-sm btn-ghost"
              aria-expanded={expanded}
              onClick={() => setExpanded((value) => !value)}
            >
              <Icon name="terminal" size={13} />
              {expanded ? t("downloads.jobs.hideLog") : t("downloads.jobs.showLog")}
            </button>
          )}
        </div>
      )}
      {expanded && job.logCount > 0 && <JobLog id={job.id} />}
    </div>
  );
}

export { BackgroundJobItem, formatDuration, runningJobCount, useBackgroundJobs };
