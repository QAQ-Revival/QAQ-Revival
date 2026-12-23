import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Icon } from "../../components/Icon.jsx";
import { normalizeSearchValue } from "../characters/model/characterHelpers.js";
import { DEFAULT_DETAIL_WIDTH } from "../mods/hooks/useModGallery.js";
import { ArknightsInlinePreview, ArknightsPreviewPane, TabRow, previewHeight, usePreview } from "./ArknightsModPreview.jsx";
import { ArknightsStoryRelations, useStoryImpact, useVersionSwitch } from "./ArknightsStoryRelations.jsx";
import { useVersionMenu, VersionMenuButton } from "./ArknightsVersionMenu.jsx";
import { LISTED } from "./listed.js";
import { bundleParts, modTitle, operatorParts, partCards, partChanges, partRequest, partSummary, storyParts } from "./parts.js";
import { partStill } from "./preview/partStill.js";
import { QualitySwitch, useQuality, useComparison } from "./ArknightsQuality.jsx";

const label = (id, values) => t("arknights.parts." + id, values);
const ICONS = { illustration: "image", dynamic: "sparkles", battle: "user", base: "user", story: "message", voice: "play", cg: "image", background: "image",
  namecards: "image", themes: "image", homeBackgrounds: "image", music: "play", sounds: "play", other: "layers" };
const FILTERS = ["all", "modded"];

// The list and detail are nested scrollports. A margin on the window alone
// can't see past their clipping edges.
let observer;
const watched = new Map();
function useVisible(retained) {
  const ref = React.useRef(null);
  const [visible, setVisible] = React.useState(false);
  React.useEffect(() => {
    const node = ref.current;
    observer ||= new IntersectionObserver(entries => {
      for (const entry of entries) watched.get(entry.target)?.(entry.isIntersecting);
    }, { scrollMargin: "360px 0px" });
    let opened = false;
    watched.set(node, near => {
      if (!retained) return setVisible(near);
      retained.delete(node);
      if (near) {
        opened = true;
        setVisible(true);
      } else if (opened) {
        // Keep a short history in this detail pane. Scrolling back reuses the
        // actual player, including its decoded picture, tabs and zoom.
        retained.set(node, setVisible);
        if (retained.size > 6) {
          const oldest = retained.keys().next().value;
          retained.get(oldest)(false);
          retained.delete(oldest);
        }
      }
    });
    observer.observe(node);
    return () => { observer.unobserve(node); watched.delete(node); retained?.delete(node); };
  }, [retained]);
  return [ref, visible];
}

// The part as it looks now: in the Mod that holds it, else in the game.
export function PartThumb({ source, part, kind, still = true }) {
  const [ref, visible] = useVisible();
  const [picture, setPicture] = React.useState(null);
  const key = JSON.stringify(source) + part;
  const url = picture?.key === key && picture.url;
  React.useEffect(() => {
    // A sound has no picture, and asking for one would open every bundle of a long list.
    if (!visible || !still || picture?.key === key) return;
    const controller = new AbortController();
    partStill(source, part, controller.signal).then(value => {
      if (!controller.signal.aborted && value) setPicture({ key, url: value });
    }).catch(() => {});
    return () => controller.abort();
  }, [visible, key, still, picture]);
  return <span ref={ref} className={`ak-library-cover ak-part-thumb is-${kind}`}>
    {url ? <img alt="" src={url} decoding="async" onError={() => setPicture({ key, url: null })} /> : <Icon name={ICONS[kind] || "layers"} size={22} />}
  </span>;
}

