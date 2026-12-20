import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Icon } from "../../components/Icon.jsx";
import { previewFilter } from "../characters/model/arknightsResources.js";
import { DEFAULT_DETAIL_WIDTH } from "../mods/hooks/useModGallery.js";
import { ArknightsInlinePreview, usePreview } from "./ArknightsModPreview.jsx";
import { BundleQuestion, useStoryImpact } from "./ArknightsStoryRelations.jsx";
import { bundleParts, modTitle, operatorParts, partCards, partChanges, partRequest, partSummary, storyParts, storyPicture } from "./parts.js";
import { partStill } from "./preview/partStill.js";

const label = (id, values) => t("arknights.parts." + id, values);
const ICONS = { illustration: "image", dynamic: "sparkles", battle: "user", base: "user", story: "message", cg: "image", background: "image", namecards: "image", other: "layers" };
const FILTERS = ["all", "modded", "conflict"];

// One observer mounts what scrolls into view: a row's picture, a card's player.
let observer;
const watched = new Map();
function useVisible() {
  const ref = React.useRef(null);
  const [visible, setVisible] = React.useState(false);
  React.useEffect(() => {
    const node = ref.current;
    observer ||= new IntersectionObserver(entries => {
      for (const entry of entries) watched.get(entry.target)?.(entry.isIntersecting);
    }, { rootMargin: "200px 0px" });
    watched.set(node, setVisible);
    observer.observe(node);
    return () => { observer.unobserve(node); watched.delete(node); };
  }, []);
  return [ref, visible];
}

// The part as it looks now: in the Mod that holds it, else in the game.
function PartThumb({ source, part, kind, prefer }) {
  const [ref, visible] = useVisible();
  const [url, setUrl] = React.useState(null);
  const key = JSON.stringify(source) + part + (prefer?.id || "");
  React.useEffect(() => {
    if (!visible) return;
    let current = true;
    partStill(source, part, prefer).then(value => { if (current) setUrl(value); }).catch(() => { if (current) setUrl(null); });
    return () => { current = false; };
  }, [visible, key]);
  return <span ref={ref} className={`ak-library-cover ak-part-thumb is-${kind}`}>
    {url ? <img alt="" src={url} decoding="async" onError={() => setUrl(null)} /> : <Icon name={ICONS[kind] || "layers"} size={22} />}
  </span>;
}

