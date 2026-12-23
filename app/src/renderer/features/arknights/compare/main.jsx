import React, { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { t, setLanguage } from "../../../../shared/i18n/index.mjs";
import { ComparisonStage, decode } from "./stage.js";
import "../../../styles/tokens.css";
import "../../../styles/base.css";
import "./style.css";

const api = window.comparison;
const word = (key, args) => t("arknights.visual." + key, args);
const modes = ["side", "overlay", "wipe", "difference"];
const paper = document.documentElement;
const theme = localStorage.getItem("qaqr.theme") || "dark";
const dark = theme === "system" ? matchMedia("(prefers-color-scheme: dark)").matches : theme !== "light";
paper.dataset.theme = dark ? "dark" : "light";

function itemTitle(row) {
  if (row.plate) return word(row.plate) + " · " + row.name;
  return ["front", "back", "build"].includes(row.role) ? t("arknights.parts.diffRole." + row.role) : row.name;
}

function matchingIndex(list, item) {
  const same = list.findIndex(v => v.kind === item.kind && (item.kind === "spine" ? v.role === item.role : v.name === item.name));
  if (same >= 0 || !item.plate) return same;
  const matches = list.filter(v => v.kind === item.kind && v.plate === item.plate);
  return matches.length === 1 ? list.indexOf(matches[0]) : -1;
}

function initialItems(lists) {
  const [a,b] = lists;
  const rank = item => ({ front: 0, build: 1, dynamic: 2, back: 4 })[item.role] ?? (item.plate === "companion" ? 5 : 3);
  for (const v of [...a].sort((x,y) => rank(x)-rank(y))) {
    const j = matchingIndex(b, v);
    if (j >= 0) return [a.indexOf(v), j];
  }
  return [0,0];
}

function Player({ versions, config }) {
  const canvas = useRef(null), stage = useRef(null), seek = useRef(null), clock = useRef(null);
  const draw = useRef(() => {}), phase = useRef(0);
  const [lists, setLists] = useState(null), [items, setItems] = useState([0,0]);
  const [mode, setMode] = useState(2), [mix, setMix] = useState(.5), [gain, setGain] = useState(config.quality ? 4 : 1);
  const [background, setBackground] = useState(dark), [zoom, setZoom] = useState(100);
  const [loaded, setLoaded] = useState(null), [playing, setPlaying] = useState(false);
  const [error, setError] = useState(""), [animation, setAnimation] = useState("");
  const [duration, setDuration] = useState(0);
  const [details, setDetails] = useState(null);
  const reportId = useRef(0);
  const drag = useRef(null);
  const [a,b] = versions;

  useEffect(() => {
    try { stage.current = new ComparisonStage(canvas.current); }
    catch (err) { setError(err.message); }
    return () => stage.current?.dispose();
  }, []);

  useEffect(() => {
    let active = true;
    setLists(null); setLoaded(null); setDetails(null); setPlaying(false); setError("");
    Promise.all([a,b].map(i => api.list(i))).then(rows => {
      if (!active) return;
      if (rows.some(list => !list.length)) throw Error(word("noImage"));
      setItems(initialItems(rows));
      setLists(rows);
    }).catch(e => { if (active) setError(e.message); });
    return () => { active = false; reportId.current++; };
  }, [a,b]);

  useEffect(() => {
    if (!lists) return;
    let active = true;
    setError(""); setPlaying(false); setLoaded(null);
    async function load(limit) {
      const assets = [];
      try {
        for (const i of [0,1]) {
          const data = await api.load(versions[i], items[i]);
          if (!active) return;
          assets.push(await decode(data, limit));
        }
        if (!active) return;
        if (!!assets[0].model !== !!assets[1].model) throw Error(word("mismatch"));
        const view = stage.current;
        if (!view) throw Error(t("arknights.preview.webgl"));
        const state = view.load(assets);
        phase.current = 0;
        setAnimation(state.initial);
        setDuration(view.animate(state.initial));
        view.reset(); setZoom(100);
        setLoaded(state);
      } finally { assets.forEach(asset => asset.close()); }
    }
    const maxSide = stage.current?.maxSide;
    load(maxSide).catch(async err => {
      if (!active) return;
      // Drop both full-size bitmaps before retrying. The file comparison still
      // uses original resources, never these reduced previews.
      if (maxSide > 2048 && (err instanceof RangeError || err.name === "InvalidStateError")) {
        try { await load(2048); return; } catch (retryError) { err = retryError; }
      }
      if (active) setError(err.message);
    });
    return () => { active = false; };
  }, [lists, items]);

  useEffect(() => {
    if (!loaded) return;
    const view = stage.current;
    let raf = 0, last = 0;
    function render() {
      view.draw(mode, mix, gain, phase.current, background);
      if (seek.current) seek.current.value = phase.current;
      if (clock.current) clock.current.textContent = (phase.current * duration).toFixed(2) + " / " + duration.toFixed(2) + " s";
    }
    function tick(now) {
      if (!last || now-last >= 1000/60-1) {
        if (last) phase.current = (phase.current + Math.min(100, now-last)/1000/duration) % 1;
        last = now;
        render();
      }
      raf = requestAnimationFrame(tick);
    }
    draw.current = render;
    render();
    const observer = new ResizeObserver(render);
    observer.observe(canvas.current);
    if (playing && duration) raf = requestAnimationFrame(tick);
    return () => { cancelAnimationFrame(raf); observer.disconnect(); draw.current = () => {}; };
  }, [loaded, mode, mix, gain, background, playing, duration, animation]);

  useEffect(() => {
    const el = canvas.current;
    function wheel(e) {
      e.preventDefault();
      const view = stage.current;
      if (!view?.ready) return;
      const box = el.getBoundingClientRect();
      const x = (e.clientX-box.left)/box.width;
      view.zoomAt(Math.exp(-e.deltaY * (e.ctrlKey ? .01 : .0018)), (mode === 0 ? (x*2)%1 : x)-.5, (e.clientY-box.top)/box.height-.5);
      setZoom(Math.round(view.zoom*100)); draw.current();
    }
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, [mode]);

  function pick(i,j) {
    const next = [...items];
    next[i] = j;
    const item = lists[i][j];
    const match = matchingIndex(lists[1-i], item);
    if (match >= 0) next[1-i] = match;
    setItems(next);
  }
  function reset() { stage.current?.reset(); setZoom(100); draw.current(); }
  function pan(e) {
    if (!drag.current || !stage.current) return;
    const {offset} = stage.current;
    offset[0] += (e.clientX - drag.current.x) * (mode === 0 ? 2 : 1) / e.currentTarget.clientWidth;
    offset[1] += (e.clientY - drag.current.y) / e.currentTarget.clientHeight;
    drag.current = {x:e.clientX, y:e.clientY};
    draw.current();
  }
  async function inspect() {
    const id = ++reportId.current;
    if (details) { setDetails(null); return; }
    setDetails({ pending:true });
    try {
      const r = await api.details(a,b);
      if (!r.success) throw Error(r.error);
      if (reportId.current === id) setDetails(r.results[0]);
    } catch(e) { if (reportId.current === id) setDetails({error:e.message}); }
  }
  const isMod = !config.quality && a !== b && Math.max(a,b) < config.titles.length-1;
  return <>
    <div className="tools">
      <div className="modes">{modes.map((m,i) => <button key={m} data-compare-mode={m}
        aria-pressed={mode===i} onClick={() => setMode(i)}>{word(m)}</button>)}</div>
      {(mode===1 || mode===2) && <label>A<input aria-label={word("mix")} type="range" min={0} max={1} step={.005} value={mix}
        onChange={e => setMix(Number(e.target.value))} />B</label>}
      {mode===3 && <label>{word("sensitivity")}<input type="range" min={1} max={32} value={gain}
        onChange={e => setGain(Number(e.target.value))} />{gain}×</label>}
      <div className="spacer"/>
      {loaded?.sampled && <span className="hint">{word("sampled")}</span>}
      {isMod && <button onClick={inspect} disabled={details?.pending} aria-pressed={!!details}>{word("files")}</button>}
      {mode!==3 && <button onClick={() => setBackground(v=>!v)}>{word("paper")}</button>}
      <button onClick={reset}>{zoom}% · {word("reset")}</button>
    </div>
    <div className="stage" data-ready={!!loaded}>
      <canvas ref={canvas} onPointerDown={e=>{e.currentTarget.setPointerCapture(e.pointerId); drag.current={x:e.clientX,y:e.clientY};}}
        onPointerMove={pan} onLostPointerCapture={()=>{drag.current=null;}} onDoubleClick={reset}/>
      {loaded && (mode===0 || mode===2) && <div className="seam" style={{left:(mode===0?50:mix*100)+"%"}}
        onPointerDown={e=>{if(mode===2)e.currentTarget.setPointerCapture(e.pointerId);}}
        onPointerMove={e=>{if(mode!==2 || !e.currentTarget.hasPointerCapture(e.pointerId))return;
          const rect=canvas.current.getBoundingClientRect();setMix(Math.max(0,Math.min(1,(e.clientX-rect.left)/rect.width)));}}>
        {mode===2 && <span>↔</span>}
      </div>}
      {!loaded && <div className="notice" role="status">{error || word("loading")}</div>}
      {details && <div className="details">
        <div className="detail-head"><strong>{word("files")}</strong><button onClick={inspect}>×</button></div>
        {details.pending ? word("loading") : details.error || <>
          <div>{details.different ? t("arknights.parts.changedFiles",{total:details.files,changed:details.different}) : t("arknights.parts.identicalPart")}</div>
          {details.samePlate && <p>{t("arknights.parts.samePlate")}</p>}
          {details.changes?.map(row => <section key={row.name}>
            <strong>{row.name}</strong>
            {row.sizes && <div>{row.sizes.map(size=>size.join("×")).join(" → ")}</div>}
            {!!row.changed && <div>{t("arknights.parts.changedPixels",{count:row.changed.toLocaleString(),peak:row.peak})}</div>}
            {row.at && <div>{t("arknights.parts.localEdit",{x:row.at[0],y:row.at[1]})}</div>}
            {row.noise && <div>{t("arknights.parts.scattered")}</div>}
            {row.only && <div>{row.only==="base"?"A":"B"} · {word("exclusive")}</div>}
          </section>)}
        </>}
      </div>}
    </div>
    {loaded && <footer>
      {config.quality && <span className="quality-sizes">{versions.map((v,i) => (i ? "B " : "A ") + stage.current.sizes[i].join("×")).join("  ·  ")}</span>}
      {[0,1].map(i=>lists[i].length>1 && <label key={i}>{i?"B":"A"}<select value={items[i]} onChange={e=>pick(i,+e.target.value)}>
        {lists[i].map((item,k)=><option value={k} key={k}>{itemTitle(item)}</option>)}
      </select></label>)}
      {loaded.names.length > 0 && <select aria-label={word("action")} value={animation} onChange={e=>{
        phase.current=0;setDuration(stage.current.animate(e.target.value));setAnimation(e.target.value);
      }}>{loaded.names.map(name=><option key={name}>{name}</option>)}</select>}
      {duration>0 && <>
        <button onClick={()=>setPlaying(!playing)}>{word(playing?"pause":"play")}</button>
        <input className="seek" ref={seek} type="range" min={0} max={1} step={.001} defaultValue={0} aria-label={word("seek")}
          onChange={e=>{setPlaying(false);phase.current=+e.target.value;draw.current();}}/>
        <span ref={clock}/>
      </>}
      {!duration && <span className="hint">{word(mode===3?"heatHint":"hint")}</span>}
    </footer>}
  </>;
}

function App({ config }) {
  const [versions, setVersions] = useState(config.initial);
  const reviewing = !!config.review;
  const [answered, setAnswered] = useState(false);
  function answer(keep) {
    if (answered) return;
    setAnswered(true);
    api.decide(keep).catch(() => setAnswered(false));
  }
  return <main>
    <header>
      {versions.map((value,i) => <React.Fragment key={i}>
        {i===1 && !reviewing && <button title={word("swap")} onClick={()=>setVersions([versions[1],versions[0]])}>⇄</button>}
        <label><b>{i===0?"A":"B"}</b>{reviewing ? <div className="review-title">
          <strong>{word(i===0?"existing":"incoming")} · {config.titles[value]}</strong>
          <small>{config.review.map(pair=>pair[i].join("×")).join(" + ")}</small>
        </div> : <select value={value} onChange={e=>{
          const next=[...versions];next[i]=Number(e.target.value);setVersions(next);
        }}>{config.titles.map((s,j)=><option value={j} key={j}>{s}</option>)}</select>}</label>
      </React.Fragment>)}
    </header>
    <Player config={config} versions={versions}/>
    {reviewing && <div className="review-actions">
      <span>{word("reviewHint")}</span>
      <button data-import-skip="" disabled={answered} onClick={()=>answer(false)}>{word("skip")}</button>
      <button data-import-keep="" disabled={answered} onClick={()=>answer(true)}>{word("keep")}</button>
    </div>}
  </main>;
}

api.init().then(async config=>{
  await setLanguage(config.language);
  document.title = config.title + " · " + word("title");
  createRoot(document.getElementById("root")).render(<App config={config}/>);
}).catch(error=>{document.getElementById("root").textContent=error.message;});
