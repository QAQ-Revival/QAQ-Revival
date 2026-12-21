import React from "react";
import ReactDOM from "react-dom";
import { t } from "../../../shared/i18n/index.mjs";
import { Icon } from "../../components/Icon.jsx";
import { horizontalStrip } from "../../lib/horizontalStrip.js";
import { useStoryImpact } from "./ArknightsStoryRelations.jsx";
import { SpineView, loadImage } from "./preview/spineView.js";
import { wheelZooms } from "./preview/wheelGate.js";
import { buildTree, initialPath, itemReplacements, musicPair, replacementConflict, replacementStatus, resolvePath, treeItems, voiceNumber } from "./preview/sections.js";

// Everything shown here was read by the Arknights tools into plain JSON, PNG and
// audio files; names come from Mod authors and are shown as text only. One player,
// one picture stage and one audio list serve the detail panel and the large window.
const formatSize = bytes => bytes >= 1024 * 1024 ? `${(bytes / 1024 / 1024).toFixed(1)} MB` : `${Math.max(1, Math.round(bytes / 1024))} KB`;
const clock = seconds => {
  const value = Math.max(0, Number.isFinite(seconds) ? seconds : 0);
  return `${String(Math.floor(value / 60)).padStart(2, "0")}:${String(Math.floor(value % 60)).padStart(2, "0")}`;
};
const fineClock = seconds => `${clock(seconds)}.${Math.floor((Math.max(0, seconds) % 1) * 10)}`;
// What each item was showing (animation, time, view), so a remount, a move to full screen or a return
// to the item continues where it was. Keyed by the item's files.
const memory = new Map();
const remember = (key, state) => {
  memory.delete(key);
  memory.set(key, state);
  if (memory.size > 64) memory.delete(memory.keys().next().value);
};

// A source's listing, and its items' files as they are asked for. What the user picks goes first;
// `prefetch` prepares the rest one after another so that switching tabs finds them ready.
export function usePreview(source, listing) {
  const sourceKey = JSON.stringify(source);
  const [state, setState] = React.useState({ sourceKey, index: null, error: "" });
  const [results, setResults] = React.useState({});
  const requested = React.useRef(new Map());
  const mounted = React.useRef(true);
  const [revision, setRevision] = React.useState(0);
  React.useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);
  React.useEffect(() => {
    setResults({});
    requested.current = new Map();
  }, [sourceKey]);
  React.useEffect(() => {
    if (listing) return;
    let current = true;
    window.api.arknightsPreviewOpen(source).then(result => {
      if (!current) return;
      if (!result?.success) throw Error(result?.error || t("common.errors.unknown"));
      setState({ sourceKey, index: result, error: "" });
    }).catch(failure => { if (current) setState({ sourceKey, index: null, error: failure.message }); });
    return () => { current = false; };
  }, [sourceKey, revision, listing]);
  const index = listing ? listing.index : state.sourceKey === sourceKey ? state.index : null;
  // Resolves to the files of the items, by id; each item is asked for once.
  const fetchItems = React.useCallback((items, priority = "user", repair = false) => {
    if (repair) for (const item of items) requested.current.delete(item.id);
    const ids = items.map(item => item.id).filter(id => !requested.current.has(id));
    if (index && ids.length) {
      const promise = window.api.arknightsPreviewExtract({ source, key: index.key, ids, priority, repair }).then(result => {
        const values = result?.success ? result.results : Object.fromEntries(ids.map(id => [id, { error: result?.error || t("common.errors.unknown") }]));
        if (mounted.current) setResults(previous => ({ ...previous, ...values }));
        return values;
      });
      for (const id of ids) requested.current.set(id, promise);
    }
    return Promise.all(items.map(item => requested.current.get(item.id) || Promise.resolve({}))).then(list => Object.assign({}, ...list));
  }, [index, sourceKey]);
  const request = React.useCallback((item, repair = false) => {
    if (!index || !item) return Promise.resolve();
    if (repair) return fetchItems([item], "user", true);
    const pair = musicPair(item, index.items);
    return fetchItems([item, pair?.intro, pair?.loop].filter(Boolean), "user");
  }, [index, fetchItems]);
  const prefetch = React.useCallback(async items => {
    for (const item of items) {
      if (!mounted.current) return;
      await fetchItems([item], "prefetch");
    }
  }, [fetchItems]);
  return { index, error: listing ? listing.error : state.sourceKey === sourceKey ? state.error : "", results, request, prefetch, fetchItems, refresh: React.useCallback(() => setRevision(value => value + 1), []) };
}

