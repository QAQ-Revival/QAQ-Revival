import React from "react";
import { t } from "../../../shared/i18n/index.mjs";
import { Icon } from "../../components/Icon.jsx";
import { DEFAULT_DETAIL_WIDTH } from "../mods/hooks/useModGallery.js";
import { ArknightsInlinePreview, usePreview } from "./ArknightsModPreview.jsx";
import { BundleQuestion, useStoryImpact } from "./ArknightsStoryRelations.jsx";
import { modTitle, operatorParts, partCards, partChanges, partRequest, partSummary } from "./parts.js";
import { partStill } from "./preview/partStill.js";

const label = (id, values) => t("arknights.parts." + id, values);
const ICONS = { illustration: "image", dynamic: "sparkles", battle: "user", base: "user", story: "message", cg: "image", other: "layers" };
const FILTERS = ["all", "modded", "conflict"];

// One observer mounts what scrolls into view: a row's picture, a card's player.
let observer;
const watched = new Map();
function useVisible(margin = "240px 0px") {
  const ref = React.useRef(null);
  const [visible, setVisible] = React.useState(false);
  React.useEffect(() => {
    const node = ref.current;
    observer ||= new IntersectionObserver(entries => {
      for (const entry of entries) watched.get(entry.target)?.(entry.isIntersecting);
    }, { rootMargin: margin });
    watched.set(node, setVisible);
    observer.observe(node);
    return () => { observer.unobserve(node); watched.delete(node); };
  }, []);
  return [ref, visible];
}

// The part as it looks now: in the Mod that holds it, else in the game.
function PartThumb({ source, part, kind }) {
  const [ref, visible] = useVisible();
  const [url, setUrl] = React.useState(null);
  const key = JSON.stringify(source) + part;
  React.useEffect(() => {
    if (!visible) return;
    let current = true;
    partStill(source, part).then(value => { if (current) setUrl(value); }).catch(() => { if (current) setUrl(null); });
    return () => { current = false; };
  }, [visible, key]);
  return <span ref={ref} className={`ak-library-cover ak-part-thumb is-${kind}`}>
    {url ? <img alt="" src={url} decoding="async" onError={() => setUrl(null)} /> : <Icon name={ICONS[kind] || "layers"} size={22} />}
  </span>;
}

