import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { Icon } from "../../../components/Icon.jsx";
import { ArknightsBundles, bundleSummary } from "../../arknights/ArknightsBundles.jsx";
import { readOperatorView, saveOperatorView } from "../../arknights/ArknightsResourceEntries.jsx";
import { LISTED } from "../../arknights/listed.js";
import { ArknightsStoryContext, ArknightsStoryRelations } from "../../arknights/ArknightsStoryRelations.jsx";
import { DEFAULT_DETAIL_WIDTH, useModGallery } from "../../mods/hooks/useModGallery.js";
import { listedKindOf, useSubjectFilter } from "../hooks/useArknightsCategories.js";
import { itemKey } from "../model/arknightsItems.js";
import { previewFilter } from "../model/arknightsResources.js";
import { ArknightsFilters, SubjectCover } from "./ArknightsCategories.jsx";

const InlinePreview = React.lazy(() => import("../../arknights/ArknightsModPreview.jsx").then(module => ({ default: module.ArknightsInlinePreview })));
const StoryParts = React.lazy(() => import("../../arknights/ArknightsParts.jsx").then(module => ({ default: module.ArknightsStoryParts })));
const BundleParts = React.lazy(() => import("../../arknights/ArknightsParts.jsx").then(module => ({ default: module.ArknightsBundleParts })));
const sectionTitle = id => t("arknights.stories." + id);
const rowKey = card => card.group + "/" + card.id;
const noCharacters = [];

function Switches({ card, view, compact = false, previewKey, onPreview }) {
  const { characterName, modName, bundles } = card.mod;
  const whole = !card.bundles.length;
  if (whole && (!compact || bundles.length || card.mod.subjectCount !== card.resources.length)) return null;
  if (whole && card.mod.packageMode !== "whole") return <button type="button" role="switch" className="toggle-switch-refined"
    disabled aria-checked={false} aria-label={card.title} title={t(card.mod.packageMode === "convert" ? "arknights.library.convert" : "arknights.library.previewOnly")} />;
  return <ArknightsBundles compact={compact} storyIndex={view.storyIndex} label={card.title} previewKey={previewKey} onPreview={onPreview}
    packageEnabled={whole ? card.mod.enabled : undefined}
    characterName={characterName} modName={modName} bundles={card.bundles} total={bundles.length}
    onChanged={() => view.refresh(characterName)} />;
}

function ModRow({ view, card, selected, onSelect }) {
  const summary = card.bundles.length > 1 ? bundleSummary(card.bundles) : view.story ? card.resources[0].name :
    t(card.state === "disabled" ? "common.status.disabled" : "common.status.enabled");
  return <div className={`mod-row ak-work-row${selected ? " selected" : ""}${card.active ? " is-lit" : ""}`}>
    <Switches card={card} view={view} compact />
    <button type="button" className="ak-work-choose" data-subject-mod={card.mod.modName}
      aria-current={selected || undefined} onClick={onSelect} title={card.title}>
      <span className="ak-story-label">
        <strong>{card.title}{card.subtitle && " · " + card.subtitle}</strong>
        <span>{[summary, card.variant, card.origin, card.mod.packageMode === "convert" && t("arknights.library.previewOnly")].filter(Boolean).join(" · ")}</span>
      </span>
      {card.overlap && <span className="subject-stacked" title={t("arknights.categories.stacked")}><Icon name="alert" size={14} /></span>}
      <SubjectCover card={card} storyId={view.storyId} />
    </button>
  </div>;
}