// Tabs wrap within the available width. A single option needs no row.
export function TabRow({ options, value, onChange, label, className = "" }) {
  const compact = document.documentElement.classList.contains("app-overlay");
  const strip = React.useRef(null);
  const [expanded, setExpanded] = React.useState(false);
  const [overflow, setOverflow] = React.useState(false);
  React.useLayoutEffect(() => {
    const node = strip.current;
    if (!node || !compact || expanded) return;
    horizontalStrip(node);
    const measure = () => {
      setOverflow(node.scrollWidth > node.clientWidth + 1);
      const chosen = node.querySelector('[aria-selected="true"]');
      if (chosen) node.scrollLeft = chosen.offsetLeft - (node.clientWidth - chosen.offsetWidth) / 2;
    };
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    measure();
    return () => observer.disconnect();
  }, [compact, expanded, value, options.length]);
  if (options.length < 2) return null;
  const tabs = <div ref={strip} className={`ak-preview-tabs ${className}`} role="tablist" aria-label={label}>
      {options.map(option => <button type="button" role="tab" key={option.id} aria-selected={option.id === value} aria-description={option.notice} title={option.title || option.notice} className={`ak-preview-tab ${option.id === value ? "is-active" : ""}`} onClick={() => { setExpanded(false); onChange(option.id); }}>
          {option.notice && <span className="ak-preview-mod-dot" title={option.notice} aria-hidden="true" />}{option.label}
        </button>)}
    </div>;
  if (!compact) return tabs;
  return <div className={`amr-strip${expanded ? " expanded" : ""}`}>
    {tabs}
    {overflow && <button className="icon-btn icon-btn-sm" aria-expanded={expanded}
      aria-label={t("overlay.library.expand")} onClick={() => setExpanded(!expanded)}>
      <Icon name={expanded ? "chevron-up" : "chevron-down"} size={16} />
    </button>}
  </div>;
}

// Full screen for the player and the picture stage, with their controls floating over it; they fade
// when the pointer rests and come back when it moves.
function useFullscreen() {
  const frame = React.useRef(null);
  const [full, setFull] = React.useState(false);
  const [idle, setIdle] = React.useState(false);
  React.useEffect(() => {
    const change = () => setFull(document.fullscreenElement === frame.current && !!frame.current);
    document.addEventListener("fullscreenchange", change);
    return () => document.removeEventListener("fullscreenchange", change);
  }, []);
  React.useEffect(() => {
    if (!full) { setIdle(false); return; }
    let timer = setTimeout(() => setIdle(true), 2500);
    const move = () => {
      setIdle(false);
      clearTimeout(timer);
      timer = setTimeout(() => setIdle(true), 2500);
    };
    const element = frame.current;
    element.addEventListener("pointermove", move);
    return () => { clearTimeout(timer); element.removeEventListener("pointermove", move); };
  }, [full]);
  const toggle = React.useCallback(() => {
    if (document.fullscreenElement) document.exitFullscreen();
    else frame.current?.requestFullscreen();
  }, []);
  return { frame, full, toggle, frameClass: `ak-preview-player ${full ? "is-fullscreen" : ""} ${idle ? "is-idle" : ""}` };
}
function FullscreenButton({ full, toggle }) {
  return <button type="button" className="btn btn-sm" onClick={toggle}>{full ? t("arknights.preview.exitFullscreen") : t("arknights.preview.fullscreen")}</button>;
}

// Pictures zoom with the wheel (or a touchpad pinch) around the pointer and pan by dragging.
function ZoomStage({ children, toolbar, memoryKey, onReady, onFileError }) {
  const { frame, full, toggle, frameClass } = useFullscreen();
  const stage = React.useRef(null);
  const [view, setView] = React.useState(() => memory.get(memoryKey) || { x: 0, y: 0, scale: 1 });
  React.useEffect(() => { remember(memoryKey, view); }, [view, memoryKey]);
  React.useEffect(() => {
    const image = stage.current.querySelector("img");
    if (!image || image.complete) { onReady?.(); return; }
    const loaded = () => onReady?.();
    image.addEventListener("load", loaded, { once: true });
    return () => image.removeEventListener("load", loaded);
  }, []);
  React.useEffect(() => {
    const element = stage.current;
    const wheel = event => {
      if (!wheelZooms(event, element)) return;
      event.preventDefault();
      const box = element.getBoundingClientRect();
      const px = event.clientX - box.left - box.width / 2, py = event.clientY - box.top - box.height / 2;
      const factor = Math.exp(-event.deltaY * (event.ctrlKey ? 0.01 : 0.0015));
      if (!Number.isFinite(factor) || !Number.isFinite(px) || !Number.isFinite(py)) return;
      setView(current => {
        const scale = Math.min(Math.max(current.scale * factor, 0.1), 40);
        const ratio = scale / current.scale;
        return { scale, x: px - (px - current.x) * ratio, y: py - (py - current.y) * ratio };
      });
    };
    let drag = null;
    const down = event => { drag = { x: event.clientX, y: event.clientY }; element.setPointerCapture(event.pointerId); };
    const move = event => {
      if (!drag) return;
      const dx = event.clientX - drag.x, dy = event.clientY - drag.y;
      drag = { x: event.clientX, y: event.clientY };
      setView(current => ({ ...current, x: current.x + dx, y: current.y + dy }));
    };
    const up = () => { drag = null; };
    element.addEventListener("wheel", wheel, { passive: false });
    element.addEventListener("pointerdown", down);
    element.addEventListener("pointermove", move);
    element.addEventListener("pointerup", up);
    return () => {
      element.removeEventListener("wheel", wheel);
      element.removeEventListener("pointerdown", down);
      element.removeEventListener("pointermove", move);
      element.removeEventListener("pointerup", up);
    };
  }, []);
  return <div className={frameClass} ref={frame} onErrorCapture={onFileError}>
      <div className="ak-preview-stage is-checker ak-preview-zoom" ref={stage} onDoubleClick={toggle}>
        <div className="ak-preview-zoom-content" style={{ transform: `translate(${view.x}px, ${view.y}px) scale(${view.scale})` }}>{children}</div>
      </div>
      <div className="ak-preview-overlay">
        <div className="ak-preview-bar">
          {toolbar && <div className="ak-preview-bar-tabs">{toolbar}</div>}
          <span className="ak-preview-actions">
            <button type="button" className="btn btn-sm" onClick={() => setView({ x: 0, y: 0, scale: 1 })}>{t("arknights.preview.resetView")}</button>
            <FullscreenButton full={full} toggle={toggle} />
          </span>
        </div>
      </div>
    </div>;
}

