import React from "react";
import { createPortal } from "react-dom";
import { t } from "../../../../shared/i18n/index.mjs";
import { Icon } from "../../../components/Icon.jsx";
import { generateCovers } from "./covers.mjs";
import { createScene, frame } from "./scene.mjs";
import { modelControls, enabled, original, previewEdits } from "./variants.mjs";
import "./preview.css";

const text = (key, values) => t("mods.efmr3d." + key, values);
const number = value => value.toLocaleString("en-US");

function Covers({ characterName, dismiss }) {
  const task = React.useRef();
  const [progress, setProgress] = React.useState(null);
  const [running, setRunning] = React.useState(false);
  const [message, setMessage] = React.useState("");
  React.useEffect(() => () => task.current?.abort(), []);
  async function start() {
    const controller = task.current = new AbortController();
    setProgress(null);
    setRunning(true);
    setMessage("");
    try {
      await generateCovers(characterName, controller.signal, setProgress);
      if (controller.signal.aborted) setMessage(t("mods.efmr3d.cancelled"));
    } catch (error) { setMessage(error.message); }
    finally { setRunning(false); }
  }
  return <section className="ef3-covers">
    <div role="status">
      {!running && !progress && <span>{text("scope", { name: characterName })}</span>}
      {running && !progress && text("checking")}
      {progress && <>
        <strong>{progress.name || text("covers")}</strong>
        <span>{text("progress", { ...progress, skipped: progress.skipped.length })}</span>
        {running && <progress value={progress.done} max={progress.total || 1} />}
      </>}
      {message && <span>{message}</span>}
    </div>
    {running ? <button className="btn btn-sm" onClick={() => task.current.abort()}>{t("common.actions.cancel")}</button>
      : <>
        <button className="btn btn-sm btn-primary" onClick={start}>{text("generate")}</button>
        <button className="icon-btn" onClick={dismiss} aria-label={t("common.actions.close")}><Icon name="x" size={14}/></button>
      </>}
    {!!progress?.skipped.length && <details><summary>{text("skipped")}</summary>
      {progress.skipped.map(({ name, reason }, i) => <p key={i}>{name} · {reason}</p>)}
    </details>}
  </section>;
}