function PartRow({ part, scope, selected, onSelect, enhanced }) {
  const lead = part.effective;
  const source = lead || part.blocked ? { kind: "mod", ...(lead || part.versions[0]).owner } : scope.original(part);
  return <div className={`mod-row ak-work-row ak-part-row${selected ? " selected" : ""}${lead ? " is-lit" : ""}`}>
    <button type="button" className="ak-work-choose" data-ak-part={part.key} aria-current={selected || undefined} onClick={onSelect}
      title={[part.owner, part.title, part.note].filter(Boolean).join(" · ")}>
      <PartThumb source={{ ...source, enhanced }} part={part.key} kind={part.kind} still={!scope.audio && !part.blocked} />
      <span className="ak-story-label">
        <strong>{part.title}</strong>
        <span className={lead ? "is-enabled" : ""}>{partSummary(part)}</span>
      </span>
      {part.versions.length > 0 && <span className="ak-part-count">{label("versions", { count: part.versions.length })}</span>}
      <Icon name="chevron-right" size={14} />
    </button>
  </div>;
}

// Stay in the game browser. A story spans multiple bundles, while one
// catalogue entry (including audio) opens its complete merged file.
function GameResources({ model, titlebar, loading, empty, story = false, only, names }) {
  const [picked, setPicked] = React.useState("");
  const parts = model.parts.filter(part => !part.blocked).sort((a, b) => Number(!!b.effective) - Number(!!a.effective));
  const current = parts.find(part => part.key === (only || picked)) || parts[0];
  return <section className="mod-list-panel mod-library-panel ak-game-view" aria-busy={loading}>
    {titlebar}
    {!current ? <div role="status" className="empty-state">{loading ? t("common.status.loading") : empty}</div> : <>
      {story && <TabRow options={parts.map(part => ({ id: part.key, label: part.title,
        notice: part.effective ? t("arknights.preview.moddedTab") : undefined }))}
        label={current.owner} value={current.key} onChange={setPicked} />}
      <ArknightsPreviewPane key={current.key} source={{ kind: "bundle", bundle: current.bundle }}
        partKey={story ? current.key : undefined} names={names} />
    </>}
  </section>;
}

function PartPreview({ source, title, filter, retained, listing }) {
  const [ref, visible] = useVisible(retained);
  const [height] = React.useState(previewHeight);
  React.useLayoutEffect(() => {
    if (!visible) return;
    const node = ref.current;
    const resize = new ResizeObserver(([entry]) => {
      if (entry.contentRect.height && node.querySelector('[data-ready="true"]')) {
        node.style.setProperty("--ak-measured-height", entry.borderBoxSize[0].blockSize + "px");
      }
    });
    resize.observe(node);
    return () => resize.disconnect();
  }, [visible]);
  const empty = <p className="ak-preview-empty">{label(source.kind === "mod" ? "nothing" : "unreadable")}</p>;
  return <div ref={ref} className="ak-part-preview" style={{ "--ak-preview-height": height + "px" }}>
    {visible ? <ArknightsInlinePreview source={source} listing={listing} title={title} cover={empty} eager={false} {...filter} /> :
      <div className="ak-inline-preview-placeholder" />}
  </div>;
}