// A slider of the manager's own style for a position in seconds; dragging moves the position live.
function Seekbar({ value, max, onSeek, label, marker, inputRef }) {
  return <span className="ak-seekbar">
      <input ref={inputRef} type="range" min="0" max={max || 0} step="0.01" value={inputRef ? undefined : value} defaultValue={inputRef ? 0 : undefined} disabled={!max} aria-label={label}
        onPointerDown={event => { event.currentTarget.dataset.dragging = "true"; }} onPointerUp={event => { delete event.currentTarget.dataset.dragging; }}
        onInput={event => onSeek(Number(event.target.value))} onChange={event => onSeek(Number(event.target.value))} />
      {marker > 0 && marker < max && <span className="ak-seekbar-marker" style={{ left: `${marker / max * 100}%` }} />}
    </span>;
}

function SpinePlayer({ result, role, onReady, onFileError }) {
  const canvasRef = React.useRef(null);
  const viewRef = React.useRef(null);
  const invalidate = React.useRef(null);
  const progressRef = React.useRef(null);
  const clockRef = React.useRef(null);
  const { frame, full, toggle, frameClass } = useFullscreen();
  const [state, setState] = React.useState({ error: "", animations: [], animation: "", playing: true, missing: 0, duration: 0 });
  React.useEffect(() => {
    let disposed = false, visible = false, frameId = 0, view = null;
    const canvas = canvasRef.current;
    // Keep the last frame and GPU resources for a quick return, but stop
    // posing and drawing a skeleton that isn't on screen.
    const visibility = new IntersectionObserver(([entry]) => {
      cancelAnimationFrame(frameId);
      frameId = 0;
      visible = entry.isIntersecting;
      if (visible) invalidate.current?.();
    });
    const resize = () => {
      const ratio = window.devicePixelRatio || 1;
      if (!canvas.clientWidth || !canvas.clientHeight) return;
      const width = Math.max(1, Math.round(canvas.clientWidth * ratio)), height = Math.max(1, Math.round(canvas.clientHeight * ratio));
      if (canvas.width === width && canvas.height === height) return;
      if (canvas.width !== width) canvas.width = width;
      if (canvas.height !== height) canvas.height = height;
      // Resizing clears the WebGL buffer after the animation tick and before paint.
      // Redraw this pose now, without advancing the clock a second time.
      if (view) {
        view.resized();
        view.render();
      }
    };
    const observer = new ResizeObserver(resize);
    observer.observe(canvas);
    (async () => {
      let model, pages;
      try {
        model = await (await fetch(new URL(result.model, result.base))).json();
        pages = await Promise.all(model.atlas.pages.map(page => loadImage(new URL(page.image, result.base), page.straight)));
      } catch {
        if (!disposed) onFileError();
        return;
      }
      if (disposed) { pages.forEach(page => page.close()); return; }
      try {
        resize();
        view = new SpineView(canvas);
        const info = view.load(model, pages, role);
        const saved = memory.get(result.base);
        if (saved) view.restore(saved);
        viewRef.current = view;
        canvas.spineView = view;
        setState({ error: "", animations: info.animations, animation: view.animation?.name || "", playing: view.playing, missing: info.missingRegions.length, duration: view.animation?.duration || 0 });
        let last, lastClock;
        const tick = now => {
          frameId = 0;
          view.advance((now - last) / 1000);
          last = now;
          view.render();
          if (progressRef.current && !progressRef.current.dataset.dragging) progressRef.current.value = String(view.time);
          if (clockRef.current) {
            const clock = `${fineClock(view.time)} / ${fineClock(view.animation?.duration || 0)}`;
            if (lastClock !== clock || !clockRef.current.textContent) clockRef.current.textContent = lastClock = clock;
          }
          if (visible && view.playing && view.animation?.duration > 0) frameId = requestAnimationFrame(tick);
        };
        view.render();
        onReady?.();
        // Paused and setup poses only need a frame after an interaction.
        invalidate.current = () => {
          if (disposed || !visible || frameId) return;
          last = performance.now();
          frameId = requestAnimationFrame(tick);
        };
        visibility.observe(canvas);
      } catch (error) {
        if (!disposed) { setState(current => ({ ...current, error: /WebGL/.test(error.message) ? t("arknights.preview.webgl") : error.message })); onReady?.(); }
      } finally { pages.forEach(page => page.close()); }
    })();
    let drag = null;
    const down = event => { drag = { x: event.clientX, y: event.clientY }; canvas.setPointerCapture(event.pointerId); };
    const move = event => {
      if (!drag || !view) return;
      const ratio = window.devicePixelRatio || 1;
      view.panBy((event.clientX - drag.x) * ratio, (event.clientY - drag.y) * ratio);
      invalidate.current?.();
      drag = { x: event.clientX, y: event.clientY };
    };
    const up = () => { drag = null; };
    const wheel = event => {
      if (!wheelZooms(event, canvas)) return;
      event.preventDefault();
      if (!view) return;
      const ratio = window.devicePixelRatio || 1, box = canvas.getBoundingClientRect();
      // A touchpad pinch arrives as a wheel with Ctrl and small steps.
      view.zoomAt(Math.exp(-event.deltaY * (event.ctrlKey ? 0.01 : 0.0015)), (event.clientX - box.left) * ratio, (event.clientY - box.top) * ratio);
      invalidate.current?.();
    };
    canvas.addEventListener("pointerdown", down);
    canvas.addEventListener("pointermove", move);
    canvas.addEventListener("pointerup", up);
    canvas.addEventListener("wheel", wheel, { passive: false });
    return () => {
      disposed = true;
      cancelAnimationFrame(frameId);
      observer.disconnect();
      visibility.disconnect();
      canvas.removeEventListener("pointerdown", down);
      canvas.removeEventListener("pointermove", move);
      canvas.removeEventListener("pointerup", up);
      canvas.removeEventListener("wheel", wheel);
      if (view) remember(result.base, view.snapshot());
      view?.dispose();
      viewRef.current = null;
      invalidate.current = null;
    };
  }, [result, role]);
  const view = viewRef.current;
  const actions = <span className="ak-preview-actions">
      <button type="button" className="btn btn-sm" disabled={!view} onClick={() => { view.resetCamera(); invalidate.current?.(); }}>{t("arknights.preview.resetView")}</button>
      <FullscreenButton full={full} toggle={toggle} />
    </span>;
  return <div className={frameClass} ref={frame} data-spine-player="">
      <div className="ak-preview-stage" onDoubleClick={toggle}>
        <canvas ref={canvasRef} className="ak-preview-canvas" />
        {state.error && <div className="ak-preview-status is-error">{state.error}</div>}
      </div>
      <div className="ak-preview-overlay">
        <TabRow label={t("arknights.preview.animation")} options={state.animations.map(item => ({ id: item.name, label: item.name, title: `${item.duration.toFixed(1)}s` }))} value={state.animation} onChange={name => { view?.setAnimation(name); invalidate.current?.(); setState(current => ({ ...current, animation: name, duration: view?.animation?.duration || 0 })); }} />
        <div className="ak-preview-toolbar ak-preview-controls">
          {state.duration > 0 && <>
            <button type="button" className="btn btn-sm ak-icon-button" disabled={!view} aria-label={state.playing ? t("arknights.preview.pause") : t("arknights.preview.play")} title={state.playing ? t("arknights.preview.pause") : t("arknights.preview.play")} onClick={() => { view.playing = !view.playing; invalidate.current?.(); setState(current => ({ ...current, playing: view.playing })); }}>
              <Icon name={state.playing ? "pause" : "play"} size={13} />
            </button>
            <Seekbar inputRef={progressRef} max={state.duration} label={t("arknights.preview.progress")} onSeek={time => { view?.seek(time); invalidate.current?.(); }} />
            <span className="ak-preview-clock" ref={clockRef} />
          </>}
          {actions}
        </div>
      </div>
      {result.origins?.pages?.includes("game") || result.origins?.skeleton === "game" || result.origins?.atlas === "game" ? <p className="ak-preview-note">{t("arknights.preview.borrowed")}</p> : null}
      {state.missing > 0 && <p className="ak-preview-note">{t("arknights.preview.missingRegions", { count: state.missing })}</p>}
    </div>;
}

