import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Icon } from "../../components/Icon.jsx";
import { normalizeSearchValue } from "../characters/model/characterHelpers.js";
import { previewFilter } from "../characters/model/arknightsResources.js";
import { DEFAULT_DETAIL_WIDTH } from "../mods/hooks/useModGallery.js";
import { ArknightsInlinePreview, previewHeight, usePreview } from "./ArknightsModPreview.jsx";
import { BundleQuestion, useStoryImpact } from "./ArknightsStoryRelations.jsx";
import { LISTED } from "./listed.js";
import { bundleParts, modTitle, operatorParts, partCards, partChanges, partRequest, partSummary, storyParts, storyPicture } from "./parts.js";
import { partStill } from "./preview/partStill.js";

const label = (id, values) => t("arknights.parts." + id, values);
const ICONS = { illustration: "image", dynamic: "sparkles", battle: "user", base: "user", story: "message", cg: "image", background: "image",
  namecards: "image", themes: "image", homeBackgrounds: "image", music: "play", sounds: "play", other: "layers" };
const FILTERS = ["all", "modded", "conflict"];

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
export function PartThumb({ source, part, kind, prefer, still = true }) {
  const [ref, visible] = useVisible();
  const [picture, setPicture] = React.useState(null);
  const key = JSON.stringify(source) + part + (prefer?.id || "");
  const url = picture?.key === key && picture.url;
  React.useEffect(() => {
    // A sound has no picture, and asking for one would open every bundle of a long list.
    if (!visible || !still || picture?.key === key) return;
    const controller = new AbortController();
    partStill(source, part, prefer, controller.signal).then(value => {
      if (!controller.signal.aborted && value) setPicture({ key, url: value });
    }).catch(() => {});
    return () => controller.abort();
  }, [visible, key, still, picture]);
  return <span ref={ref} className={`ak-library-cover ak-part-thumb is-${kind}`}>
    {url ? <img alt="" src={url} decoding="async" onError={() => setPicture({ key, url: null })} /> : <Icon name={ICONS[kind] || "layers"} size={22} />}
  </span>;
}

function PartRow({ part, scope, selected, onSelect }) {
  const lead = part.effective;
  const source = lead ? { kind: "mod", ...lead.owner } : scope.original(part);
  return <div className={`mod-row ak-work-row ak-part-row${selected ? " selected" : ""}${lead ? " is-lit" : ""}${part.conflict ? " is-conflict" : ""}`}>
    <button type="button" className="ak-work-choose" data-ak-part={part.key} aria-current={selected || undefined} onClick={onSelect}
      title={part.owner + " · " + part.title}>
      <PartThumb source={source} part={part.key} kind={part.kind} prefer={scope.prefer?.(part)} still={!scope.audio} />
      <span className="ak-story-label">
        <strong>{part.title}</strong>
        <span className={lead ? "is-enabled" : ""}>{partSummary(part)}</span>
      </span>
      {part.conflict && <span className="subject-stacked"><Icon name="alert" size={14} />{label("conflict")}</span>}
      {part.versions.length > 0 && <span className="ak-part-count">{label("versions", { count: part.versions.length + 1 })}</span>}
      <Icon name="chevron-right" size={14} />
    </button>
  </div>;
}

