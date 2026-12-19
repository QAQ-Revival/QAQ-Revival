import { t } from "../../../shared/i18n/index.mjs";
import React from "react";
import ReactDOM from "react-dom";
import { Icon } from "../../components/Icon.jsx";
import { Menu, MenuItem } from "../../components/Menu.jsx";
import {
  isNetworkDownloadFailure,
  getMarketNetdiskLinks,
} from "../../lib/downloadErrors.js";
import { recordMarketModDownload } from "../../lib/marketDownloadHistory.js";
import {
  BackgroundJobItem,
  formatDuration,
  runningJobCount,
  useBackgroundJobs,
} from "./BackgroundJobs.jsx";
const PANEL_WIDTH = 400;
const WINDOW_MARGIN = 12;
const ACTIVE_STATUSES = [
  "queued",
  "checking",
  "downloading",
  "installing",
  "paused",
];
const ENDED_STATUSES = ["completed", "error", "canceled"];
const PAUSABLE_STATUSES = ["downloading", "paused"];
const CANCELABLE_STATUSES = ["queued", "checking", "downloading", "paused"];
const SLOW_SPEED_BPS = 200 * 1024;
const SLOW_DOWNLOAD_DELAY_MS = 10 * 1e3;
function formatTaskError(message, code = "") {
  const raw = String(message || "").trim();
  if (!raw) return "";
  if (code === "DOWNLOAD_STALLED") {
    return t("downloads.errors.stalled");
  }
  if (isNetworkDownloadFailure(raw, code)) {
    return t("downloads.errors.connection");
  }
  if (
    /LOGIN_REQUIRED|SESSION_EXPIRED/.test(code) ||
    /登录|LOGIN_REQUIRED|SESSION_EXPIRED/i.test(raw)
  ) {
    return t("downloads.errors.loginRequired");
  }
  if (
    /DIRECT_DOWNLOAD_REQUIRED|SPONSOR_REQUIRED/.test(code) ||
    /全部档|最高档|高速下载|直链下载|赞助|QAQ[MR] Plus|DIRECT_DOWNLOAD_REQUIRED|SPONSOR_REQUIRED/i.test(
      raw,
    )
  ) {
    return t("downloads.errors.sourceUnavailable");
  }
  return raw;
}
function formatBytes(value) {
  const bytes = Number(value || 0);
  if (!bytes) return "";
  if (bytes >= 1024 * 1024 * 1024)
    return `${(bytes / 1024 / 1024 / 1024).toFixed(1)} GB`;
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${bytes} B`;
}
function getTaskElapsedMs(task) {
  const explicitElapsed = Number(task?.elapsedMs || 0);
  if (Number.isFinite(explicitElapsed) && explicitElapsed > 0)
    return explicitElapsed;
  const startedAt = Number(task?.downloadStartedAt || task?.createdAt || 0);
  if (!Number.isFinite(startedAt) || startedAt <= 0) return 0;
  return Date.now() - startedAt;
}
function shouldShowNetworkTip(task) {
  if (task?.status !== "downloading") return false;
  const speed = Number(task.speed || 0);
  const slowSpeed = speed > 0 && speed < SLOW_SPEED_BPS;
  const longEnough = getTaskElapsedMs(task) > SLOW_DOWNLOAD_DELAY_MS;
  return longEnough && (slowSpeed || speed === 0);
}
function isStoredDownload(task) {
  return task?.provider === "mega" || task?.provider === "archive";
}
// A market download keeps its archive after installing; it can be installed again from it until it is cleaned.
function hasMarketArchive(task) {
  return (
    !isStoredDownload(task) &&
    !!task?.archivePath &&
    (task.status === "completed" ||
      (task.status === "error" && task.code === "INSTALL_FAILED"))
  );
}
// Installs a finished download again. With several loaders it offers each one; the loader picked at download time
// is marked. The import review that follows picks the character and the way of importing.
function InstallTargetButton({ task, loaders, label, title, busy, disabled, primary, onPick }) {
  const className = `btn btn-sm${primary ? " btn-primary" : ""}`;
  const text = busy ? t("downloads.status.preparingImport") : label;
  if (!loaders.length)
    return (
      <button
        type="button"
        className={className}
        disabled={disabled}
        title={title}
        onClick={() => onPick({})}
      >
        {text}
      </button>
    );
  return (
    <Menu
      portal={true}
      className="qaqm-download-menu"
      align="end"
      minWidth={176}
      label={title}
      trigger={({ props }) => (
        <button
          type="button"
          className={className}
          disabled={disabled}
          title={title}
          {...props}
        >
          {text}
          <Icon name="chevron-down" size={12} />
        </button>
      )}
    >
      <MenuItem
        icon={<Icon name={task.loader ? "dot" : "check"} size={15} />}
        hint={t("downloads.reinstall.autoLoaderHint")}
        onClick={() => onPick({ loader: "" })}
      >
        {t("downloads.reinstall.autoLoader")}
      </MenuItem>
      {loaders.map((loader) => (
        <MenuItem
          key={loader.id}
          icon={<Icon name={loader.id === task.loader ? "check" : "dot"} size={15} />}
          hint={loader.id === task.loader ? t("downloads.reinstall.pickedAtDownload") : ""}
          onClick={() => onPick({ loader: loader.id })}
        >
          {t("downloads.reinstall.toLoader", { loader: loader.label })}
        </MenuItem>
      ))}
    </Menu>
  );
}
function taskStatus(task, percent) {
  switch (task.status) {
    case "queued":
      return {
        label: t("downloads.status.waiting"),
        className: "badge",
      };
    case "completed":
      return {
        label: t("downloads.status.completed"),
        className: "badge badge-success",
      };
    case "canceled":
      return {
        label: t("downloads.status.canceled"),
        className: "badge",
      };
    case "error":
      return {
        label: t("common.status.failed"),
        className: "badge badge-danger",
      };
    case "installing":
      return {
        label: t("downloads.status.installing"),
        className: "badge badge-info",
      };
    case "checking":
      return {
        label: t("downloads.status.verifying"),
        className: "badge badge-info",
      };
    case "paused":
      return {
        label: t("downloads.status.paused"),
        className: "badge badge-warning",
      };
    default:
      return {
        label: `${percent}%`,
        className: "qaqm-download-percent",
      };
  }
}
// The download manager: a popover under the top bar button, fed by download events.
function FloatingDownloadOrb({ onImportTask, loaders = [] }) {
  const [tasks, setTasks] = React.useState([]);
  const jobs = useBackgroundJobs();
  const endedJobCount = jobs.length - runningJobCount(jobs);
  const [panelOpen, setPanelOpen] = React.useState(false);
  const [panelAnchor, setPanelAnchor] = React.useState({
    right: WINDOW_MARGIN,
    top: 56,
  });
  const [importingTaskId, setImportingTaskId] = React.useState("");
  const [deletingTaskId, setDeletingTaskId] = React.useState("");
  const [pendingClearFiles, setPendingClearFiles] = React.useState(false);
  const [clearing, setClearing] = React.useState(false);
  const [panelError, setPanelError] = React.useState("");
  const importLock = React.useRef(false);
  const [, setClockTick] = React.useState(0);
  const panelDismissedRef = React.useRef(false);
  const pendingClearFilesRef = React.useRef(false);
  const panelRef = React.useRef(null);
  const deletedTaskIdsRef = React.useRef(new Set());
  React.useEffect(() => {
    pendingClearFilesRef.current = pendingClearFiles;
  }, [pendingClearFiles]);
  const clearableCount = tasks.filter((task) =>
    ENDED_STATUSES.includes(task.status),
  ).length;
  const activeTaskCount = tasks.length - clearableCount;
  React.useEffect(() => {
    if (!panelOpen) {
      setPendingClearFiles(false);
      setPanelError("");
    }
  }, [panelOpen]);
  React.useEffect(() => {
    if (clearableCount === 0) setPendingClearFiles(false);
  }, [clearableCount]);
  React.useEffect(() => {
    for (const request of [
      window.api.megaRevivalTasks?.(),
      window.api.attachmentTasks?.(),
    ])
      request
        ?.then((result) => {
          if (result.success)
            setTasks((previous) => [
              ...new Map(
                [...result.tasks, ...previous].map((task) => [
                  task.taskId,
                  task,
                ]),
              ).values(),
            ]);
        })
        .catch(() => {});
  }, []);
  React.useEffect(() => {
    const report = () =>
      window.dispatchEvent(
        new CustomEvent("qaqm:download-summary", {
          detail: {
            open: panelOpen,
            count:
              tasks.filter((task) => ACTIVE_STATUSES.includes(task.status))
                .length + runningJobCount(jobs),
          },
        }),
      );
    report();
    window.addEventListener("qaqm:request-download-summary", report);
    return () =>
      window.removeEventListener("qaqm:request-download-summary", report);
  }, [tasks, jobs, panelOpen]);
  React.useEffect(() => {
    const toggle = () => {
      setPanelOpen((value) => {
        panelDismissedRef.current = value;
        return !value;
      });
    };
    window.addEventListener("qaqm:toggle-download-panel", toggle);
    return () =>
      window.removeEventListener("qaqm:toggle-download-panel", toggle);
  }, []);
  React.useLayoutEffect(() => {
    if (!panelOpen) return void 0;
    const update = () => {
      const rect = document
        .querySelector(".topbar-download-button")
        ?.getBoundingClientRect();
      if (!rect) return;
      const width = Math.min(PANEL_WIDTH, window.innerWidth - WINDOW_MARGIN * 2);
      setPanelAnchor({
        right: Math.max(
          WINDOW_MARGIN,
          Math.min(
            window.innerWidth - rect.right,
            window.innerWidth - width - WINDOW_MARGIN,
          ),
        ),
        top: rect.bottom + 12,
      });
    };
    update();
    window.addEventListener("resize", update);
    return () => window.removeEventListener("resize", update);
  }, [panelOpen]);
  React.useEffect(() => {
    if (!panelOpen) return void 0;
    const close = (event) => {
      if (event.type === "keydown") {
        if (event.key !== "Escape") return;
        if (pendingClearFilesRef.current) {
          setPendingClearFiles(false);
          return;
        }
      }
      if (
        event.type === "pointerdown" &&
        (panelRef.current?.contains(event.target) ||
          event.target.closest(".topbar-download-button") ||
          event.target.closest(".qaqm-download-menu"))
      )
        return;
      panelDismissedRef.current = true;
      setPanelOpen(false);
      if (event.type === "keydown")
        document.querySelector(".topbar-download-button")?.focus();
    };
    document.addEventListener("keydown", close);
    document.addEventListener("pointerdown", close);
    return () => {
      document.removeEventListener("keydown", close);
      document.removeEventListener("pointerdown", close);
    };
  }, [panelOpen]);
  async function controlStoredDownload(task, action) {
    const result = await (
      task.provider === "archive"
        ? window.api.attachmentControl
        : window.api.megaRevivalControl
    )({
      taskId: task.taskId,
      action,
    });
    if (!result?.success)
      setTasks((previous) =>
        previous.map((item) =>
          item.taskId === task.taskId
            ? {
                ...item,
                error: result?.error || t("downloads.errors.operation"),
              }
            : item,
        ),
      );
  }
  async function handleImportTask(task, options = {}) {
    if (importLock.current) return;
    importLock.current = true;
    setImportingTaskId(task.taskId);
    setTasks((previous) =>
      previous.map((item) =>
        item.taskId === task.taskId
          ? {
              ...item,
              importError: "",
            }
          : item,
      ),
    );
    try {
      await onImportTask(task, options);
      panelDismissedRef.current = true;
      setPanelOpen(false);
    } catch (error) {
      setTasks((previous) =>
        previous.map((item) =>
          item.taskId === task.taskId
            ? {
                ...item,
                importError:
                  error.message || t("downloads.errors.prepareImport"),
              }
            : item,
        ),
      );
    } finally {
      importLock.current = false;
      setImportingTaskId("");
    }
  }
  React.useEffect(() => {
    if (!panelOpen || !tasks.some((task) => task.status === "downloading"))
      return void 0;
    const timer = window.setInterval(
      () => setClockTick((value) => value + 1),
      1e3,
    );
    return () => window.clearInterval(timer);
  }, [tasks, panelOpen]);
  React.useEffect(() => {
    if (!window.api?.onMarketDownloadProgress) return void 0;
    const off = window.api.onMarketDownloadProgress((progress) => {
      if (!progress?.taskId) return;
      if (deletedTaskIdsRef.current.has(progress.taskId)) return;
      setTasks((prev) => {
        const idx = prev.findIndex((task) => task.taskId === progress.taskId);
        const now = Date.now();
        if (idx === -1) {
          return [
            {
              ...progress,
              createdAt: now,
              downloadStartedAt: progress.status === "downloading" ? now : null,
            },
            ...prev,
          ];
        }
        const next = [...prev];
        const previous = next[idx];
        next[idx] = {
          ...previous,
          ...progress,
          downloadStartedAt:
            previous.downloadStartedAt ||
            progress.downloadStartedAt ||
            (progress.status === "downloading" ? now : null),
          updatedAt: now,
        };
        return next;
      });
      if (
        ["checking", "downloading", "installing"].includes(progress.status) &&
        !panelDismissedRef.current
      ) {
        setPanelOpen(true);
      }
    });
    return off;
  }, []);
  React.useEffect(() => {
    function onQueued(event) {
      const task = event?.detail;
      if (!task?.taskId) return;
      if (deletedTaskIdsRef.current.has(task.taskId)) return;
      setTasks((prev) => {
        if (prev.some((t2) => t2.taskId === task.taskId)) return prev;
        return [
          {
            ...task,
            createdAt: Date.now(),
          },
          ...prev,
        ];
      });
      panelDismissedRef.current = false;
      setPanelOpen(true);
    }
    window.addEventListener("qaqm:download-task-queued", onQueued);
    return () =>
      window.removeEventListener("qaqm:download-task-queued", onQueued);
  }, []);
  React.useEffect(() => {
    function onOpen() {
      panelDismissedRef.current = false;
      setPanelOpen(true);
    }
    window.addEventListener("qaqm:open-download-orb", onOpen);
    return () => window.removeEventListener("qaqm:open-download-orb", onOpen);
  }, []);
  const handlePanelClose = React.useCallback(() => {
    panelDismissedRef.current = true;
    setPanelOpen(false);
  }, []);
  const handleRetry = React.useCallback(async (task) => {
    if (isStoredDownload(task)) return controlStoredDownload(task, "retry");
    if (
      !task?.taskId ||
      !task?.retryPayload ||
      !window.api?.marketDownloadInstallMod
    )
      return;
    panelDismissedRef.current = false;
    setTasks((prev) =>
      prev.map((item) =>
        item.taskId === task.taskId
          ? {
              ...item,
              status: "queued",
              error: "",
              percent: 0,
              downloaded: 0,
              total: 0,
              speed: 0,
              updatedAt: Date.now(),
            }
          : item,
      ),
    );
    setPanelOpen(true);
    try {
      const result = await window.api.marketDownloadInstallMod({
        ...task.retryPayload,
        taskId: task.taskId,
      });
      if (result?.success) {
        recordMarketModDownload(task.retryPayload.mod);
      }
    } catch (error) {
      setTasks((prev) =>
        prev.map((item) =>
          item.taskId === task.taskId
            ? {
                ...item,
                status: "error",
                error: error?.message || t("common.errors.retryFailed"),
                updatedAt: Date.now(),
              }
            : item,
        ),
      );
    }
  }, []);
  const handleRetryInstall = React.useCallback(async (task) => {
    if (
      !task?.taskId ||
      !task?.archivePath ||
      !window.api?.marketRetryInstallDownloadedMod
    )
      return;
    setTasks((prev) =>
      prev.map((item) =>
        item.taskId === task.taskId
          ? {
              ...item,
              status: "installing",
              error: "",
              percent: 100,
              updatedAt: Date.now(),
            }
          : item,
      ),
    );
    setPanelOpen(true);
    try {
      const result = await window.api.marketRetryInstallDownloadedMod({
        taskId: task.taskId,
        archivePath: task.archivePath,
        mod: task.mod || task.retryPayload?.mod || {},
      });
      if (!result?.success) {
        setTasks((prev) =>
          prev.map((item) =>
            item.taskId === task.taskId
              ? {
                  ...item,
                  status: "error",
                  code: result?.code || item.code || "INSTALL_FAILED",
                  error:
                    result?.error || t("downloads.errors.installArchiveKept"),
                  archivePath: result?.archivePath || item.archivePath,
                  archiveFileName:
                    result?.archiveFileName || item.archiveFileName,
                  mod: result?.mod || item.mod,
                  updatedAt: Date.now(),
                }
              : item,
          ),
        );
      } else {
        recordMarketModDownload(task.mod || task.retryPayload?.mod);
      }
    } catch (error) {
      setTasks((prev) =>
        prev.map((item) =>
          item.taskId === task.taskId
            ? {
                ...item,
                status: "error",
                code: item.code || "INSTALL_FAILED",
                error:
                  error?.message ||
                  t("downloads.errors.retryInstallArchiveKept"),
                updatedAt: Date.now(),
              }
            : item,
        ),
      );
    }
  }, []);
  const handleOpenArchiveFolder = React.useCallback(async (task) => {
    if (isStoredDownload(task)) {
      const result = await (
        task.provider === "archive"
          ? window.api.attachmentOpen
          : window.api.megaRevivalOpen
      )(task.taskId);
      if (!result.success) {
        setTasks((previous) =>
          previous.map((item) =>
            item.taskId === task.taskId
              ? {
                  ...item,
                  error: result.error || t("downloads.errors.openSourceFolder"),
                }
              : item,
          ),
        );
      }
      return;
    }
    if (!task?.archivePath || !window.api?.marketOpenDownloadedArchiveFolder)
      return;
    const result = await window.api.marketOpenDownloadedArchiveFolder({
      archivePath: task.archivePath,
    });
    if (!result?.success) {
      setTasks((prev) =>
        prev.map((item) =>
          item.taskId === task.taskId
            ? {
                ...item,
                error: result?.error || t("downloads.errors.openSourceFolder"),
                updatedAt: Date.now(),
              }
            : item,
        ),
      );
    }
  }, []);
  const handlePauseToggle = React.useCallback(async (task) => {
    if (isStoredDownload(task))
      return controlStoredDownload(
        task,
        task.status === "paused" ? "resume" : "pause",
      );
    if (!task?.taskId || !window.api?.marketDownloadControl) return;
    const paused = task.status === "paused";
    const nextStatus = paused ? "downloading" : "paused";
    setTasks((prev) =>
      prev.map((item) =>
        item.taskId === task.taskId
          ? {
              ...item,
              status: nextStatus,
              updatedAt: Date.now(),
            }
          : item,
      ),
    );
    const result = await window.api.marketDownloadControl({
      taskId: task.taskId,
      action: paused ? "resume" : "pause",
    });
    if (!result?.success) {
      setTasks((prev) =>
        prev.map((item) =>
          item.taskId === task.taskId
            ? {
                ...item,
                status: task.status,
                error: result?.error || t("downloads.errors.controlTask"),
                updatedAt: Date.now(),
              }
            : item,
        ),
      );
    }
  }, []);
  const handleCancel = React.useCallback(async (task) => {
    if (isStoredDownload(task)) return controlStoredDownload(task, "cancel");
    if (!task?.taskId || !window.api?.marketDownloadControl) return;
    setTasks((prev) =>
      prev.map((item) =>
        item.taskId === task.taskId
          ? {
              ...item,
              status: "canceled",
              error: t("downloads.status.canceledNotice"),
              updatedAt: Date.now(),
            }
          : item,
      ),
    );
    const result = await window.api.marketDownloadControl({
      taskId: task.taskId,
      action: "cancel",
    });
    if (!result?.success) {
      setTasks((prev) =>
        prev.map((item) =>
          item.taskId === task.taskId
            ? {
                ...item,
                status: "error",
                error: result?.error || t("downloads.errors.cancel"),
                updatedAt: Date.now(),
              }
            : item,
        ),
      );
    }
  }, []);
  const handleDeleteTask = React.useCallback(async (task, deleteFiles = false) => {
    if (!task?.taskId) return;
    setPanelError("");
    setTasks((previous) =>
      previous.map((item) =>
        item.taskId === task.taskId
          ? {
              ...item,
              deleteError: "",
            }
          : item,
      ),
    );
    if (isStoredDownload(task)) {
      setDeletingTaskId(task.taskId);
      try {
        const result = await (
          task.provider === "archive"
            ? window.api.attachmentControl
            : window.api.megaRevivalControl
        )({
          taskId: task.taskId,
          action: "delete",
          deleteFiles,
        });
        if (!result?.success) {
          setTasks((previous) =>
            previous.map((item) =>
              item.taskId === task.taskId
                ? {
                    ...item,
                    deleteError:
                      result?.error || t("downloads.errors.deleteTask"),
                  }
                : item,
            ),
          );
          return;
        }
        deletedTaskIdsRef.current.add(task.taskId);
        setTasks((previous) =>
          previous.filter((item) => item.taskId !== task.taskId),
        );
      } catch (error) {
        setTasks((previous) =>
          previous.map((item) =>
            item.taskId === task.taskId
              ? {
                  ...item,
                  deleteError:
                    error?.message || t("downloads.errors.deleteTask"),
                }
              : item,
          ),
        );
      } finally {
        setDeletingTaskId((current) =>
          current === task.taskId ? "" : current,
        );
      }
      return;
    }
    if (deleteFiles && hasMarketArchive(task)) {
      setDeletingTaskId(task.taskId);
      let failure = "";
      try {
        const result = await window.api.marketRemoveDownloadedArchive({
          archivePath: task.archivePath,
        });
        if (!result?.success)
          failure = result?.error || t("downloads.errors.deleteTask");
      } catch (error) {
        failure = error?.message || t("downloads.errors.deleteTask");
      } finally {
        setDeletingTaskId((current) => (current === task.taskId ? "" : current));
      }
      if (failure) {
        setTasks((previous) =>
          previous.map((item) =>
            item.taskId === task.taskId ? { ...item, deleteError: failure } : item,
          ),
        );
        return;
      }
    }
    deletedTaskIdsRef.current.add(task.taskId);
    setTasks((prev) => prev.filter((item) => item.taskId !== task.taskId));
    if (
      ACTIVE_STATUSES.includes(task.status) &&
      window.api?.marketDownloadControl
    ) {
      await window.api
        .marketDownloadControl({
          taskId: task.taskId,
          action: "cancel",
        })
        .catch(() => {});
    }
  }, []);
  const handleClearTasks = React.useCallback(
    async (deleteFiles = false) => {
      if (clearing) return;
      const ended = tasks.filter((task) =>
        ENDED_STATUSES.includes(task.status),
      );
      if (!ended.length && !endedJobCount) {
        setPendingClearFiles(false);
        return;
      }
      setClearing(true);
      setPanelError("");
      try {
        // Finished background jobs have no files; their records go with the download records.
        const requests = endedJobCount
          ? [window.api.jobsClear().then((result) => ({ ...result, removedIds: [] }))]
          : [];
        // Market archives kept for installing again are deleted one by one; a failure keeps the task.
        const marketFailures = new Map();
        if (deleteFiles) {
          for (const task of ended.filter(hasMarketArchive)) {
            try {
              const result = await window.api.marketRemoveDownloadedArchive({
                archivePath: task.archivePath,
              });
              if (!result?.success)
                marketFailures.set(task.taskId, result?.error || "");
            } catch (error) {
              marketFailures.set(task.taskId, error?.message || "");
            }
          }
        }
        if (marketFailures.size)
          requests.push(
            Promise.resolve({
              success: true,
              removedIds: [],
              failed: [...marketFailures].map(([taskId, error]) => ({ taskId, error })),
            }),
          );
        if (
          ended.some((task) => task.provider === "archive") &&
          window.api.attachmentClear
        ) {
          requests.push(window.api.attachmentClear({ deleteFiles }));
        }
        if (
          ended.some((task) => task.provider === "mega") &&
          window.api.megaRevivalClear
        ) {
          requests.push(window.api.megaRevivalClear({ deleteFiles }));
        }
        const results = await Promise.all(requests);
        const removedIds = new Set(
          ended
            .filter(
              (task) =>
                !isStoredDownload(task) && !marketFailures.has(task.taskId),
            )
            .map((task) => task.taskId),
        );
        const failedMap = new Map();
        let topError = "";
        for (const result of results) {
          if (!result?.success) {
            topError =
              topError || result?.error || t("downloads.errors.clearTasks");
            continue;
          }
          for (const id of result.removedIds || []) removedIds.add(id);
          for (const failure of result.failed || []) {
            if (failure?.taskId) failedMap.set(failure.taskId, failure.error);
          }
        }
        for (const id of removedIds) deletedTaskIdsRef.current.add(id);
        setTasks((previous) =>
          previous
            .filter((item) => !removedIds.has(item.taskId))
            .map((item) =>
              failedMap.has(item.taskId)
                ? {
                    ...item,
                    deleteError:
                      failedMap.get(item.taskId) ||
                      t("downloads.errors.deleteTask"),
                  }
                : item,
            ),
        );
        if (failedMap.size > 0) {
          setPanelError(
            t("downloads.errors.clearFilesPartial", {
              count: failedMap.size,
            }),
          );
        } else if (topError) {
          setPanelError(topError);
        }
        setPendingClearFiles(false);
      } catch (error) {
        setPanelError(error?.message || t("downloads.errors.clearTasks"));
      } finally {
        setClearing(false);
      }
    },
    [clearing, tasks, endedJobCount],
  );
  const handleOpenInstalledTask = React.useCallback((task) => {
    if (task?.integratedPackage || task?.modMode === "integrated") return;
    const characterName =
      task?.characterName || task?.retryPayload?.mod?.characterName;
    const modName = task?.modName || task?.name;
    if (!characterName || !modName) return;
    window.dispatchEvent(
      new CustomEvent("qaqm-open-manager-target", {
        detail: {
          characterName,
          modName,
          gameId: task?.gameId || task?.retryPayload?.mod?.gameId || null,
        },
      }),
    );
    setPanelOpen(false);
  }, []);
  const handleOpenNetdisk = React.useCallback((link) => {
    if (!link?.url) return;
    window.api?.openExternalUrl?.(link.url);
    navigator.clipboard.writeText(link.url).catch(() => {});
  }, []);
  if (!panelOpen) return null;
  const node = (
    <div
      ref={panelRef}
      className="qaqm-download-panel"
      style={{
        top: panelAnchor.top,
        right: panelAnchor.right,
        maxHeight: `calc(100vh - ${panelAnchor.top + WINDOW_MARGIN}px)`,
      }}
      role="region"
      aria-label={t("downloads.center.title")}
    >
      <div className="qaqm-download-panel-head">
        <strong>{t("downloads.center.title")}</strong>
        {(tasks.length > 0 || jobs.length > 0) && (
          <Menu
            portal={true}
            className="qaqm-download-menu"
            align="end"
            minWidth={164}
            label={t("downloads.actions.clearMenu")}
            trigger={({ props }) => (
              <button
                type="button"
                className="btn btn-sm btn-ghost qaqm-download-clear-trigger"
                disabled={clearableCount + endedJobCount === 0 || clearing}
                title={
                  clearableCount + endedJobCount > 0
                    ? t("downloads.actions.clearMenu")
                    : t("downloads.hints.noClearableTasks")
                }
                aria-label={t("downloads.actions.clearMenu")}
                {...props}
              >
                {t("downloads.actions.clear")}
                <Icon name="chevron-down" size={12} />
              </button>
            )}
          >
            <MenuItem
              icon={<Icon name="x" size={15} />}
              disabled={clearableCount + endedJobCount === 0 || clearing}
              onClick={() => handleClearTasks(false)}
            >
              {t("downloads.actions.clearRecords")}
            </MenuItem>
            <MenuItem
              danger={true}
              icon={<Icon name="trash" size={15} />}
              disabled={clearableCount === 0 || clearing}
              onClick={() => {
                setPanelError("");
                setPendingClearFiles(true);
              }}
            >
              {t("downloads.actions.clearRecordsAndFiles")}
            </MenuItem>
          </Menu>
        )}
        <button
          type="button"
          className="icon-btn icon-btn-sm"
          onClick={() => {
            try {
              sessionStorage.setItem("qaqm.settings.category", "downloads");
            } catch {}
            window.dispatchEvent(
              new CustomEvent("qaqm:settings-section", {
                detail: {
                  category: "downloads",
                },
              }),
            );
            window.dispatchEvent(
              new CustomEvent("qaqm-navigate", {
                detail: {
                  tab: "settings",
                },
              }),
            );
            setPanelOpen(false);
          }}
          aria-label={t("downloads.tasks.settings")}
          title={t("downloads.tasks.settings")}
        >
          <Icon name="gear" size={15} />
        </button>
        <button
          type="button"
          className="icon-btn icon-btn-sm"
          onClick={handlePanelClose}
          aria-label={t("common.actions.close")}
          title={t("common.actions.close")}
        >
          <Icon name="x" size={15} />
        </button>
      </div>
      {pendingClearFiles && clearableCount > 0 && (
        <div className="qaqm-download-confirm" role="alertdialog" aria-label={t("downloads.actions.clearRecordsAndFiles")}>
          <div className="qaqm-download-confirm-copy">
            <Icon name="alert" size={15} />
            <div>
              <div>
                {t("downloads.hints.confirmClearFilesTitle", {
                  count: clearableCount,
                })}
              </div>
              {activeTaskCount > 0 && (
                <div className="qaqm-download-confirm-note">
                  {t("downloads.hints.confirmClearFilesActiveKept", {
                    count: activeTaskCount,
                  })}
                </div>
              )}
            </div>
          </div>
          <div className="qaqm-download-confirm-actions">
            <button
              type="button"
              className="btn btn-sm"
              disabled={clearing}
              onClick={() => setPendingClearFiles(false)}
            >
              {t("common.actions.cancel")}
            </button>
            <button
              type="button"
              className="btn btn-sm btn-danger"
              disabled={clearing}
              onClick={() => handleClearTasks(true)}
            >
              {clearing
                ? t("downloads.actions.clearing")
                : t("downloads.actions.confirmClearAndDelete")}
            </button>
          </div>
        </div>
      )}
      {panelError && (
        <div className="qaqm-download-banner" role="alert">
          <Icon name="alert" size={14} />
          <span>{panelError}</span>
          <button
            type="button"
            className="icon-btn icon-btn-sm"
            aria-label={t("common.actions.close")}
            onClick={() => setPanelError("")}
          >
            <Icon name="x" size={13} />
          </button>
        </div>
      )}
      <div className="qaqm-download-list">
        {tasks.length === 0 && jobs.length === 0 && (
          <div className="empty-state qaqm-download-empty">
            <div className="empty-title">{t("downloads.empty")}</div>
          </div>
        )}
        {jobs.length > 0 && (
          <div className="qaqm-download-section">{t("downloads.center.jobs")}</div>
        )}
        {jobs.map((job) => (
          <BackgroundJobItem job={job} key={job.id} />
        ))}
        {jobs.length > 0 && tasks.length > 0 && (
          <div className="qaqm-download-section">{t("downloads.center.downloads")}</div>
        )}
        {tasks.map((task) => {
          const taskPercent = Math.max(
            0,
            Math.min(100, Number(task.percent) || 0),
          );
          const isIntegratedPackage =
            !!task.integratedPackage || task.modMode === "integrated";
          const canOpenInstalled =
            task.status === "completed" &&
            !isIntegratedPackage &&
            (task.characterName || task.retryPayload?.mod?.characterName);
          const canRetryInstall =
            task.status === "error" &&
            task.archivePath &&
            task.code === "INSTALL_FAILED";
          const canReinstall = hasMarketArchive(task);
          const canOpenArchive =
            task.archivePath &&
            (task.status === "error" ||
              canReinstall ||
              (isStoredDownload(task) &&
                ["completed", "paused", "canceled"].includes(task.status)));
          const canRetryDownload =
            (task.status === "error" ||
              (isStoredDownload(task) && task.status === "canceled")) &&
            task.retryPayload;
          const canImport =
            isStoredDownload(task) &&
            task.status === "completed" &&
            task.archivePath &&
            (task.provider !== "archive" || task.canImport);
          const networkTip =
            task.provider !== "mega" && shouldShowNetworkTip(task);
          const networkFailure =
            task.provider !== "mega" &&
            task.status === "error" &&
            (task.code === "DOWNLOAD_STALLED" ||
              isNetworkDownloadFailure(task.error, task.code));
          const waitingForFirstData =
            task.status === "downloading" &&
            taskPercent === 0 &&
            Number(task.downloaded || 0) === 0 &&
            Number(task.speed || 0) === 0;
          const netdiskLinks = networkFailure
            ? getMarketNetdiskLinks(task.mod || task.retryPayload?.mod)
            : [];
          const status = taskStatus(task, taskPercent);
          const meta =
            task.status === "canceled"
              ? ""
              : task.error
                ? formatTaskError(task.error, task.code)
                : waitingForFirstData
                  ? t("downloads.status.awaitingData")
                  : isIntegratedPackage
                    ? t("downloads.status.integratedInstalled", {
                        characterCount: task.characterCount || 0,
                        modCount: task.modCount || 0,
                      })
                    : task.renamedDueToDuplicate
                      ? t("downloads.status.nameConflictResolved", {
                          modName:
                            task.modName ||
                            task.name ||
                            t("downloads.tasks.newMod"),
                        })
                      : [
                          formatBytes(task.downloaded),
                          task.speed ? `${formatBytes(task.speed)}/s` : "",
                          task.status === "completed" &&
                          task.createdAt &&
                          task.updatedAt > task.createdAt
                            ? t("downloads.jobs.took", {
                                duration: formatDuration(
                                  task.updatedAt - task.createdAt,
                                ),
                              })
                            : "",
                        ]
                          .filter(Boolean)
                          .join(" · ");
          const taskBusy = deletingTaskId === task.taskId || clearing;
          return (
            <div
              className={`qaqm-download-item status-${task.status || "queued"}`}
              key={task.taskId}
            >
              <div className="qaqm-download-item-top">
                <span
                  className="qaqm-download-name"
                  title={task.name || task.fileName}
                >
                  {task.name ||
                    task.fileName ||
                    t("downloads.tasks.modDownload")}
                </span>
                <span className={status.className}>{status.label}</span>
                <Menu
                  portal={true}
                  className="qaqm-download-menu"
                  align="end"
                  minWidth={156}
                  label={t("downloads.actions.deleteTask")}
                  trigger={({ props }) => (
                    <button
                      type="button"
                      className="icon-btn icon-btn-sm qaqm-download-task-delete"
                      title={t("downloads.actions.deleteTask")}
                      aria-label={t("downloads.actions.deleteTask")}
                      disabled={taskBusy}
                      {...props}
                    >
                      <Icon name="trash" size={14} />
                    </button>
                  )}
                >
                  <MenuItem
                    icon={<Icon name="x" size={15} />}
                    disabled={taskBusy}
                    onClick={() => handleDeleteTask(task, false)}
                  >
                    {t("downloads.actions.deleteTaskOnly")}
                  </MenuItem>
                  {(isStoredDownload(task) || canReinstall) && (
                    <MenuItem
                      danger={true}
                      icon={<Icon name="trash" size={15} />}
                      disabled={taskBusy}
                      onClick={() => handleDeleteTask(task, true)}
                    >
                      {t("downloads.actions.deleteTaskAndFiles")}
                    </MenuItem>
                  )}
                </Menu>
              </div>
              {task.status !== "canceled" && (
                <div className="progress-track">
                  <div
                    className="progress-fill"
                    style={{
                      width: `${taskPercent}%`,
                    }}
                  />
                </div>
              )}
              {meta && (
                <div
                  className={`qaqm-download-meta ${task.status === "error" ? "is-error" : ""}`}
                >
                  {meta}
                </div>
              )}
              {networkTip && (
                <div className="qaqm-download-tip">
                  {t("downloads.hints.slowNetwork")}
                </div>
              )}
              {task.provider === "mega" && (
                <div className="qaqm-download-meta">
                  {[
                    task.currentFile,
                    task.filesTotal
                      ? t("downloads.status.fileProgress", {
                          filesCompleted: task.filesCompleted || 0,
                          filesTotal: task.filesTotal,
                        })
                      : t("downloads.status.resolvingMega"),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </div>
              )}
              {task.importError && (
                <div className="qaqm-download-tip is-danger" role="alert">
                  {task.importError}
                </div>
              )}
              {task.deleteError && (
                <div className="qaqm-download-tip is-danger" role="alert">
                  {task.deleteError}
                </div>
              )}
              {task.provider !== "mega" &&
                task.status === "error" &&
                task.archivePath && (
                  <div className="qaqm-download-meta">
                    {t("downloads.hints.archiveKept")}
                  </div>
                )}
              {(PAUSABLE_STATUSES.includes(task.status) ||
                CANCELABLE_STATUSES.includes(task.status) ||
                canRetryDownload ||
                canRetryInstall ||
                canOpenArchive ||
                canOpenInstalled ||
                canImport ||
                canReinstall ||
                netdiskLinks.length > 0) && (
                <div className="qaqm-download-task-actions">
                  {PAUSABLE_STATUSES.includes(task.status) && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => handlePauseToggle(task)}
                    >
                      <Icon
                        name={task.status === "paused" ? "play" : "pause"}
                        size={13}
                      />
                      {task.status === "paused"
                        ? t("common.actions.continue")
                        : t("downloads.actions.pause")}
                    </button>
                  )}
                  {CANCELABLE_STATUSES.includes(task.status) && (
                    <button
                      type="button"
                      className="btn btn-sm btn-ghost"
                      onClick={() => handleCancel(task)}
                    >
                      {t("common.actions.cancel")}
                    </button>
                  )}
                  {canRetryDownload && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => handleRetry(task)}
                    >
                      {t("downloads.actions.retryDownload")}
                    </button>
                  )}
                  {netdiskLinks.map((link) => (
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => handleOpenNetdisk(link)}
                      key={link.source}
                    >
                      {link.label}
                    </button>
                  ))}
                  {canRetryInstall && (
                    <button
                      type="button"
                      className="btn btn-sm btn-primary"
                      onClick={() => handleRetryInstall(task)}
                    >
                      {t("downloads.actions.retryInstall")}
                    </button>
                  )}
                  {canOpenArchive && (
                    <button
                      type="button"
                      className="btn btn-sm btn-ghost"
                      onClick={() => handleOpenArchiveFolder(task)}
                    >
                      {t("characters.actions.openSource")}
                    </button>
                  )}
                  {canOpenInstalled && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => handleOpenInstalledTask(task)}
                    >
                      {t("downloads.actions.openManager")}
                    </button>
                  )}
                  {(canImport || canReinstall) && (
                    <InstallTargetButton
                      task={task}
                      loaders={loaders}
                      primary={canImport}
                      label={
                        canImport
                          ? t("characters.import.title")
                          : t("downloads.reinstall.action")
                      }
                      title={
                        canImport
                          ? t("downloads.actions.importToCurrentGame")
                          : t("downloads.reinstall.hint")
                      }
                      busy={importingTaskId === task.taskId}
                      disabled={!!importingTaskId || taskBusy}
                      onPick={(options) => handleImportTask(task, options)}
                    />
                  )}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
  return ReactDOM.createPortal(node, document.body);
}
export { FloatingDownloadOrb };