export function PartCard({ part, version, scope, filter, busy, onUse, menu, retained, compare, comparison, enhanced, children }) {
  const used = version ? version.enabled : !part.effective;
  const hdLabel = label(enhanced ? "compareHDOn" : "compareHDOff");
  const title = version ? modTitle(version.mod) : label("gameVersion");
  const source = version ? { kind: "mod", ...version.owner } : scope.original(part);
  const from = version?.mod.packageName;
  const issue = version?.blocked && (version.mod.arknightsScope?.importIssue || label(part.kind === "voice" ? "voiceHint" : "convertHint"));
  return <section className={`ak-part-card${used ? " is-used" : ""}`} data-ak-version={version ? version.id : ""}>
    <div className="ak-part-card-head" onContextMenu={version ? event => menu.open(version, event) : undefined}>
      <span className="ak-part-card-title"><span className="ak-part-card-name"><strong title={title}>{title}</strong>
        {version && <VersionMenuButton onOpen={event => menu.open(version, event)} />}</span>
        {from && from !== title && <small title={from}>{t("arknights.version.package", { name: from })}</small>}</span>
      <span className="ak-part-card-actions">
        {compare && !version?.blocked && !used && <button type="button" className="ak-card-action" data-ak-compare="" disabled={busy || comparison?.pending}
          aria-label={label("compare")} title={label("compare")} onClick={() => compare(version)}><Icon name="compare" size={19} /></button>}
        {compare && !version?.blocked && <button type="button" className="ak-card-action" data-ak-hd-compare="" data-hd-enabled={!!enhanced}
          disabled={busy || comparison?.pending} aria-label={hdLabel} title={hdLabel}
          onClick={() => compare(version, true)}><Icon name="hd" size={20} /></button>}
        {used && version ? <button type="button" className="ak-card-action is-used" disabled={busy}
          aria-label={label("stopUsing")} title={label("stopUsing")} data-ak-release={version.id}
          onClick={() => onUse(version.id)}><Icon name="check" size={18} strokeWidth={3} /></button> :
        used ? <span className="ak-card-action is-used" role="img" aria-label={label("inUse")} title={label("inUse")}>
          <Icon name="check" size={18} strokeWidth={3} />
        </span> : !version?.blocked && <button type="button" className="ak-card-action is-pick" disabled={busy}
          aria-label={label("use")} title={label("use")} data-ak-use={version ? version.id : ""}
          onClick={() => onUse(version ? version.id : null)} />}
      </span>
    </div>
    {children}
    {issue && <p className="ak-part-hint">{issue}</p>}
    {comparison?.base === (version?.id ?? null) && comparison.error && <p role="alert" className="ak-part-hint is-conflict">{comparison.error}</p>}
    <PartPreview key={String(enhanced)} source={source} filter={version?.blocked ? {} : filter} retained={retained} listing={!version ? scope.listing : undefined}
      title={part.owner + " · " + part.title + " · " + title} />
  </section>;
}

// Fold just the preview list. The version picker, comparison dialog, presets
// and part selection always have the full, unmodified list of alternatives.
function usePreviewGroups(part) {
  const [result, setResult] = React.useState(null);
  const [expanded, setExpanded] = React.useState(new Set());
  React.useEffect(() => {
    const versions = part.versions;
    if (!window.api.arknightsGroupPreviews || versions.length<2 || versions.length>64 ||
        !["illustration","battle","base","dynamic","story"].includes(part.kind) || versions.some(v=>v.blocked)) return;
    let cancelled = false;
    const timer = setTimeout(async () => {
      try {
        const data = await window.api.arknightsGroupPreviews({ key: part.key, versions: versions.map(v=>v.owner) });
        if (!cancelled && data.success) setResult({ versions, groups: data.groups });
      } catch { /* An unavailable optional preview must leave all cards usable. */ }
    }, 300);
    return () => { cancelled = true; clearTimeout(timer); };
  }, [part.key, part.kind, part.versions]);
  const groups = new Map(), hidden = new Set();
  let count = 0;
  if (result?.versions === part.versions) for (const { base, others } of result.groups) {
    const id = part.versions[base].id;
    const entries = others.map(({index}) => part.versions[index]).filter(v => !v.enabled);
    if (!entries.length) continue;
    const open = expanded.has(id);
    for (const v of entries) hidden.add(v.id);
    count += entries.length;
    const description = others.some(v=>v.match==="coverage") ? "groupCoverage" :
      others.some(v=>v.match==="near") ? "groupNear" : "groupSame";
    const toggle = () => setExpanded(prev => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id); else next.add(id);
      return next;
    });
    groups.set(id, { entries, open, control: <div className="ak-similar" title={label("groupHint")}>
      <button className="link-btn" type="button" data-ak-expand="" aria-expanded={open} onClick={toggle}>
        {label(open ? "hideSimilar" : "showSimilar", {count: entries.length})}
      </button>
      <span>{label(description)} · {entries.map(v=>modTitle(v.mod)).join("、")}</span>
    </div> });
  }
  return { groups, hidden, count };
}