// What the game shows now, at a glance: every part as it is in effect, a Mod's version or the
// game's own, without opening them one by one. A tile opens its part among the versions.
function PartsGallery({ model, scope, titlebar, loading, empty, onOpen }) {
  return <section className="mod-list-panel mod-library-panel ak-parts" aria-busy={loading}>
    {titlebar}
    <div className="mods-list">
      {!model.parts.length && <div role="status" className="empty-state">{loading ? t("common.status.loading") : empty}</div>}
      {model.sections.map(section => <React.Fragment key={section.id}>
        <h3 className="ak-content-heading">{section.title} <small>{label("sectionCount", { modded: section.modded, count: section.parts.length })}</small></h3>
        <div className="ak-part-gallery">
          {section.parts.map(part => {
            const lead = part.effective;
            return <button type="button" key={part.key} data-ak-tile={part.key} onClick={() => onOpen(part.key)}
              className={`ak-part-tile${lead ? " is-lit" : ""}${part.conflict ? " is-conflict" : ""}`} title={part.owner + " · " + part.title}>
              <PartThumb source={lead ? { kind: "mod", ...lead.owner } : scope.original(part)} part={part.key} kind={part.kind} prefer={scope.prefer?.(part)} />
              <span className="ak-story-label">
                <strong>{part.title}</strong>
                <span className={lead ? "is-enabled" : ""}>{partSummary(part)}</span>
              </span>
              {part.conflict && <span className="subject-stacked"><Icon name="alert" size={14} />{label("conflict")}</span>}
            </button>;
          })}
        </div>
      </React.Fragment>)}
    </div>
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

function comparisonText(diff) {
  if (!diff.different) return label("identicalPart");
  const text = [label("changedFiles", { changed: diff.different, total: diff.files })];
  if (diff.samePlate) text.push(label("samePlate"));
  if (diff.sizes) text.push(diff.sizes.map(size => size.join("×")).join(" → "));
  if (diff.changed) text.push(label("changedPixels", { count: diff.changed.toLocaleString(), peak: diff.peak, local: diff.peakTileMean }));
  if (diff.at) text.push(label("localEdit", { x: diff.at[0], y: diff.at[1] }));
  if (diff.noise) text.push(label("scattered"));
  return text.join(" · ");
}

export function PartCard({ part, version, scope, filter, busy, onUse, onOpenMod, retained, compact, compare, comparison }) {
  const used = version ? version.enabled : !part.active.length;
  const contested = used && part.active.length > 1;
  const title = version ? modTitle(version.mod) : label("gameVersion");
  const source = version ? { kind: "mod", ...version.owner } : scope.original(part);
  return <section className={`ak-part-card${used ? " is-used" : ""}`} data-ak-version={version ? version.id : ""}>
    <div className="ak-part-card-head">
      {compact && version ? <button className="amr-open-version" onClick={() => onOpenMod(version.mod, part)}>
        <strong title={title}>{title}</strong><Icon name="chevron-right" size={15} />
      </button> : <strong title={title}>{title}</strong>}
      {used && (!contested || version === part.effective) && <span className="ak-part-tag is-used">{label(contested ? "effective" : "inUse")}</span>}
      {used && contested && version !== part.effective && <span className="ak-part-tag is-conflict">{label("overridden")}</span>}
      {version?.conflict && !contested && <span className="ak-part-tag is-conflict">{label("conflict")}</span>}
      <span className="ak-part-card-actions">
        {version && !compact && <button type="button" className="link-btn" onClick={() => onOpenMod(version.mod, part)}>{label("openMod")}</button>}
        {version && compare && <button type="button" className="link-btn" disabled={comparison?.pending}
          onClick={() => compare(version)}>{label(comparison?.base === version.id ? "stopCompare" : "compare")}</button>}
        {(!used || contested) && <button type="button" className="btn btn-sm btn-primary" disabled={busy}
          data-ak-use={version ? version.id : ""} onClick={() => onUse(version ? version.id : null)}>
          {label(contested ? "onlyThis" : "use")}
        </button>}
      </span>
    </div>
    {version && comparison?.base === version.id && <p className="ak-part-hint" role="status">{label(comparison.pending ? "comparing" : "reference")}</p>}
    {version && comparison?.results?.has(version.id) && <p className="ak-part-hint" title={comparison.results.get(version.id).texture}>
      {comparisonText(comparison.results.get(version.id))}
    </p>}
    <PartPreview source={source} filter={filter} retained={retained} listing={!version ? scope.listing : undefined}
      title={part.owner + " · " + part.title + " · " + title} />
  </section>;
}

function PartDetail({ part, scope, busy, error, width, onUse, onOpenMod }) {
  const pane = React.useRef(null);
  const retained = React.useMemo(() => new Map(), []);
  const ids = part.versions.map(version => version.id).sort().join("\n");
  const [comparison, setComparison] = React.useState(null);
  const ticket = React.useRef(0);
  React.useEffect(() => {
    setComparison(null);
    return () => { ticket.current++; };
  }, [part.key, ids]);
  async function compare(version) {
    const id = ++ticket.current;
    if (comparison?.base === version.id) { setComparison(null); return; }
    const others = part.versions.filter(v => v.id !== version.id);
    setComparison({ base: version.id, pending: true });
    try {
      const response = await window.api.arknightsCompareParts({ key: part.key, versions: [version, ...others].map(v => v.owner) });
      if (!response.success) throw Error(response.error);
      if (id === ticket.current) setComparison({ base: version.id, results: new Map(others.map((v, i) => [v.id, response.results[i]])) });
    } catch (e) {
      if (id === ticket.current) setComparison({ error: e.message });
    }
  }
  const cards = React.useMemo(() => partCards(part), [part.key, ids]);
  const filter = React.useMemo(() => scope.preview(part), [scope, part.key]);
  React.useLayoutEffect(() => { if (pane.current) pane.current.scrollTop = 0; }, [part.key]);
  return <aside className="mod-detail-panel ak-work-detail ak-part-detail" id="mod-detail-panel" style={{ "--mod-detail-width": width + "px" }}>
    <div className="mod-detail-card" ref={pane}>
      <header className="mod-detail-header">
        <div className="mod-detail-heading">
          <span className="mod-detail-name" title={part.owner + " · " + part.title}>{part.owner} · {part.title}</span>
        </div>
        <span className="mod-view-count">{label("versions", { count: part.versions.length + 1 })}</span>
      </header>
      {part.conflict && <p className="ak-part-hint is-conflict" role="alert"><Icon name="alert" size={14} />{label("conflictHint", { count: part.active.length })}</p>}
      {!part.versions.length && <p className="ak-part-hint">{label("noneHint")}</p>}
      {error && <p className="ak-part-hint is-conflict" role="alert">{error}</p>}
      {comparison?.error && <p className="ak-part-hint" role="alert">{comparison.error}</p>}
      {cards.map(id => {
        const version = id === null ? null : part.versions.find(item => item.id === id);
        if (id !== null && !version) return null;
        return <PartCard key={id ?? ""} retained={retained} part={part} version={version} scope={scope} filter={filter} busy={busy} onUse={onUse} onOpenMod={onOpenMod}
          compare={part.versions.length > 1 ? compare : null} comparison={comparison} />;
      })}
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
// is read (`original`), what of a source belongs to the part (`preview`) and
// which of its pictures a row should show (`prefer`).
function PartsWorkspace({ model, scope, resetKey, focus = "", titlebar, gallery, loading, note, empty, storyIndex, onChanged, onOpenMod, notify }) {
  const impact = useStoryImpact(storyIndex);
  const [selected, setSelected] = React.useState(focus);
  const [filter, setFilter] = React.useState("all");
  const [query, setQuery] = React.useState("");
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState("");
  const [pending, setPending] = React.useState(null);
  React.useEffect(() => { setSelected(focus); setFilter("all"); setQuery(""); setError(""); }, [resetKey, focus]);
  const needle = normalizeSearchValue(query);
  const found = part => !needle || [part.title, part.key, ...part.versions.map(version => modTitle(version.mod))].some(value => normalizeSearchValue(value).includes(needle));
  const shown = part => found(part) && (filter === "all" || (filter === "modded" ? part.versions.length > 0 : part.conflict));
  const visible = model.parts.filter(shown);
  const current = visible.find(part => part.key === selected) || visible.find(part => part.conflict) ||
    visible.find(part => part.active.length) || visible.find(part => part.versions.length) || visible[0];
  const counts = { all: model.parts.length, modded: model.parts.filter(part => part.versions.length).length, conflict: model.conflicts };

  async function use(part, chosen, confirmedConflictIds) {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      // The same question as every other switch of a story resource, once.
      if (!confirmedConflictIds && !(await impact.confirm(partChanges(part, chosen)))) return;
      const result = await window.api.arknightsUsePart({ ...partRequest(part, chosen), confirmedConflictIds });
      if (!result?.success && result?.conflicts?.length) {
        setPending({ part, chosen, conflicts: result.conflicts });
        return;
      }
      setPending(null);
      if (!result?.success) throw Error(result?.error || t("mods.errors.read"));
      await onChanged?.();
      if (result.reloadError) notify?.({ type: "error", message: t("arknights.reloadToggleFailed", { error: result.reloadError }) });
    } catch (failure) {
      setPending(null);
      setError(failure.message);
      // What the page showed was stale. Show what is there now.
      await onChanged?.();
    } finally { setBusy(false); }
  }

  return <>
    {impact.dialog}
    {pending && !busy && <BundleQuestion title={t("arknights.library.conflict", { count: pending.conflicts.length })}
      items={[...new Set(pending.conflicts.flatMap(conflict => conflict.mods))]} action={t("common.actions.confirm")}
      onAnswer={ok => ok ? use(pending.part, pending.chosen, pending.conflicts.map(conflict => conflict.id)) : setPending(null)} />}
    <section className="mod-list-panel mod-library-panel ak-parts" aria-busy={busy || loading}>
      {titlebar}
      <div className="ak-work-toolbar ak-parts-toolbar">
        <div className="ak-content-tabs" role="group" aria-label={label("filter")}>
          {FILTERS.filter(id => id !== "conflict" || counts.conflict || filter === id).map(id =>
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
      {model.conflicts > 0 && filter !== "conflict" && <div className="ak-parts-notice" role="alert">
        <Icon name="alert" size={14} />
        <span>{label("conflictNotice", { count: model.conflicts })}</span>
        <button type="button" className="btn btn-sm" onClick={() => setFilter("conflict")}>{label("review")}</button>
      </div>}
      <div className="mods-list">
        {!visible.length && !model.whole.length && <div role="status" className="empty-state">
          {loading ? t("common.status.loading") : filter === "all" && !needle ? empty : t("characters.search.noMatches")}
        </div>}
        {model.sections.map(section => {
          const rows = section.parts.filter(shown);
          if (!rows.length) return null;
          return <React.Fragment key={section.id}>
            <h3 className="ak-content-heading">{section.title} <small>{label("sectionCount", { modded: section.modded, count: section.parts.length })}</small></h3>
            {rows.map(part => <PartRow key={part.key} part={part} scope={scope} selected={part === current}
              onSelect={() => { setSelected(part.key); setError(""); }} />)}
          </React.Fragment>;
        })}
        {filter !== "conflict" && model.whole.length > 0 && <>
          <h3 className="ak-content-heading" title={label("wholeHint")}>{label("wholeMods")} <small>{model.whole.length}</small></h3>
          {model.whole.map(mod => <div key={(mod.characterName || "") + "/" + (mod.name || mod.modName)} className={`mod-row ak-work-row ak-part-row${mod.enabled ? " is-lit" : ""}`}>
            <button type="button" className="ak-work-choose" data-ak-whole={mod.name || mod.modName} onClick={() => onOpenMod(mod)} title={label("wholeHint")}>
              <span className="ak-library-cover ak-part-thumb">
                {mod.previewUrl ? <img alt="" src={mod.previewUrl} decoding="async" /> : <Icon name="layers" size={22} />}
              </span>
              <span className="ak-story-label">
                <strong>{modTitle(mod)}</strong>
                <span className={mod.enabled ? "is-enabled" : ""}>{t(mod.enabled ? "common.status.enabled" : "common.status.disabled")}</span>
              </span>
              <Icon name="chevron-right" size={14} />
            </button>
          </div>)}
        </>}
      </div>
    </section>
    {current && <>
      <Splitter gallery={gallery} />
      <PartDetail key={current.key} part={current} scope={scope} busy={busy} error={error} width={gallery.visibleDetailWidth}
        onUse={chosen => use(current, chosen)} onOpenMod={onOpenMod} />
    </>}
  </>;
}

// The operator by part: everything the game has for the operator, outfit by outfit.
export default function ArknightsParts({ characterName, mods, sections, titlebar, gallery, onChanged, onOpenMod, notify }) {
  const source = React.useMemo(() => ({ kind: "game", characterName, partsOnly: true }), [characterName]);
  const game = usePreview(source);
  const model = React.useMemo(() => operatorParts({ index: game.index, mods, sections, characterName }), [game.index, mods, sections, characterName]);
  const scope = React.useMemo(() => ({ original: () => source, listing: { index: game.index, error: game.error },
    preview: part => ({ partKey: part.key }) }), [source, game.index, game.error]);
  return <PartsWorkspace model={model} scope={scope} resetKey={characterName} titlebar={titlebar} gallery={gallery}
    loading={!game.index && !game.error} note={game.error} empty={label("empty")}
    onChanged={onChanged} onOpenMod={onOpenMod} notify={notify} />;
}

// A story by part: its picture albums, backgrounds and portraits, each read from the game's own
// bundle when no Mod holds it. A picture album opens on this story's pictures, with the whole
// album one tab away. `mode` "game" shows the story as the game has it now.
export function ArknightsStoryParts({ view, titlebar, gallery, mode, focus, onFocus }) {
  const { story, storyIndex, conflicts } = view;
  const operators = React.useMemo(() => new Map(Object.entries(storyIndex?.operators || {})), [storyIndex?.operators]);
  const model = React.useMemo(() => storyParts({ story, index: storyIndex, conflicts, operators }), [story, storyIndex, conflicts, operators]);
  const scope = React.useMemo(() => ({
    original: part => ({ kind: "bundle", bundle: part.key }),
    preview: part => {
      const album = storyIndex?.albums?.[part.key] && story.id !== "unassigned";
      return { includeItem: previewFilter([part.key], story.id, storyIndex?.albums), fullAlbum: album ? previewFilter([part.key]) : null };
    },
    prefer: part => storyPicture(storyIndex, story, part),
  }), [story.id, storyIndex]);
  if (mode === "game") return <PartsGallery model={model} scope={scope} titlebar={titlebar} loading={!storyIndex?.ready} empty={label("storyEmpty")} onOpen={onFocus} />;
  return <PartsWorkspace model={model} scope={scope} resetKey={story.id} focus={focus} titlebar={titlebar} gallery={gallery}
    loading={!storyIndex?.ready} empty={label("storyEmpty")} storyIndex={storyIndex}
    onChanged={() => view.refresh()} onOpenMod={(mod, part) => view.open(mod, part?.key || mod.subjects?.[0]?.key)} />;
}

// A kind the game can list in full, by part: every object of it the game has, each with its Mods
// beside the game's own.
export function ArknightsBundleParts({ view, id, only, titlebar, gallery, mode, focus, onFocus }) {
  const { audio, sections, sectionOf } = LISTED[id];
  const listing = React.useMemo(() => only ? [only] : [], [only]);
  const title = t("arknights.categories.groups." + (id === "other" ? view.item?.section || "misc" : id));
  const mods = only ? view.resource?.mods || view.item?.mods : view.resource?.mods;
  const names = view.storyIndex?.names;
  const model = React.useMemo(() => bundleParts({ bundles: listing || [], mods, conflicts: view.conflicts, kind: id, title, sections, sectionOf, names }),
    [listing, mods, view.conflicts, id, title, names]);
  const scope = React.useMemo(() => ({ original: part => ({ kind: "bundle", bundle: part.key }), preview: part => ({ partKey: part.key }), audio }), [audio]);
  if (mode === "game" && !audio) return <PartsGallery model={model} scope={scope} titlebar={titlebar} loading={!listing} empty={label("categoryEmpty")} onOpen={onFocus} />;
  return <PartsWorkspace model={model} scope={scope} resetKey={only || id} focus={focus} titlebar={titlebar} gallery={gallery}
    loading={!listing} note={listing && !listing.length ? title : ""} empty={label("categoryEmpty")} storyIndex={view.storyIndex}
    onChanged={() => view.refresh()} onOpenMod={(mod, part) => view.open(mod, part?.key || mod.subjects?.[0]?.key)} />;
}