// A story portrait: its variants (1$1, 1$2) and expressions; an expression marked whole-body
// replaces the figure, the others go where the figure shows its face.
function PortraitViewer({ result, memoryKey, onReady, onFileError }) {
  const [variant, setVariant] = React.useState(0);
  const [expression, setExpression] = React.useState(0);
  const current = result.variants[Math.min(variant, result.variants.length - 1)];
  const chosen = current.expressions.find(entry => entry.number === expression);
  const box = current.face;
  const toolbar = <>
      <TabRow label={t("arknights.preview.variant")} options={result.variants.map((_, index) => ({ id: String(index), label: String(index + 1) }))} value={String(variant)} onChange={value => { setVariant(Number(value)); setExpression(0); }} />
      <TabRow label={t("arknights.preview.faces")} options={[{ id: "0", label: t("arknights.preview.noFace") }, ...current.expressions.map(entry => ({ id: String(entry.number), label: String(entry.number), title: entry.whole ? t("arknights.preview.wholeBody") : undefined }))]} value={String(expression)} onChange={value => setExpression(Number(value))} />
    </>;
  return <ZoomStage toolbar={toolbar} memoryKey={memoryKey} onReady={onReady} onFileError={onFileError}>
      <div className="ak-preview-portrait" style={{ aspectRatio: `${current.width} / ${current.height}`, width: `min(100cqw, calc(100cqh * ${current.width / current.height}))` }}>
        <img src={new URL(chosen?.whole ? chosen.image : current.image, result.base).href} alt="" draggable={false} />
        {chosen && !chosen.whole && <img src={new URL(chosen.image, result.base).href} alt="" draggable={false} className="ak-preview-face" style={{
        left: `${box.x / current.width * 100}%`, top: `${box.y / current.height * 100}%`, width: `${box.width / current.width * 100}%`, height: `${box.height / current.height * 100}%`
      }} />}
      </div>
    </ZoomStage>;
}