function PartDetail({ part, scope, busy, error, width, onUse, menu, quality }) {
  const pane = React.useRef(null);
  const retained = React.useMemo(() => new Map(), []);
  const ids = part.versions.map(version => version.id).sort().join("\n");
  const comparison = useComparison(part, scope);
  const cards = React.useMemo(() => partCards(part), [part.key, ids]);
  const { groups, hidden, count } = usePreviewGroups(part);
  const total = part.versions.length;
  const visible = cards.filter(id => !hidden.has(id)).flatMap(id => {
    const group = groups.get(id);
    return group?.open ? [id, ...group.entries.map(v => v.id)] : [id];
  });
  const filter = React.useMemo(() => scope.preview(part), [scope, part.key]);
  React.useLayoutEffect(() => { if (pane.current) pane.current.scrollTop = 0; }, [part.key]);
  return <aside className="mod-detail-panel ak-work-detail ak-part-detail" id="mod-detail-panel" style={{ "--mod-detail-width": width + "px" }}>
    <div className="mod-detail-card" ref={pane}>
      <header className="mod-detail-header">
        <div className="mod-detail-heading">
          <span className="mod-detail-name" title={part.owner + " · " + part.title}>{part.owner} · {part.title}</span>
        </div>
        {!scope.audio && !part.blocked && <QualitySwitch state={quality} part={part} />}
        <span className="mod-view-count">{count ? label("groupCount", { count: total-count, total }) : label("versions", { count: total })}</span>
      </header>
      {!part.versions.length && <p className="ak-part-hint">{label("noneHint")}</p>}
      {error && <p className="ak-part-hint is-conflict" role="alert">{error}</p>}
      {visible.map(id => {
        const version = id === null ? null : part.versions.find(item => item.id === id);
        if (id !== null && !version) return null;
        return <PartCard key={id ?? ""} retained={retained} part={part} version={version} scope={scope} filter={filter} busy={busy} onUse={onUse} menu={menu}
          {...comparison} enhanced={quality.enabled(part.key)}>{groups.get(id)?.control}</PartCard>;
      })}
      {scope.characterName && part.kind === "story" && !part.blocked &&
        <ArknightsStoryRelations characterName={scope.characterName} mod={{ name: "", arknightsScope: { bundles: [{ key: part.key, bundle: part.bundle }] } }} />}
    </div>
  </aside>;
}

function Splitter({ gallery }) {
  const { setGalleryDetailWidth, setIsResizingGallery, minDetailWidth, maxDetailWidth, visibleDetailWidth } = gallery;
  return <div className="mod-gallery-splitter">
    <div className="mod-gallery-splitter-handle" role="separator" tabIndex={0} aria-orientation="vertical"
      aria-label={t("mods.details.resizeLabel")} aria-controls="mod-detail-panel" title={t("mods.details.resizeHint")}
      aria-valuemin={minDetailWidth} aria-valuemax={maxDetailWidth} aria-valuenow={visibleDetailWidth}
      onMouseDown={event => { event.preventDefault(); setIsResizingGallery(true); }}
      onDoubleClick={() => setGalleryDetailWidth(DEFAULT_DETAIL_WIDTH)}
      onKeyDown={event => {
        const values = { ArrowLeft: visibleDetailWidth + 24, ArrowRight: visibleDetailWidth - 24, Home: minDetailWidth, End: maxDetailWidth };
        if (!Object.hasOwn(values, event.key)) return;
        event.preventDefault();
        setGalleryDetailWidth(Math.min(maxDetailWidth, Math.max(minDetailWidth, values[event.key])));
      }} />
  </div>;
}