function PartRow({ part, characterName, selected, onSelect }) {
  const lead = part.active[0];
  const source = lead ? { kind: "mod", ...lead.owner } : { kind: "game", characterName };
  return <div className={`mod-row ak-work-row ak-part-row${selected ? " selected" : ""}${lead ? " is-lit" : ""}${part.conflict ? " is-conflict" : ""}`}>
    <button type="button" className="ak-work-choose" data-ak-part={part.key} aria-current={selected || undefined} onClick={onSelect}
      title={part.owner + " · " + part.title}>
      <PartThumb source={source} part={part.key} kind={part.kind} />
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
function PartPreview({ source, part, title }) {
  const [ref, visible] = useVisible("120px 0px");
  const empty = <p className="ak-preview-empty">{label(source.kind === "game" ? "unreadable" : "nothing")}</p>;
  return <div ref={ref} className="ak-part-preview">
    {visible && <ArknightsInlinePreview source={source} title={title} partKey={part} cover={empty} />}
  </div>;
}

function PartCard({ part, version, characterName, busy, onUse, onOpenMod }) {
  const used = version ? version.enabled : !part.active.length;
  const contested = used && part.active.length > 1;
  const title = version ? modTitle(version.mod) : label("gameVersion");
  const source = version ? { kind: "mod", ...version.owner } : { kind: "game", characterName };
  return <section className={`ak-part-card${used ? " is-used" : ""}`} data-ak-version={version ? version.id : ""}>
    <div className="ak-part-card-head">
      <strong title={title}>{title}</strong>
      {used && <span className="ak-part-tag is-used">{label("inUse")}</span>}
      {version?.conflict && <span className="ak-part-tag is-conflict">{label("conflict")}</span>}
      <span className="ak-part-card-actions">
        {version && <button type="button" className="link-btn" onClick={() => onOpenMod(version.mod)}>{label("openMod")}</button>}
        {(!used || contested) && <button type="button" className="btn btn-sm btn-primary" disabled={busy}
          data-ak-use={version ? version.id : ""} onClick={() => onUse(version ? version.id : null)}>
          {label(contested ? "onlyThis" : "use")}
        </button>}
      </span>
    </div>
    <PartPreview source={source} part={part.key} title={part.owner + " · " + part.title + " · " + title} />
  </section>;
}

function PartDetail({ part, characterName, busy, error, width, onUse, onOpenMod }) {
  const pane = React.useRef(null);
  const ids = part.versions.map(version => version.id).sort().join("\n");
  const cards = React.useMemo(() => partCards(part), [part.key, ids]);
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
        return <PartCard key={id ?? ""} part={part} version={version} characterName={characterName} busy={busy} onUse={onUse} onOpenMod={onOpenMod} />;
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

// The operator by part: everything the game has for the operator, each part
// with the version in use. A part opens beside the list with every version in
// its own player, the one in use first, and one button gives the part to it.
export default function ArknightsParts({ characterName, mods, sections, titlebar, gallery, onChanged, onOpenMod, notify }) {
  const source = React.useMemo(() => ({ kind: "game", characterName }), [characterName]);
  const game = usePreview(source);
  const impact = useStoryImpact();
  const model = React.useMemo(() => operatorParts({ index: game.index, mods, sections, characterName }), [game.index, mods, sections, characterName]);
  const [selected, setSelected] = React.useState("");
  const [filter, setFilter] = React.useState("all");
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState("");
  const [pending, setPending] = React.useState(null);
  React.useEffect(() => { setSelected(""); setFilter("all"); setError(""); }, [characterName]);
  const shown = part => filter === "all" || (filter === "modded" ? part.versions.length > 0 : part.conflict);
  const visible = model.parts.filter(shown);
  const current = visible.find(part => part.key === selected) || visible.find(part => part.conflict) ||
    visible.find(part => part.active.length) || visible.find(part => part.versions.length) || visible[0];
  const counts = { all: model.parts.length, modded: model.parts.filter(part => part.versions.length).length, conflict: model.conflicts };
  const loading = !game.index && !game.error;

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
        {game.error && <span className="ak-parts-note" role="status" title={game.error}>{label("noGame")}</span>}
      </div>
      {model.conflicts > 0 && filter !== "conflict" && <div className="ak-parts-notice" role="alert">
        <Icon name="alert" size={14} />
        <span>{label("conflictNotice", { count: model.conflicts })}</span>
        <button type="button" className="btn btn-sm" onClick={() => setFilter("conflict")}>{label("review")}</button>
      </div>}
      <div className="mods-list">
        {!visible.length && !model.whole.length && <div role="status" className="empty-state">
          {loading ? t("common.status.loading") : filter === "all" ? label("empty") : t("characters.search.noMatches")}
        </div>}
        {model.sections.map(section => {
          const rows = section.parts.filter(shown);
          if (!rows.length) return null;
          return <React.Fragment key={section.id}>
            <h3 className="ak-content-heading">{section.title} <small>{label("sectionCount", { modded: section.modded, count: section.parts.length })}</small></h3>
            {rows.map(part => <PartRow key={part.key} part={part} characterName={characterName} selected={part === current}
              onSelect={() => { setSelected(part.key); setError(""); }} />)}
          </React.Fragment>;
        })}
        {filter !== "conflict" && model.whole.length > 0 && <>
          <h3 className="ak-content-heading" title={label("wholeHint")}>{label("wholeMods")} <small>{model.whole.length}</small></h3>
          {model.whole.map(mod => <div key={mod.name} className={`mod-row ak-work-row ak-part-row${mod.enabled ? " is-lit" : ""}`}>
            <button type="button" className="ak-work-choose" data-ak-whole={mod.name} onClick={() => onOpenMod(mod)} title={label("wholeHint")}>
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
      <PartDetail key={current.key} part={current} characterName={characterName} busy={busy} error={error} width={gallery.visibleDetailWidth}
        onUse={chosen => use(current, chosen)} onOpenMod={onOpenMod} />
    </>}
  </>;
}