function PartRow({ part, scope, selected, onSelect }) {
  const lead = part.effective;
  const source = lead ? { kind: "mod", ...lead.owner } : scope.original(part);
  return <div className={`mod-row ak-work-row ak-part-row${selected ? " selected" : ""}${lead ? " is-lit" : ""}${part.conflict ? " is-conflict" : ""}`}>
    <button type="button" className="ak-work-choose" data-ak-part={part.key} aria-current={selected || undefined} onClick={onSelect}
      title={part.owner + " · " + part.title}>
      <PartThumb source={source} part={part.key} kind={part.kind} prefer={scope.prefer?.(part)} />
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

// A player is costly. It runs while its card is on screen and makes room for
// the next when the card scrolls away.
function PartPreview({ source, title, filter }) {
  const [ref, visible] = useVisible();
  const empty = <p className="ak-preview-empty">{label(source.kind === "mod" ? "nothing" : "unreadable")}</p>;
  return <div ref={ref} className="ak-part-preview">
    {visible && <ArknightsInlinePreview source={source} title={title} cover={empty} {...filter} />}
  </div>;
}

function PartCard({ part, version, scope, filter, busy, onUse, onOpenMod }) {
  const used = version ? version.enabled : !part.active.length;
  const contested = used && part.active.length > 1;
  const title = version ? modTitle(version.mod) : label("gameVersion");
  const source = version ? { kind: "mod", ...version.owner } : scope.original(part);
  return <section className={`ak-part-card${used ? " is-used" : ""}`} data-ak-version={version ? version.id : ""}>
    <div className="ak-part-card-head">
      <strong title={title}>{title}</strong>
      {used && (!contested || version === part.effective) && <span className="ak-part-tag is-used">{label(contested ? "effective" : "inUse")}</span>}
      {used && contested && version !== part.effective && <span className="ak-part-tag is-conflict">{label("overridden")}</span>}
      {version?.conflict && !contested && <span className="ak-part-tag is-conflict">{label("conflict")}</span>}
      <span className="ak-part-card-actions">
        {version && <button type="button" className="link-btn" onClick={() => onOpenMod(version.mod, part)}>{label("openMod")}</button>}
        {(!used || contested) && <button type="button" className="btn btn-sm btn-primary" disabled={busy}
          data-ak-use={version ? version.id : ""} onClick={() => onUse(version ? version.id : null)}>
          {label(contested ? "onlyThis" : "use")}
        </button>}
      </span>
    </div>
    <PartPreview source={source} filter={filter} title={part.owner + " · " + part.title + " · " + title} />
  </section>;
}

function PartDetail({ part, scope, busy, error, width, onUse, onOpenMod }) {
  const pane = React.useRef(null);
  const ids = part.versions.map(version => version.id).sort().join("\n");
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
      {cards.map(id => {
        const version = id === null ? null : part.versions.find(item => item.id === id);
        if (id !== null && !version) return null;
        return <PartCard key={id ?? ""} part={part} version={version} scope={scope} filter={filter} busy={busy} onUse={onUse} onOpenMod={onOpenMod} />;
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
function PartsWorkspace({ model, scope, resetKey, titlebar, gallery, loading, note, empty, storyIndex, onChanged, onOpenMod, notify }) {
  const impact = useStoryImpact(storyIndex);
  const [selected, setSelected] = React.useState("");
  const [filter, setFilter] = React.useState("all");
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState("");
  const [pending, setPending] = React.useState(null);
  React.useEffect(() => { setSelected(""); setFilter("all"); setError(""); }, [resetKey]);
  const shown = part => filter === "all" || (filter === "modded" ? part.versions.length > 0 : part.conflict);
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
        {note && <span className="ak-parts-note" role="status" title={note}>{label("noGame")}</span>}
      </div>
      {model.conflicts > 0 && filter !== "conflict" && <div className="ak-parts-notice" role="alert">
        <Icon name="alert" size={14} />
        <span>{label("conflictNotice", { count: model.conflicts })}</span>
        <button type="button" className="btn btn-sm" onClick={() => setFilter("conflict")}>{label("review")}</button>
      </div>}
      <div className="mods-list">
        {!visible.length && !model.whole.length && <div role="status" className="empty-state">
          {loading ? t("common.status.loading") : filter === "all" ? empty : t("characters.search.noMatches")}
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
  const source = React.useMemo(() => ({ kind: "game", characterName }), [characterName]);
  const game = usePreview(source);
  const model = React.useMemo(() => operatorParts({ index: game.index, mods, sections, characterName }), [game.index, mods, sections, characterName]);
  const scope = React.useMemo(() => ({ original: () => source, preview: part => ({ partKey: part.key }) }), [source]);
  return <PartsWorkspace model={model} scope={scope} resetKey={characterName} titlebar={titlebar} gallery={gallery}
    loading={!game.index && !game.error} note={game.error} empty={label("empty")}
    onChanged={onChanged} onOpenMod={onOpenMod} notify={notify} />;
}

// A story by part: its picture albums, backgrounds and portraits, each read from the game's own
// bundle when no Mod holds it. A picture album opens on this story's pictures, with the whole
// album one tab away.
export function ArknightsStoryParts({ view, titlebar, gallery }) {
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
  return <PartsWorkspace model={model} scope={scope} resetKey={story.id} titlebar={titlebar} gallery={gallery}
    loading={!storyIndex?.ready} empty={label("storyEmpty")} storyIndex={storyIndex}
    onChanged={() => view.refresh()} onOpenMod={(mod, part) => view.open(mod, part?.key || mod.subjects?.[0]?.key)} />;
}

// The categories whose objects are one bundle each, with the folder the game keeps them in and
// which of that folder's files are such objects.
export const BUNDLE_CATEGORIES = {
  namecards: { prefix: "arts/ui/namecardskin/", match: /^arts\/ui\/namecardskin\/(?:\[uc\])?nc_[^/]+\.ab$/ },
};

// A category by part: every object of it the game has, each with its Mods beside the game's own.
export function ArknightsBundleParts({ view, id, titlebar, gallery }) {
  const { prefix, match } = BUNDLE_CATEGORIES[id];
  const [listing, setListing] = React.useState(null);
  React.useEffect(() => {
    let current = true;
    window.api.refreshCharacters({ arknightsSubjects: true, gameBundles: prefix })
      .then(result => { if (current) setListing(result?.success ? result.bundles.filter(key => match.test(key)) : []); })
      .catch(() => { if (current) setListing([]); });
    return () => { current = false; };
  }, [prefix]);
  const title = t("arknights.categories." + id);
  const mods = view.resource?.mods;
  const model = React.useMemo(() => bundleParts({ bundles: listing || [], mods, conflicts: view.conflicts, kind: id, title }), [listing, mods, view.conflicts, id, title]);
  const scope = React.useMemo(() => ({ original: part => ({ kind: "bundle", bundle: part.key }), preview: part => ({ partKey: part.key }) }), []);
  return <PartsWorkspace model={model} scope={scope} resetKey={id} titlebar={titlebar} gallery={gallery}
    loading={!listing} note={listing && !listing.length ? title : ""} empty={label("categoryEmpty")} storyIndex={view.storyIndex}
    onChanged={() => view.refresh()} onOpenMod={(mod, part) => view.open(mod, part?.key || mod.subjects?.[0]?.key)} />;
}