// Parts in rows, each with the version in use. A part opens beside the list
// with every version in its own player, the one in use first, and one button
// gives the part to it. `scope` says where the game's own version of a part
// is read (`original`) and what of a source belongs to the part (`preview`).
function PartsWorkspace({ model, scope, resetKey, focus = "", titlebar, gallery, loading, note, empty, storyIndex, onChanged, onTools, notify }) {
  const quality = useQuality(scope.characterName);
  const impact = useStoryImpact(storyIndex);
  const switching = useVersionSwitch();
  const [selected, setSelected] = React.useState(focus);
  const [filter, setFilter] = React.useState("all");
  const [query, setQuery] = React.useState("");
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState("");
  const [notice, setNotice] = React.useState(null);
  const say = notify || setNotice;
  const menu = useVersionMenu({ notify: say, onChanged, onTools });
  React.useEffect(() => { setSelected(focus); setFilter("all"); setQuery(""); setError(""); }, [resetKey, focus]);
  const needle = normalizeSearchValue(query);
  const found = part => !needle || [part.title, part.key, ...part.versions.map(version => modTitle(version.mod))].some(value => normalizeSearchValue(value).includes(needle));
  const shown = part => found(part) && (filter === "all" || part.versions.length > 0);
  const visible = model.parts.filter(shown);
  const current = visible.find(part => part.key === selected) || visible.find(part => part.effective) || visible.find(part => part.versions.length) || visible[0];
  const counts = { all: model.parts.length, modded: model.parts.filter(part => part.versions.length).length };

  async function use(part, chosen) {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      // The same question as every other switch of a story resource, once.
      if (!(await impact.confirm(partChanges(part, chosen)))) return;
      const result = await switching.run(window.api.arknightsUsePart, partRequest(part, chosen));
      if (result?.cancelled) return;
      if (!result?.success) throw Error(result?.error || t("mods.errors.read"));
      await onChanged?.();
      if (result.reloadError) say({ type: "error", message: t("arknights.reloadToggleFailed", { error: result.reloadError }) });
    } catch (failure) {
      setError(failure.message);
      // What the page showed was stale. Show what is there now.
      await onChanged?.();
    } finally { setBusy(false); }
  }

  return <>
    {impact.dialog}
    {switching.dialog}
    {menu.element}
    {notice && <p className="ak-parts-notice" role="status"><span>{notice.message}</span><button type="button" className="icon-btn icon-btn-sm" aria-label={t("common.actions.close")} onClick={() => setNotice(null)}><Icon name="x" size={14} /></button></p>}
    <section className="mod-list-panel mod-library-panel ak-parts" aria-busy={busy || loading}>
      {titlebar}
      <div className="ak-work-toolbar ak-parts-toolbar">
        {quality.operator && <QualitySwitch state={quality} />}
        <div className="ak-content-tabs" role="group" aria-label={label("filter")}>
          {FILTERS.map(id =>
            <button key={id} type="button" className="chip sort-option" data-ak-part-filter={id} aria-pressed={filter === id}
              onClick={() => setFilter(id)}>{label("filters." + id)} <span>{counts[id]}</span></button>)}
        </div>
        {(model.parts.length > 12 || query) && <div className="search-field">
          <Icon name="search" size={14} />
          <input type="search" className="mod-search-input" aria-label={label("search")} placeholder={label("search")}
            value={query} onChange={event => setQuery(event.target.value)} />
        </div>}
        {note && <span className="ak-parts-note" role="status" title={note}>{label("noGame")}</span>}
      </div>
      <div className="mods-list">
        {!visible.length && <div role="status" className="empty-state">
          {loading ? t("common.status.loading") : filter === "all" && !needle ? empty : t("characters.search.noMatches")}
        </div>}
        {model.sections.map(section => {
          const rows = section.parts.filter(shown);
          if (!rows.length) return null;
          return <React.Fragment key={section.id}>
            <h3 className="ak-content-heading">{section.title} <small>{label("sectionCount", { modded: section.modded, count: section.parts.length })}</small></h3>
            {rows.map(part => <PartRow key={part.key} part={part} scope={scope} selected={part === current} enhanced={quality.enabled(part.key)}
              onSelect={() => { setSelected(part.key); setError(""); }} />)}
          </React.Fragment>;
        })}
      </div>
    </section>
    {current && <>
      <Splitter gallery={gallery} />
      <PartDetail key={current.key} part={current} scope={scope} busy={busy} error={error || quality.error} quality={quality} width={gallery.visibleDetailWidth}
        onUse={chosen => use(current, chosen)} menu={menu} />
    </>}
  </>;
}