function Viewport({ data, edits, setEdits }) {
  const canvas = React.useRef();
  const view = React.useRef();
  const [wire, setWire] = React.useState(false);
  const [materials, setMaterials] = React.useState(true);
  const [normals, setNormals] = React.useState(true);
  const [muted, setMuted] = React.useState(() => new Set());
  const [solo, setSolo] = React.useState(null);
  const [comparing, setComparing] = React.useState(false);
  const [warnings, setWarnings] = React.useState(data.warnings);
  const [error, setError] = React.useState("");
  const { parts, defaults, switches, shapes } = React.useMemo(() => modelControls(data), [data]);
  const [panel, setPanel] = React.useState(switches.length ? "outfit" : shapes.length ? "shape" : "mesh");
  const { displayed, canReset } = previewEdits(edits, defaults, comparing, !!solo || muted.size > 0);
  const { choices, weights } = displayed;
  const values = React.useMemo(() => ({ ...defaults, ...choices }), [defaults, choices]);
  const active = React.useMemo(() => new Map(parts.map(part => [part, enabled(part, values)])), [parts, values]);
  const hidden = React.useMemo(() => new Set(parts.filter(part =>
    !comparing && solo ? part !== solo : !active.get(part) || (!comparing && muted.has(part))
  )), [parts, active, muted, solo, comparing]);
  const visible = parts.filter(part => !hidden.has(part));
  const faces = visible.reduce((n, part) => n + part.count / 3, 0);
  const unknown = parts.filter(part => active.get(part) === null).length;
  const hasNormals = parts.some(part => part.normal >= 0);
  function change(field, id, value) {
    setSolo(null);
    setEdits(previous => ({ ...previous, [field]: { ...previous[field], [id]: value } }));
  }
  function restore() {
    setComparing(false);
    setEdits(original);
    setMuted(new Set());
    setSolo(null);
    view.current?.reset(parts.filter(part => enabled(part, defaults)));
  }

  React.useEffect(() => {
    const el = canvas.current;
    let scene;
    try { scene = createScene(el, data); }
    catch (error) { setError(error.message); return; }
    let active = true, request = 0, drag;
    let camera = frame(visible.length ? visible : parts);
    const options = { hidden: new Set(), wire: false, materials: true };
    const render = () => {
      if (!active || request) return;
      request = requestAnimationFrame(() => {
        request = 0;
        try { scene.draw(camera, options); }
        catch (error) { setError(error.message); }
      });
    };
    function resize() {
      const ratio = Math.min(2, window.devicePixelRatio || 1);
      el.width = Math.max(1, Math.round(el.clientWidth * ratio));
      el.height = Math.max(1, Math.round(el.clientHeight * ratio));
      render();
    }
    function zoom(factor, x = 0, y = 0) {
      const next = Math.min(30, Math.max(.1, camera.zoom * factor));
      camera.x = x + (camera.x - x) * next / camera.zoom;
      camera.y = y + (camera.y - y) * next / camera.zoom;
      camera.zoom = next;
      render();
    }
    function wheel(event) {
      event.preventDefault();
      zoom(Math.exp(-event.deltaY * .0015), 2 * event.offsetX / el.clientWidth - 1, 1 - 2 * event.offsetY / el.clientHeight);
    }
    function down(event) {
      el.setPointerCapture(event.pointerId);
      drag = { id: event.pointerId, pan: event.button !== 0 || event.shiftKey, x: event.clientX, y: event.clientY };
    }
    function move(event) {
      if (drag?.id !== event.pointerId || !el.hasPointerCapture(event.pointerId)) return;
      const dx = event.clientX - drag.x, dy = event.clientY - drag.y;
      drag.x = event.clientX;
      drag.y = event.clientY;
      if (drag.pan) {
        camera.x += 2 * dx / el.clientWidth;
        camera.y -= 2 * dy / el.clientHeight;
      } else {
        camera.yaw -= dx * .01;
        camera.pitch = Math.min(Math.PI / 2, Math.max(-Math.PI / 2, camera.pitch + dy * .01));
      }
      render();
    }
    view.current = {
      show(changes) { Object.assign(options, changes); render(); },
      reset(selection) { camera = frame(selection.length ? selection : parts); render(); },
      zoom
    };
    const observer = new ResizeObserver(resize);
    observer.observe(el);
    el.addEventListener("wheel", wheel, { passive: false });
    el.addEventListener("pointerdown", down);
    el.addEventListener("pointermove", move);
    resize();
    scene.loadTextures().then(failed => {
      if (active) { setWarnings([...data.warnings, ...failed]); render(); }
    });
    return () => {
      active = false;
      view.current = null;
      observer.disconnect();
      cancelAnimationFrame(request);
      el.removeEventListener("wheel", wheel);
      el.removeEventListener("pointerdown", down);
      el.removeEventListener("pointermove", move);
      scene.dispose();
      if (!el.isConnected) el.getContext("webgl2")?.getExtension("WEBGL_lose_context")?.loseContext();
    };
  }, [data, parts]);
  React.useEffect(() => {
    view.current?.show({ wire, materials, normals, hidden, weights });
  }, [wire, materials, normals, hidden, weights]);
  function select(part) {
    setSolo(part);
    if (!part) setMuted(new Set());
    view.current?.reset(part ? [part] : parts.filter(p => active.get(p)));
  }
  function toggle(part) {
    const next = new Set(solo ? hidden : muted);
    setSolo(null);
    if (next.has(part)) next.delete(part);
    else next.add(part);
    setMuted(next);
  }
  return <div className="ef3-body">
    <section className="ef3-stage">
      <canvas ref={canvas} aria-label={text("gestures")} onContextMenu={event => event.preventDefault()}
        onDoubleClick={() => view.current?.reset(visible.length ? visible : parts)} />
      <div className="ef3-tools">
        <button className="btn btn-sm" aria-pressed={materials} disabled={wire || !data.textures.length} onClick={() => setMaterials(!materials)}>{text("materials")}</button>
        {hasNormals && <button className="btn btn-sm" aria-pressed={normals} disabled={wire || !materials}
          onClick={() => setNormals(!normals)}>{text("normal")}</button>}
        <button className="btn btn-sm" aria-pressed={wire} onClick={() => setWire(!wire)}>{text("wire")}</button>
        <button className="icon-btn" aria-label={text("out")} onClick={() => view.current?.zoom(.8)}><Icon name="minus" size={15} /></button>
        <button className="icon-btn" aria-label={text("in")} onClick={() => view.current?.zoom(1.25)}><Icon name="plus" size={15} /></button>
        <button className="btn btn-sm" onClick={() => view.current?.reset(visible.length ? visible : parts)}><Icon name="refresh" size={13} />{text("reset")}</button>
      </div>
      {(error || !visible.length) && <div className="ef3-empty">{error || text("allHidden")}</div>}
      <div className="ef3-gesture">{text("gestures")}</div>
    </section>
    <aside className="ef3-parts">
      <header>
        <div><strong>{text("faces", { faces: number(faces) })}</strong>
          <span>{text("parts", { visible: visible.length, total: parts.length })}</span></div>
        <button className="btn btn-sm" disabled={!canReset} aria-pressed={comparing}
          onClick={() => setComparing(!comparing)}>{text(comparing ? "back" : "compare")}</button>
      </header>
      <div className="ef3-tabs">
        {[["outfit", switches.length], ["shape", shapes.length], ["mesh", parts.length]].map(([id, count]) =>
          count > 0 && <button className="btn btn-sm" key={id} onClick={() => setPanel(id)}
            aria-pressed={panel === id}>{text(id)} {count}</button>)}
      </div>
      <div className="ef3-scroll" key={panel}>
        {panel === "outfit" && switches.map(({ id, name, options }) => <label className="ef3-switch" key={id} title={id}>
          <span>{name}</span>
          {options.length === 2 ? <input type="checkbox" checked={!!values[id]} disabled={comparing}
            onChange={event => change("choices", id, Number(event.target.checked))} /> :
            <select value={values[id]} disabled={comparing} onChange={event => change("choices", id, Number(event.target.value))}>
              {options.map(option => <option key={option} value={option}>{option}</option>)}
            </select>}
        </label>)}
        {panel === "shape" && shapes.map(({ id, name }) => <label className="ef3-shape" key={id} title={id}>
          <span>{name}</span><output>{Math.round((weights[id] || 0) * 100)}%</output>
          <input type="range" min="-1" max="1" step=".01" value={weights[id] || 0} disabled={comparing}
            aria-label={name} onDoubleClick={() => change("weights", id, 0)}
            onChange={event => change("weights", id, Number(event.target.value))} />
        </label>)}
        {panel === "mesh" && data.meshes.map((mesh, i) => <section key={i}>
          <h4 title={mesh.name}>{mesh.name}</h4>
          {mesh.parts.map((part, j) => {
            const maps = [part.texture, part.normal, part.cutout, part.mask].map(id => data.textures[id]).filter(Boolean);
            return <div key={j} className="ef3-part">
              <label title={[part.name, ...maps.map(map => map.name + " · " + map.format)].join("\n")}>
                <input type="checkbox" checked={!hidden.has(part)} disabled={comparing || !active.get(part)} onChange={() => toggle(part)} />
                <span>{part.name}</span><small>{number(part.count / 3)}</small>
              </label>
              <button className="icon-btn icon-btn-sm" title={text("solo")} aria-label={text("solo") + " " + part.name}
                disabled={comparing} aria-pressed={solo === part} onClick={() => select(solo === part ? null : part)}><Icon name="eye" size={14}/></button>
            </div>;
          })}
        </section>)}
      </div>
      <div className="ef3-restore">
        {panel === "mesh" && <button className="btn btn-sm" disabled={comparing} onClick={() => select(null)}>{text("all")}</button>}
        <button className="btn btn-sm" disabled={!canReset} onClick={restore}>{text("restore")}</button>
      </div>
      <footer>
        {unknown > 0 && <p>{text("dynamic", { n: unknown })}</p>}
        {warnings.length > 0 && <details><summary>{text("warningCount", { n: warnings.length })}</summary>
          {warnings.map((warning, i) => <p key={i}>{warning}</p>)}
        </details>}
        <span>{text("static")}</span>
      </footer>
    </aside>
  </div>;
}