function ResourcePanel({ view, card, width }) {
  const { characterName, modName, subjects } = card.mod;
  const source = { kind: "mod", characterName, modName };
  const pane = React.useRef(null);
  const paths = React.useMemo(() => new Set(card.resources.map(resource => resource.key)), [card.resources]);
  const parts = card.bundles;
  const browse = view.story && parts.length > 1;
  const position = Math.max(0, parts.findIndex(unit => unit.key === view.previewKey));
  const part = browse && parts[position];
  const visible = part && (part.bundle || part.key);
  const resource = card.resources.find(entry => entry.key === (visible || card.key));
  const related = resource?.mods.filter(mod => mod !== card.mod) || [];
  const index = view.storyIndex;
  const keys = React.useMemo(() => visible ? [visible] : [...paths], [visible, paths]);
  const album = card.group === "pictures" && keys.length === 1 && index.albums?.[keys[0]] && view.storyId !== "unassigned";
  const includeItem = React.useMemo(() => previewFilter(keys, view.storyId, index.albums), [keys, view.storyId, index.albums]);
  const fullAlbum = React.useMemo(() => album ? previewFilter(keys) : null, [album, keys]);
  const choose = key => {
    view.choose(rowKey(card), key);
    pane.current.scrollTop = 0;
  };
  const scope = { ...card.mod, subjects: subjects.filter(item => paths.has(item.key)) };
  const linked = { ...index, mods: [scope] };
  const fallback = <div className="ak-work-fallback">{view.story ?
    <p className="ak-preview-empty">{t("arknights.preview.empty")}</p> : <SubjectCover card={card} />}</div>;
  return <aside className="mod-detail-panel ak-work-detail" id="mod-detail-panel" style={{ "--mod-detail-width": width + "px" }}>
    <div className="mod-detail-card" ref={pane}>
      <header className="mod-detail-header">
        <div className="mod-detail-heading"><span className="mod-detail-name" title={card.title}>{card.title}{card.subtitle && " · " + card.subtitle}{card.variant && " · " + card.variant}</span></div>
        <button type="button" className="btn btn-sm" data-open-package="" onClick={() => view.open(card.mod, visible || card.key)}>
          {sectionTitle("openMod")} <Icon name="chevron-right" size={13} />
        </button>
      </header>
      {part && <div className="ak-work-pager">
        <button type="button" className="icon-btn" aria-label={sectionTitle("previous")}
          onClick={() => choose(parts[(position + parts.length - 1) % parts.length].key)}><Icon name="chevron-left" size={16} /></button>
        <span title={part.name}>{part.name}</span><small>{position + 1} / {parts.length}</small>
        <button type="button" className="icon-btn" aria-label={sectionTitle("next")}
          onClick={() => choose(parts[(position + 1) % parts.length].key)}><Icon name="chevron-right" size={16} /></button>
        <div className="ak-work-current"><Switches card={{ ...card, bundles: [part] }} view={view} compact /></div>
      </div>}
      <React.Suspense fallback={<div className="ak-inline-preview-placeholder" />}>
        <InlinePreview key={JSON.stringify([view.storyId, visible])} source={source} title={t("arknights.preview.title", { name: card.title })}
          includeItem={includeItem} fullAlbum={fullAlbum} cover={fallback} />
      </React.Suspense>
      <section className="ak-work-controls">
        <div className="mod-detail-section-head">
          <strong>{t("arknights.library.selection")}</strong>
          {card.bundles.length > 1 && <span>{bundleSummary(card.bundles)}</span>}
        </div>
        {card.bundles.length === 1 ? <div className="ak-bundle-row">
          <span title={card.key}>{card.bundles[0].name}</span><Switches card={card} view={view} compact />
        </div> : card.bundles.length ? <Switches card={card} view={view} previewKey={part?.key} onPreview={browse ? choose : undefined} /> :
          card.mod.packageMode === "whole" && card.mod.subjectCount === card.resources.length ?
            <div className="ak-bundle-row"><span>{t("arknights.library.wholeMod")}</span><Switches card={card} view={view} compact /></div> :
            <p className="ak-preview-note">{t(card.mod.packageMode === "convert" ? "arknights.library.convert" : "arknights.categories.managePackage")}</p>}
        {resource?.path && <details className="ak-related" key={resource.key}>
          <summary>{related.length ? t("arknights.library.related", { count: related.length }) : t("arknights.library.source")}</summary>
          <code>{resource.path}</code>
          {related.map(mod => <button type="button" className="link-btn" key={mod.characterName + "/" + mod.modName}
            onClick={() => view.open(mod, resource.key)}>{mod.displayName || mod.importDisplayName || mod.modName}</button>)}
        </details>}
      </section>
      <ArknightsStoryContext.Provider value={linked}>
        <ArknightsStoryRelations characterName={characterName} mod={{ name: modName }} />
      </ArknightsStoryContext.Provider>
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

export default function ArknightsResourceView({ categories, characters = noCharacters }) {
  const view = useSubjectFilter(categories, characters, categories.query);
  const gallery = useModGallery({});
  const list = React.useRef(null);
  // A story opens by part, like an operator, and the choice between the two is the same one.
  const [chosen, setMode] = React.useState(readOperatorView);
  const [focus, setFocus] = React.useState("");
  // One thing of the game (a name card, a theme, a piece of music) has a page of its own.
  const only = itemKey(view.resourceId);
  // The kinds that list every object the game has by part, whether or not a Mod holds it.
  const listed = only ? listedKindOf(only, view.category) : !view.story && LISTED[view.resourceId] ? view.resourceId : "";
  // A story or a thing no Mod touches has nothing to list by Mod: it shows what the game has for it.
  const bare = view.story ? !view.story.mods.length : only ? !view.item?.mods?.length : false;
  const audio = LISTED[listed]?.audio;
  const views = !view.story && !listed ? ["whole"] : bare ? (audio ? ["parts"] : ["parts", "game"]) : audio ? ["parts", "whole"] : ["parts", "whole", "game"];
  const mode = views.includes(chosen) ? chosen : views[0];
  const byPart = mode !== "whole";
  const title = view.story?.title || view.item?.title || view.resource?.title || (listed ? t("arknights.categories.groups." + listed) : t("arknights.categories." + view.category));
  const current = view.cards.find(card => rowKey(card) === view.selected) || view.cards[0];
  const groups = view.story ? view.sections : [[view.category]];
  React.useLayoutEffect(() => {
    if (view.loading || !list.current) return;
    return view.trackGridScroll(list.current, true, false, () => {});
  }, [view.trackGridScroll, view.loading, byPart]);
  const titlebar = <div className="mod-view-titlebar">
    <h1 className="mod-view-title" title={title}>{title}</h1>
    {view.storyIndex?.names?.members?.[only]?.length > 1 &&
      <span className="mod-view-count" title={view.storyIndex.names.members[only].join("、")}>{t("arknights.categories.sharedMembers")}</span>}
    <span className="mod-view-count">{t("arknights.categories.summary", { mods: view.modCount, subjects: only ? 1 : view.subjects.length })}</span>
    {views.length > 1 && <div className="mod-view-titlebar-actions">
      <div className="segmented ak-view-switch" role="group" aria-label={t("arknights.views.label")}>
        {views.map(id => <button type="button" key={id} data-ak-view={id} aria-pressed={mode === id}
          title={t("arknights.views.hints." + (id === "whole" ? "whole" : id === "game" ? "listedGame" : listed ? "listedParts" : "storyParts"))}
          onClick={() => { saveOperatorView(id); setMode(id); setFocus(""); }}>{t("arknights.views." + id)}</button>)}
      </div>
    </div>}
  </div>;
  // A tile of what the game shows opens its part among the versions, without changing the remembered view.
  const openPart = key => { setFocus(key); setMode("parts"); };
  if (byPart) return <div className={`mod-view-container ak-workspace${gallery.isResizingGallery ? " resizing-gallery" : ""}`}
    ref={gallery.galleryContainerRef} data-library={view.category}>
    <React.Suspense fallback={<section className="mod-library-panel">{titlebar}</section>}>
      {listed ? <BundleParts view={view} id={listed} only={only} titlebar={titlebar} gallery={gallery} mode={mode} focus={focus || only} onFocus={openPart} /> :
        <StoryParts view={view} titlebar={titlebar} gallery={gallery} mode={mode} focus={focus} onFocus={openPart} />}
    </React.Suspense>
  </div>;
  return <div className={`mod-view-container ak-workspace${gallery.isResizingGallery ? " resizing-gallery" : ""}`}
    ref={gallery.galleryContainerRef} data-library={view.category}>
    <section className="mod-library-panel">
      {titlebar}
      {view.story && (view.sections.length > 1 || view.section !== "all") && <div className="ak-content-tabs ak-work-types">
        {[["all", view.story.mods.length], ...view.sections].map(([id, count]) =>
          <button key={id} type="button" className="chip sort-option" aria-pressed={view.section === id}
            onClick={() => view.filter({ section: id })}>
            {id === "all" ? t("arknights.categories.all") : sectionTitle(id)} <span>{count}</span>
          </button>)}
      </div>}
      <div className="ak-work-toolbar">
        <div className="search-field">
          <Icon name="search" size={14} />
          <input type="search" className="mod-search-input" aria-label={t("arknights.categories.search")} placeholder={t("arknights.categories.search")}
            value={view.query} onChange={event => view.search(event.target.value)} />
        </div>
        <ArknightsFilters view={view} statusOnly />
      </div>
      <div className="mods-list" ref={list}>
        {!current && <div role="status" className="empty-state">{view.error || (view.loading ? t("common.status.loading") :
          view.missingStory ? sectionTitle("missing") : t("characters.search.noMatches"))}</div>}
        {groups.map(([id]) => {
          const cards = view.cards.filter(card => card.group === id);
          if (!cards.length) return null;
          return <React.Fragment key={id}>
            {view.story && view.section === "all" && <h3 className="ak-content-heading">{sectionTitle(id)} <small>{cards.length}</small></h3>}
            {cards.map(card => <ModRow key={rowKey(card)} view={view} card={card} selected={card === current}
              onSelect={() => { if (current !== card) view.choose(rowKey(card)); }} />)}
          </React.Fragment>;
        })}
      </div>
    </section>
    {current && <>
      <Splitter gallery={gallery} />
      <ResourcePanel key={rowKey(current)} view={view} card={current} width={gallery.visibleDetailWidth} />
    </>}
  </div>;
}