function TextViewer({ result, onReady }) {
  const [text, setText] = React.useState(null);
  React.useEffect(() => {
    let current = true;
    if (result.text) fetch(new URL(result.text, result.base)).then(response => response.text()).then(value => { if (current) { setText(value); onReady?.(); } }, error => { if (current) { setText(error.message); onReady?.(); } });
    else onReady?.();
    return () => { current = false; };
  }, [result]);
  if (result.binary) return <p className="ak-preview-empty">{result.spine ? t("arknights.preview.spineData", { size: formatSize(result.size) }) : t("arknights.preview.binary", { size: formatSize(result.size) })}</p>;
  return <div className="ak-preview-player">
      {result.truncated && <p className="ak-preview-note">{t("arknights.preview.truncated")}</p>}
      <pre className="ak-preview-text">{text ?? ""}</pre>
    </div>;
}

// Voices, music and sounds as one list: each line plays where it is. One plays at a time; the one
// playing shows its position and a bar to move it. Game music plays its intro, then its loop for as
// long as it is left playing: the bar spans intro and loop, a mark shows where the loop starts.
export function AudioList({ items, all, results, fetchItems, onReady, suspended }) {
  const [playing, setPlaying] = React.useState(null);
  const [position, setPosition] = React.useState(0);
  const players = React.useRef(null);
  const pending = React.useRef(null);
  const stop = React.useCallback(() => {
    pending.current = null;
    players.current?.stop();
    setPlaying(null);
  }, []);
  React.useEffect(() => { onReady?.(); }, []);
  React.useEffect(() => { if (suspended) stop(); }, [suspended, stop]);
  React.useEffect(() => {
    const hide = () => { if (document.hidden) stop(); };
    const switchPage = event => { if (event.ctrlKey && ["Tab", "PageUp", "PageDown"].includes(event.key)) stop(); };
    document.addEventListener("visibilitychange", hide);
    window.addEventListener("keydown", switchPage);
    return () => {
      document.removeEventListener("visibilitychange", hide);
      window.removeEventListener("keydown", switchPage);
      pending.current = null;
      players.current?.stop();
    };
  }, [stop]);
  const lines = React.useMemo(() => {
    const paired = new Set();
    const out = [];
    for (const item of items) {
      if (paired.has(item.id)) continue;
      const pair = musicPair(item, all);
      if (pair) {
        paired.add(pair.intro.id).add(pair.loop.id);
        out.push({ id: pair.intro.id, title: pair.intro.name.replace(/_intro$/i, ""), detail: t("arknights.preview.introLoopLine"), parts: [pair.intro, pair.loop], length: (pair.intro.length || 0) + (pair.loop.length || 0), marker: pair.intro.length || 0 });
      } else out.push({ id: item.id, title: item.title || item.name, detail: item.title ? voiceNumber(item.name) : item.type || "", parts: [item], length: item.length || 0 });
    }
    return out;
  }, [items, all]);
  async function toggle(line) {
    stop();
    if (playing === line.id) return;
    // Extraction can finish after the user has picked another sound or left the tab.
    const request = fetchItems(line.parts);
    pending.current = request;
    const values = await request;
    if (pending.current !== request) return;
    pending.current = null;
    const files = line.parts.map(part => values?.[part.id] || results[part.id]);
    if (files.some(file => !file?.audio)) return;
    const audios = files.map(file => new Audio(new URL(file.audio, file.base).href));
    let index = 0, timer = 0;
    const play = () => {
      const audio = audios[index];
      // Changing rows while play() is starting aborts it. A late rejection belongs to that row.
      audio.play().catch(() => { if (players.current === player && audio === audios[index]) stop(); });
    };
    const offset = () => index ? audios[0].duration || line.marker || 0 : 0;
    const update = () => { setPosition(offset() + (audios[index].currentTime || 0)); timer = requestAnimationFrame(update); };
    if (audios.length > 1) {
      audios[1].loop = true;
      audios[0].onended = () => { index = 1; play(); };
    } else audios[0].onended = stop;
    const player = {
      stop: () => { cancelAnimationFrame(timer); for (const audio of audios) { audio.onended = null; audio.pause(); } players.current = null; },
      seek: time => {
        const intro = audios.length > 1 ? audios[0].duration || line.marker : Infinity;
        const part = time < intro ? 0 : 1;
        if (index !== part) audios[index].pause();
        index = part;
        audios[index].currentTime = index ? time - intro : time;
        play();
        setPosition(time);
      }
    };
    players.current = player;
    setPosition(0);
    setPlaying(line.id);
    play();
    timer = requestAnimationFrame(update);
  }
  return <div className="ak-audio-list" role="list">
      {lines.map(line => {
        const reason = line.parts.map(part => results[part.id]).find(result => result && !result.audio && !result.error);
        const active = playing === line.id;
        return <div className={`ak-audio-line ${active ? "is-playing" : ""}`} role="listitem" key={line.id} data-audio-line={line.id}>
            <div className="ak-audio-main">
              <div className="ak-audio-text">
                <span className="ak-audio-title">{line.title}</span>
                <span className="ak-audio-detail">{reason ? (reason.unsupported === "fsb5" ? t("arknights.preview.audioCodec") : t("arknights.preview.audioUnknown")) : line.detail}</span>
              </div>
              <span className="ak-audio-time">{active ? `${clock(position)}/${clock(line.length)}` : clock(line.length)}</span>
              <button type="button" className="ak-audio-button" disabled={!!reason} aria-label={active ? t("arknights.preview.pause") : t("arknights.preview.play")} onClick={() => toggle(line)}>
                <Icon name={active ? "pause" : "play"} size={14} />
              </button>
            </div>
            {active && <Seekbar value={Math.min(position, line.length)} max={line.length} marker={line.marker} label={t("arknights.preview.progress")} onSeek={time => players.current?.seek(time)} />}
          </div>;
      })}
    </div>;
}