export default function EfmrPreview({ characterName, mod, onClose }) {
  const dialog = React.useRef();
  const [source, setSource] = React.useState(null);
  const [selection, setSelection] = React.useState(null);
  const [data, setData] = React.useState(null);
  const [error, setError] = React.useState("");
  const [covers, setCovers] = React.useState(false);
  const [edits, setEdits] = React.useState(original);
  const busy = !data && !error;
  const choose = (model, lod) => {
    if (model !== selection.model) setEdits(original);
    setData(null);
    setError("");
    setSelection({ model, lod });
  };
  React.useEffect(() => {
    const el = dialog.current;
    el.showModal();
    const session = crypto.randomUUID();
    let active = true;
    window.api.efmrPreview3D({ action: "open", session, characterName, modName: mod.name }).then(result => {
      if (!active) return;
      if (!result?.models?.[0]?.lods?.length || result.error) {
        setError(result?.error || text("noMesh"));
        return;
      }
      setSource({ session, models: result.models });
      setSelection({ model: 0, lod: result.models[0].lods[0] });
    }).catch(error => { if (active) setError(error?.message || text("unreadable")); });
    return () => {
      active = false;
      el.close();
      void window.api.efmrPreview3D({ action: "close", session });
    };
  }, [characterName, mod.name]);
  React.useEffect(() => {
    if (!source || !selection) return;
    let active = true;
    window.api.efmrPreview3D({ action: "load", session: source.session, ...selection }).then(result => {
      if (!active) return;
      if (!result?.meshes?.some(mesh => mesh.parts.length) || result.error) setError(result?.error || text("noMesh"));
      else setData(result);
    }).catch(error => { if (active) setError(error?.message || text("unreadable")); });
    return () => { active = false; };
  }, [source, selection]);
  const current = source?.models[selection?.model];
  return createPortal(<dialog className="ef3" aria-label={text("title")} ref={dialog} onCancel={onClose}>
    <header className="ef3-heading">
      <Icon name="box" size={18} /><strong>{text("title")}</strong><span>{mod.displayName || mod.name}</span>
      <button type="button" className="btn btn-sm" disabled={covers} onClick={() => setCovers(true)}>
        <Icon name="image" size={14}/>{text("covers")}
      </button>
      <button className="icon-btn" aria-label={t("common.actions.close")} onClick={onClose}><Icon name="x" size={17}/></button>
    </header>
    {covers && <Covers characterName={characterName} dismiss={() => setCovers(false)} />}
    {current && <div className="ef3-picker">
      <label>{text("model")}
        <select className="input" value={selection.model} disabled={busy} onChange={event => {
          const model = Number(event.target.value);
          choose(model, source.models[model].lods[0]);
        }}>
          {source.models.map(({ name }, i) => <option key={i} value={i}>{name}</option>)}
        </select>
      </label>
      <div>{current.lods.map(lod => <button key={lod} className="btn btn-sm" disabled={busy}
        aria-pressed={selection.lod === lod} onClick={() => { if (selection.lod !== lod) choose(selection.model, lod); }}>LOD {lod}</button>)}</div>
    </div>}
    {data ? <Viewport data={data} edits={edits} setEdits={setEdits} /> : <div className="ef3-empty" role="status">{error || text("loading")}</div>}
  </dialog>, document.body);
}