// The operator by part: everything the game has for the operator, outfit by outfit.
export default function ArknightsParts({ characterName, originalParts, mods, sections, titlebar, gallery, focus, onChanged, onTools, notify, onPartCounts }) {
  const source = React.useMemo(() => ({ kind: "game", characterName, partsOnly: true }), [characterName]);
  const game = usePreview(source);
  const pending = !game.index && !game.error && !originalParts?.length;
  const model = React.useMemo(() => operatorParts({ index: game.index, originalParts, mods: pending ? [] : mods, sections, characterName }),
    [game.index, originalParts, pending, mods, sections, characterName]);
  const scope = React.useMemo(() => ({ characterName, original: () => source, listing: { index: game.index, error: game.error },
    preview: part => ({ partKey: part.key }) }), [source, game.index, game.error]);
  // A version the page is asked to show opens with its part.
  const target = focus && model.parts.find(part => part.versions.some(version => version.owner.modName === focus))?.key;
  const partCount = model.parts.length, enabledPartCount = model.parts.filter(p => p.effective).length;
  React.useEffect(() => {
    if (game.index) onPartCounts?.({ characterName, partCounts: { partCount, enabledPartCount } });
  }, [characterName, game.index, partCount, enabledPartCount, onPartCounts]);
  const heading = typeof titlebar === "function" ? titlebar(!game.index && !game.error ? undefined :
    { partCount, enabledPartCount }) : titlebar;
  return <PartsWorkspace model={model} scope={scope} resetKey={characterName} focus={target || ""} titlebar={heading} gallery={gallery}
    loading={pending} note={game.error} empty={label("empty")}
    onChanged={onChanged} onTools={onTools} notify={notify} />;
}

// A story by part: its pictures, backgrounds and portraits, each read from the game's own bundle
// when no version is in use. `mode` "game" shows the story as the game has it now.
export function ArknightsStoryParts({ view, titlebar, gallery, mode, focus, onTools }) {
  const { story, storyIndex } = view;
  const operators = React.useMemo(() => new Map(Object.entries(storyIndex?.operators || {})), [storyIndex?.operators]);
  const model = React.useMemo(() => storyParts({ story, index: storyIndex, operators }), [story, storyIndex, operators]);
  const scope = React.useMemo(() => ({ original: part => ({ kind: "bundle", bundle: part.bundle }), preview: part => ({ partKey: part.key }) }), []);
  if (mode === "game") return <GameResources key={story.id} model={model} titlebar={titlebar} loading={!storyIndex?.ready} empty={label("storyEmpty")} story names={storyIndex?.names} />;
  return <PartsWorkspace model={model} scope={scope} resetKey={story.id} focus={focus} titlebar={titlebar} gallery={gallery}
    loading={!storyIndex?.ready} empty={label("storyEmpty")} storyIndex={storyIndex} onChanged={() => view.refresh()} onTools={onTools} />;
}

// A kind the game can list in full, by part: every object of it the game has, each with its Mods
// beside the game's own.
export function ArknightsBundleParts({ view, id, only, titlebar, gallery, mode, focus, onTools }) {
  const { audio, sections, sectionOf } = LISTED[id];
  const listing = React.useMemo(() => only ? [only] : [], [only]);
  const title = t("arknights.categories.groups." + (id === "other" ? view.item?.item.section || "misc" : id));
  const mods = view.item?.mods;
  const names = view.storyIndex?.names;
  const model = React.useMemo(() => bundleParts({ bundles: listing || [], mods, kind: id, title, sections, sectionOf, names }),
    [listing, mods, id, title, names]);
  const scope = React.useMemo(() => ({ original: part => ({ kind: "bundle", bundle: part.key }), preview: part => ({ partKey: part.key }), audio }), [audio]);
  if (mode === "game") return <GameResources key={only} only={only} model={model} titlebar={titlebar} loading={!listing} empty={label("categoryEmpty")} names={names} />;
  return <PartsWorkspace model={model} scope={scope} resetKey={only || id} focus={focus} titlebar={titlebar} gallery={gallery}
    loading={!listing} note={listing && !listing.length ? title : ""} empty={label("categoryEmpty")} storyIndex={view.storyIndex}
    onChanged={() => view.refresh()} onTools={onTools} />;
}