export function Viewer({ item, result, onReady, request }) {
  // A tab can hold a URL long after prefetch. If the file disappeared,
  // unmount the broken element and extract just this item once more.
  const [expired, setExpired] = React.useState(null);
  const [unavailable, setUnavailable] = React.useState(false);
  const onFileError = () => expired ? setUnavailable(true) : setExpired(result);
  React.useEffect(() => {
    if (result && result === expired) request(item, true);
  }, [result, expired, item, request]);
  React.useEffect(() => { if (result?.error || unavailable) onReady?.(); }, [result, unavailable]);
  if (!result || result === expired) return null;
  if (result.error || unavailable) return <p className="ak-preview-empty is-error">{result.error || t("arknights.preview.errors.unreadable")}</p>;
  if (item.kind === "spine") return <SpinePlayer result={result} role={item.role} onReady={onReady} onFileError={onFileError} />;
  if (item.kind === "portrait") return <PortraitViewer result={result} memoryKey={result.base} onReady={onReady} onFileError={onFileError} />;
  if (item.kind === "image") return <ZoomStage memoryKey={result.base} onReady={onReady} onFileError={onFileError}><img className="ak-preview-image" src={new URL(result.image, result.base).href} alt="" decoding="async" draggable={false} /></ZoomStage>;
  return <TextViewer result={result} onReady={onReady} />;
}

// The rows of tabs a tree of items is browsed with. A row of sounds becomes the audio list; the
// deepest row of a long list (a bundle's own objects) scrolls as a list, where dozens of tabs in a
// row would not be readable.
function useTreePath(tree, initialId, initialAlbum) {
  const [path, setPath] = React.useState(null);
  // Resolve the initial selection before requesting any files. A second render
  // would briefly open the first tab and put its extraction ahead of this one.
  const start = React.useMemo(() => initialAlbum ? [initialAlbum, initialId] : initialPath(tree, initialId), [tree, initialId, initialAlbum]);
  const resolved = tree ? resolvePath(tree, path ?? start) : { rows: [], item: null };
  // Audio is listed, not chosen one by one with tabs.
  const last = resolved.rows.at(-1);
  const audio = last && last.options.every(option => option.item?.kind === "audio") ? last.options.map(option => option.item) : null;
  const rows = audio ? resolved.rows.slice(0, -1) : resolved.rows;
  const choose = (depth, id) => setPath([...resolved.rows.slice(0, depth).map(row => row.chosen.id), id]);
  return { rows, item: audio ? null : resolved.item, audio, choose };
}
function TreeRows({ rows, onChoose, replacements }) {
  return rows.map((row, depth) => {
    if (row.chosen.picture) {
      const count = row.options.length;
      const at = row.options.indexOf(row.chosen);
      const step = delta => onChoose(depth, row.options[(at + delta + count) % count].id);
      if (count === 1) return null;
      return <div className="ak-art-pager" key={depth}>
        <button type="button" className="icon-btn" aria-label={t("arknights.preview.previousImage")} onClick={() => step(-1)}><Icon name="chevron-left" size={15} /></button>
        <select className="select" aria-label={t("arknights.preview.tabs.images")} value={row.chosen.id}
          title={row.chosen.item.name} onChange={event => onChoose(depth, event.target.value)}>
          {row.options.map((option, i) => <option key={option.id} value={option.id}>{i + 1} / {count} · {option.label}</option>)}
        </select>
        <button type="button" className="icon-btn" aria-label={t("arknights.preview.nextImage")} onClick={() => step(1)}><Icon name="chevron-right" size={15} /></button>
      </div>;
    }
    const options = row.options.map(option => {
      const status = replacementStatus(option, replacements);
      const notice = status ? t(status === "conflict" ? "arknights.preview.conflictTab" : "arknights.preview.moddedTab") : undefined;
      return { id: option.id, label: option.label, title: option.item?.name, notice };
    });
    if (options.length > 24 && depth === rows.length - 1) {
      return <div className="ak-preview-longlist" key={depth} role="listbox">
          {options.map(option => <button type="button" role="option" aria-selected={option.id === row.chosen.id} aria-description={option.notice} key={option.id} className={`ak-preview-item ${option.id === row.chosen.id ? "is-active" : ""}`} title={option.title || option.notice} onClick={() => onChoose(depth, option.id)}>
              <span className="ak-preview-item-name">{option.notice && <span className="ak-preview-mod-dot" title={option.notice} aria-hidden="true" />}{option.label}</span>
            </button>)}
        </div>;
    }
    return <TabRow key={depth} className={depth ? "is-nested" : ""} options={options} value={row.chosen.id} onChange={id => onChoose(depth, id)} />;
  });
}

