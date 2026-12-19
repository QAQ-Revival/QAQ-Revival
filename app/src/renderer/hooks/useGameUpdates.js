import React from "react";
import { usePageResult } from "./usePageResult.js";
import { t } from "../../shared/i18n/index.mjs";
import { gameUpdateItems } from "../lib/gameUpdateItems.js";
import { usesXxmi } from "../features/settings/gamePages.js";
import { openSettings } from "../features/settings/settingsPreferences.js";

const GameUpdates = React.createContext(null);
export const useGameUpdates = () => React.useContext(GameUpdates);

function resultOf(value) {
  if (!value?.success) throw Error(value?.error || t("common.errors.operationFailed"));
  return value;
}

function readers(gameId) {
  const api = window.api;
  return {
    ...(usesXxmi(gameId) && { mi: () => api.xxmiStatus(gameId) }),
    ...(gameId === "endfield" && {
      efmr: api.efmrStatus, vulkan: api.efmiVulkanStatus, eff: api.effStatus, hdr: api.endfieldHdrStatus,
    }),
    ...(gameId === "wuthering-waves" && { dx12: api.wuwaDx12Status }),
  };
}

// Mounted once above the top bar and settings. A check supplies all finished views.
// Local reads restore the catalogs on startup and reconcile only the source that changed.
export function GameUpdatesProvider({ game, children }) {
  const gameId = game?.id;
  const [record, setRecord] = React.useState(null);
  const [views, setViews] = React.useState({});
  const [errors, setErrors] = React.useState({});
  const [working, setWorking] = React.useState(null);
  const [preview, setPreview] = React.useState(null);
  const [target, setTarget] = React.useState(null);
  const active = React.useRef(gameId);
  active.current = gameId;
  const lock = React.useRef(false);
  const sequence = React.useRef({});
  const state = record?.gameId === gameId ? record : null;
  const sources = React.useMemo(() => readers(gameId), [gameId]);
  const publish = React.useCallback((values) => {
    if (active.current !== gameId) return;
    for (const id of Object.keys(values)) sequence.current[id] = {};
    setViews(previous => ({ ...previous, ...values }));
    setErrors(previous => {
      const next = { ...previous };
      for (const id of Object.keys(values)) delete next[id];
      return next;
    });
  }, [gameId]);
  const refresh = React.useCallback(async (id) => {
    if (!sources[id] || active.current !== gameId) return;
    const token = {};
    sequence.current[id] = token;
    try {
      const value = resultOf(await sources[id]());
      if (sequence.current[id] === token) publish({ [id]: value });
    } catch (error) {
      if (sequence.current[id] === token)
        setErrors(previous => ({ ...previous, [id]: error.message }));
    }
  }, [sources, gameId, publish]);
  const ensure = React.useCallback((id) => {
    if (!sequence.current[id]) refresh(id);
  }, [refresh]);
  const check = React.useCallback(async (manual = false) => {
    if (!gameId || (manual && lock.current)) return;
    try {
      const result = resultOf(await (lock.current ? window.api.gameUpdateState(gameId)
        : window.api.gameUpdateCheck({ gameId, manual })));
      if (active.current === gameId) {
        setRecord(result);
        setErrors(previous => ({ ...previous, check: "" }));
      }
    } catch (error) {
      if (active.current === gameId) setErrors(previous => ({ ...previous, check: error.message }));
    }
  }, [gameId]);
  React.useLayoutEffect(() => {
    setRecord(null);
    setViews({});
    setErrors({});
    setPreview(null);
    setTarget(null);
    if (!gameId) return;
    const off = window.api.onGameUpdatesChanged(({ snapshots, ...value }) => {
      if (value.gameId !== gameId) return;
      setRecord(value);
      if (snapshots) publish(snapshots);
    });
    const offChanged = window.api.onXxmiChanged((event) => {
      if (lock.current || event?.gameId !== gameId) return;
      // EFF also announces changes to its Mods. They do not invalidate the
      // Launcher, GPU or Windows HDR inspection.
      if (event.source && event.source !== "vulkan") {
        refresh(event.source);
        // The native HDR settings are EFMR's files.
        if (event.source === "efmr") refresh("hdr");
      } else for (const id of Object.keys(sources)) refresh(id);
    });
    // A fresh check delivers the views with the event. When throttled, disabled
    // or offline, recover the remaining local catalogs without another check.
    let canceled = false;
    check().then(() => {
      if (!canceled) for (const id of Object.keys(sources)) ensure(id);
    });
    const timer = setInterval(() => check(), 10 * 60 * 1000);
    return () => {
      canceled = true;
      sequence.current = {};
      off();
      offChanged();
      clearInterval(timer);
    };
  }, [gameId, game?.gamePath, game?.modLoaderPath, game?.modFolderPath, sources, check, refresh, ensure, publish]);
  // Switching a loader, here or from the launch menu, decides which loader is current and so what EFMR and HDR
  // report. Only views already read are refreshed.
  const loaderState = (game?.modLoaders || []).map(loader => `${loader.id}:${loader.primary}:${loader.enabled}`).join();
  const seenLoaders = React.useRef(loaderState);
  React.useEffect(() => {
    if (seenLoaders.current === loaderState) return;
    seenLoaders.current = loaderState;
    for (const id of ["efmr", "hdr"]) if (sequence.current[id]) refresh(id);
  }, [loaderState, refresh]);

  async function configure(patch) {
    try {
      const result = resultOf(await window.api.gameUpdateConfigure({
        gameId, enabled: state?.enabled !== false, region: state?.region || "auto", ...patch,
      }));
      if (active.current !== gameId) return;
      setRecord(result);
      if (result.enabled) await check();
    } catch (error) {
      if (active.current === gameId) setErrors(previous => ({ ...previous, check: error.message }));
    }
  }

  // Use the same operation and disk refresh from a row and from the queue.
  async function perform(source, action, id = source) {
    if (lock.current || active.current !== gameId) throw Error(t("settings.mi.busy"));
    lock.current = true;
    setWorking(id);
    const before = sequence.current[source];
    let result;
    try {
      result = resultOf(await action());
      if (result.pending) throw Error(result.pending);
      return result;
    } finally {
      if (active.current === gameId) {
        if (result?.updates || result?.forkUpdates) publish({ [source]: result });
        else if (source !== "mi" || sequence.current[source] === before) await refresh(source);
        if (source === "vulkan" && !result?.updates) {
          refresh("mi");
          refresh("eff");
          refresh("hdr");
        }
        // The native HDR settings are EFMR's files.
        if (source === "efmr") refresh("hdr");
      }
      lock.current = false;
      setWorking(null);
    }
  }

  const items = gameUpdateItems(gameId, state, state ? views : {});
  const counts = {};
  for (const item of items) counts[item.section] = (counts[item.section] || 0) + 1;
  const activeBackend = gameId === "endfield"
    ? views.vulkan?.backend ?? game?.efmiBackend ?? (game?.efmiVulkanEnabled ? "vulkan" : "dx11")
    : (views.dx12?.enabled ?? game?.wuwaDx12Enabled) ? "dx12" : "dx11";
  const details = (item) => {
    if (item?.backend) setPreview(item.backend);
    setTarget(item || null);
    openSettings({ section: item?.section || "game-updates" });
  };
  const partial = !!(state?.miError || views.mi?.workerError || state?.failedSources?.length || state?.client?.state === "error" ||
    state?.components?.some(item => item.error) || Object.values(errors).some(Boolean) ||
    Object.values(views).some(view => view.updates?.error || view.forkUpdates?.error || view.nativeUpdates?.error ||
      Object.keys(view.updates?.errors || {}).length || view.channel?.forkUpdates?.error ||
      view.fork?.components?.some(item => item.forkUpdates?.error)));
  const value = {
    state, views, errors, error: errors.check, check, configure, refresh, ensure, perform,
    working, busy: !!working || !!state?.checking, items, counts, partial,
    activeBackend, backend: preview || activeBackend, setPreview, details, target, setTarget,
  };
  return React.createElement(GameUpdates.Provider, { value }, children);
}

// Component-specific feedback stays with the page, while data and locks survive navigation.
export function useUpdateSource(id) {
  const updates = useGameUpdates();
  React.useEffect(() => updates.ensure(id), [updates.ensure, id]);
  const [notice, setNotice] = usePageResult();
  const [failure, setFailure] = usePageResult();
  async function run(action, done) {
    setFailure("");
    setNotice("");
    try {
      if (!action) return await updates.refresh(id);
      const result = await updates.perform(id, action);
      setNotice(typeof done === "function" ? done(result) : done || result.message || "");
    } catch (error) {
      setFailure(error.message);
    }
  }
  return { data: updates.views[id], error: failure || updates.errors[id], busy: updates.busy, notice, run, updates };
}