// The Mods that replace what is on screen of the game: jump to one, or switch it off here. Two or
// more Mods can share a bundle without replacing the same objects.
function Replacements({ mods, onChanged, onClose, onOpenMod }) {
  const impact = useStoryImpact();
  const [error, setError] = React.useState("");
  const [busy, setBusy] = React.useState(false);
  if (!mods?.length) return null;
  const conflict = replacementConflict(mods);
  async function disable({ characterName, modName, key }) {
    setBusy(true);
    setError("");
    try {
      if (!(await impact.confirm([{ characterName, modName, keys: key ? [key] : undefined, enable: false }]))) return;
      const result = key ? await window.api.arknightsSetBundles({ characterName, modName, keys: [key], enable: false }) :
        await window.api.toggleMod(characterName, modName, false);
      if (!result?.success) throw Error(result?.error || t("mods.errors.read"));
      onChanged();
    } catch (failure) { setError(failure.message); }
    finally { setBusy(false); }
  }
  return <div className={`ak-preview-replaced ${conflict ? "is-conflict" : ""}`} role="note">
      {impact.dialog}
      <span>{conflict ? t("arknights.preview.replacedTwice", { count: mods.length }) : t("arknights.preview.replaced")}</span>
      {mods.map(mod => <span className="ak-preview-replaced-mod" key={`${mod.characterName}/${mod.modName}`}>
          <button type="button" className="link-btn" onClick={() => {
            onClose();
            onOpenMod?.(mod);
            window.dispatchEvent(new CustomEvent("qaqm-open-manager-target", { detail: { gameId: "arknights", characterName: mod.characterName, modName: mod.modName } }));
          }}>{mod.modName}</button>
          <button type="button" role="switch" aria-checked={true} disabled={busy} aria-label={`${t("common.actions.disable")} ${mod.modName}`} className="toggle-switch-refined active" onClick={() => disable(mod)} />
        </span>)}
      {error && <span role="alert" className="ak-bundle-error">{error}</span>}
    </div>;
}

function useContent({ tree, index, results, request, initialId = null, initialAlbum, onReady, fetchItems, suspendAudio }) {
  const { rows, item, audio, choose } = useTreePath(tree, initialId, initialAlbum);
  React.useEffect(() => { if (item) request(item); else if (audio) onReady?.(); }, [item, audio, request]);
  return { rows, item, audio, choose, body: audio ? <AudioList items={audio} all={index.items} results={results} fetchItems={fetchItems} onReady={onReady} key={audio[0].id} suspended={suspendAudio} />
      : item ? <Viewer item={item} result={results[item.id]} key={item.id} onReady={onReady} request={request} /> : null };
}

// One part of the game inside a source: the items the main process gave the same key as the switch.
export const inPart = (index, item, part) => {
  const key = index?.partKeys?.[item.id];
  return !!key && (key === part || key.split("::", 1)[0] === part);
};

// The large window: every item of a source in rows of tabs.
function usePreviewTree(index, includeItem, fullAlbum, raw, partKey) {
  return React.useMemo(() => {
    if (!index) return null;
    const scope = partKey ? item => inPart(index, item, partKey) : fullAlbum || includeItem;
    return buildTree(scope ? index.items.filter(scope) : index.items, { raw: raw && !partKey, chapter: !partKey && fullAlbum && includeItem });
  }, [index, includeItem, fullAlbum, raw, partKey]);
}

export function ArknightsPreviewWindow({ source, title, initialId = null, onClose, includeItem, fullAlbum, initialAlbum, partKey }) {
  const { index, error, results, request, refresh, fetchItems } = usePreview(source);
  const tree = usePreviewTree(index, includeItem, fullAlbum, true, partKey);
  const content = useContent({ tree, index, results, request, initialId, initialAlbum, fetchItems });
  React.useEffect(() => {
    const key = event => { if (event.key === "Escape" && !document.fullscreenElement) onClose(); };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [onClose]);
  const unreadable = index?.warnings?.filter(warning => warning.code === "bundleUnreadable").length || 0;
  const replaced = itemReplacements(content.item || content.audio?.[0], index?.replacements);
  return ReactDOM.createPortal(<div className="modal-backdrop" onClick={event => { if (event.target === event.currentTarget) onClose(); }}>
      <div className="modal-content ak-preview" role="dialog" aria-label={title} onClick={event => event.stopPropagation()}>
        <header className="ak-preview-header">
          <div className="dialog-title">{title}</div>
          <button type="button" className="icon-btn" onClick={onClose} aria-label={t("common.actions.close")}><Icon name="x" size={16} /></button>
        </header>
        {unreadable > 0 && <p className="ak-preview-note">{t("arknights.preview.warnings", { count: unreadable })}</p>}
        {!index ? <p className={`ak-preview-empty ${error ? "is-error" : ""}`}>{error || ""}</p> : !content.item && !content.audio ? <p className="ak-preview-empty">{t("arknights.preview.empty")}</p> : <>
            <TreeRows rows={content.rows} onChoose={content.choose} replacements={index.replacements} />
            <Replacements mods={replaced} onChanged={refresh} onClose={onClose} />
            <div className="ak-preview-view">{content.body}</div>
          </>}
      </div>
    </div>, document.body);
}

const HEIGHT_KEY = "qaqr.arknights.previewHeight";
const DEFAULT_HEIGHT = 360;
const clampHeight = value => Math.round(Math.min(Math.max(value, 220), Math.max(320, window.innerHeight * 0.75)));
export function previewHeight() {
  const stored = Number(localStorage.getItem(HEIGHT_KEY));
  return clampHeight(stored > 0 ? stored : DEFAULT_HEIGHT);
}

// Reserve the space while the listing arrives. Only an empty or unsupported
// source needs the ordinary Mod picture; never mount it over a starting player.
export function ArknightsInlinePreview({ source, title, cover, includeItem, fullAlbum, partKey, eager = true, listing }) {
  const { index, error, results, request, prefetch, fetchItems } = usePreview(source, listing);
  const tree = usePreviewTree(index, includeItem, fullAlbum, false, partKey);
  const [ready, setReady] = React.useState(false);
  const [expanded, setExpanded] = React.useState(false);
  const [height, setHeight] = React.useState(previewHeight);
  const content = useContent({ tree, index, results, request, initialId: fullAlbum ? null : index?.cardItems?.[0], onReady: () => setReady(true), fetchItems, suspendAudio: expanded });
  // A pack may contain a hundred NPCs. Don't decode every figure, face and
  // voice just because the user opened one item.
  React.useEffect(() => {
    // Beside other versions of one part only what is on screen is prepared.
    if (ready && tree && !fullAlbum && eager) prefetch(treeItems(tree).filter(entry => entry.kind !== "audio" && entry.kind !== "portrait").slice(0, 3));
  }, [ready, tree]);
  const saveHeight = value => {
    const next = clampHeight(value);
    setHeight(next);
    localStorage.setItem(HEIGHT_KEY, String(next));
  };
  function startResize(event) {
    event.preventDefault();
    const startY = event.clientY, startHeight = height;
    const move = moveEvent => setHeight(clampHeight(startHeight + moveEvent.clientY - startY));
    const up = upEvent => {
      saveHeight(startHeight + upEvent.clientY - startY);
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }
  if (source?.kind === "bundle") {
    if (error) return <p role="status" className="ak-preview-empty">{error}</p>;
    if (tree && !tree.children.length) return <p role="status" className="ak-preview-empty">
      {t(index?.warnings?.some(w => w.code === "bundleUnreadable") ? "arknights.parts.unreadable" : "arknights.parts.noMedia")}
    </p>;
  }
  if (error || (tree && !tree.children.length)) return cover;
  if (!tree) return <div className="ak-inline-preview-placeholder" aria-busy="true" style={{ "--ak-preview-height": `${height}px` }} />;
  return <div className="ak-inline-preview" data-ready={ready ? "true" : "false"}>
    {index?.items.some(item => item.effectBundle) && <p className="ak-preview-note">{t("arknights.parts.particleTextures")}</p>}
      <div className="ak-inline-head">
          <div className="ak-inline-rows"><TreeRows rows={content.rows} onChoose={content.choose} /></div>
          <button type="button" className="icon-btn icon-btn-sm ak-preview-expand" title={t("arknights.preview.expand")} aria-label={t("arknights.preview.expand")} onClick={() => setExpanded(true)}><Icon name="external" size={14} /></button>
        </div>
      <div className="ak-inline-view" style={{ "--ak-preview-height": `${height}px` }}>
        {content.body}
      </div>
      <div className="ak-inline-resize" role="separator" aria-orientation="horizontal" aria-label={t("arknights.preview.resizeHeight")} aria-valuenow={height} tabIndex={0}
        onPointerDown={startResize} onDoubleClick={() => saveHeight(DEFAULT_HEIGHT)}
        onKeyDown={event => { if (event.key === "ArrowUp" || event.key === "ArrowDown") { event.preventDefault(); saveHeight(height + (event.key === "ArrowUp" ? -20 : 20)); } }} />
      {expanded && <ArknightsPreviewWindow source={source} title={title} initialId={content.item?.id ?? content.audio?.[0]?.id}
        initialAlbum={fullAlbum && content.rows[0]?.chosen.id} fullAlbum={fullAlbum} onClose={() => setExpanded(false)} includeItem={includeItem} partKey={partKey} />}
    </div>;
}

// The same listing as the large window, laid out in the page: what the game itself holds for an
// operator, with the Mods that replace what is on screen.
export function ArknightsPreviewPane({ source, onOpenMod }) {
  const { index, error, results, request, refresh, fetchItems } = usePreview(source);
  const tree = usePreviewTree(index, null, null, true);
  const content = useContent({ tree, index, results, request, fetchItems });
  React.useEffect(() => window.api.onModsChanged?.(data => {
    if (!data?.gameId || data.gameId === "arknights") refresh();
  }), [refresh]);
  const unreadable = index?.warnings?.filter(warning => warning.code === "bundleUnreadable").length || 0;
  const replaced = itemReplacements(content.item || content.audio?.[0], index?.replacements);
  return <div className="ak-preview ak-preview-pane">
      {unreadable > 0 && <p className="ak-preview-note">{t("arknights.preview.warnings", { count: unreadable })}</p>}
      {!index ? <p className={`ak-preview-empty ${error ? "is-error" : ""}`} role="status">{error || t("common.status.loading")}</p> :
        !content.item && !content.audio ? <p className="ak-preview-empty">{t("arknights.preview.empty")}</p> : <>
          <TreeRows rows={content.rows} onChoose={content.choose} replacements={index.replacements} />
          <Replacements mods={replaced} onChanged={refresh} onClose={() => {}} onOpenMod={onOpenMod} />
          <div className="ak-preview-view">{content.body}</div>
        </>}
    </div>;
}

export default ArknightsPreviewWindow;
