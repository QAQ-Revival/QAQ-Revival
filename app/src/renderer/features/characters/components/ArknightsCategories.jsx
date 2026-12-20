import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { Icon } from "../../../components/Icon.jsx";
import { categories } from "../model/arknightsCategories.js";
import { ArknightsBundles, bundleSummary } from "../../arknights/ArknightsBundles.jsx";
import { CategoryGrid } from "./CategoryGrid.jsx";

const categoryName = id => t(`arknights.categories.${id}`);
const storyName = id => t(`arknights.stories.${id}`);

export function ArknightsCategories({ view, rail = false }) {
  if (!view) return null;
  const available = categories.filter(id => id === "all" || id === "operators" || id === view.category ||
    view.mods?.some(mod => mod.subjects.some(subject => subject.category === id || id === "story" && subject.category === "cg")));
  if (rail) return (
    <select className="select character-rail-category" aria-label={t("arknights.categories.label")}
      value={view.category} onChange={event => view.select(event.target.value)}>
      {available.map(id => <option key={id} value={id}>{categoryName(id)}</option>)}
    </select>
  );
  return (
    <div className="segmented character-categories" role="group" aria-label={t("arknights.categories.label")}>
      {available.map(id => (
        <button key={id} type="button" data-arknights-category={id}
          aria-pressed={view.category === id} onClick={() => view.select(id)}>
          {categoryName(id)}
        </button>
      ))}
    </div>
  );
}

export function ArknightsFilters({ view }) {
  const label = view.category === "story" ? storyName : categoryName;
  return (
    <div className="ak-library-filters">
      {(view.sections.length > 1 || view.section !== "all") && (
        <select className="select" value={view.section} aria-label={categoryName("group")}
          onChange={event => view.filter({ section: event.target.value })}>
          <option value="all">{categoryName("allGroups")}</option>
          {view.sections.map(([id, count]) => <option value={id} key={id}>{label(id)} ({count})</option>)}
          {view.section !== "all" && !view.sections.some(([id]) => id === view.section) &&
            <option value={view.section}>{label(view.section)} (0)</option>}
        </select>
      )}
      <select className="select" value={view.status} aria-label={categoryName("state")}
        onChange={event => view.filter({ status: event.target.value })}>
        <option value="all">{categoryName("allStates")}</option>
        <option value="enabled">{t("common.status.enabled")}</option>
        <option value="partial">{t("arknights.library.partial")}</option>
        <option value="disabled">{t("common.status.disabled")}</option>
        <option value="overlap">{categoryName("overlap")}</option>
      </select>
    </div>
  );
}

// A single observer serves the grid and rail. Keep full-size data URLs out
// of the category index and release them as cards leave the viewport.
let observer;
const observed = new Map();
function SubjectCover({ card, rail }) {
  const ref = React.useRef(null);
  const [url, setUrl] = React.useState(null);
  React.useEffect(() => {
    const node = ref.current;
    observer ||= new IntersectionObserver(entries => {
      for (const entry of entries) observed.get(entry.target)?.(entry.isIntersecting);
    }, { rootMargin: "160px 0px" });
    let visible = false, revision = 0;
    const update = event => {
      const data = event.detail;
      if (data.characterName === card.mod.characterName && data.modName === card.mod.modName) {
        revision++;
        setUrl(data.previewUrl);
      }
    };
    observed.set(node, next => {
      if (visible === next) return;
      visible = next;
      const current = ++revision;
      if (!visible) {
        window.removeEventListener("arknights-cover-changed", update);
        setUrl(null);
        return;
      }
      window.addEventListener("arknights-cover-changed", update);
      window.api.refreshCharacters({ arknightsSubjects: true, cover: card.id }).then(result => {
        if (revision === current) setUrl(result.url || null);
      }).catch(() => {});
    });
    observer.observe(node);
    return () => {
      revision++;
      observer.unobserve(node);
      observed.delete(node);
      window.removeEventListener("arknights-cover-changed", update);
    };
  }, [card.id, card.mod.characterName, card.mod.modName]);
  return <span ref={ref} className={rail ? "character-rail-avatar" : "ak-library-cover"}>
    {url ? <img alt="" src={url} decoding="async" onError={() => setUrl(null)} /> :
      <Icon name={card.resources.length > 1 ? "layers" : "image"} size={rail ? 16 : 28} />}
  </span>;
}

function ResourceDetails({ card, view, close }) {
  const dialog = React.useRef(null);
  React.useEffect(() => {
    const node = dialog.current;
    node.showModal();
    return () => node.close();
  }, []);
  const open = (mod, key) => { close(); view.open(mod, key); };
  return (
    <dialog className="ak-library-dialog" ref={dialog} aria-label={card.title} onCancel={close}
      onClick={event => { if (event.target === event.currentTarget) close(); }}>
      <div className="ak-library-dialog-head">
        <div>
          <h2>{card.title}</h2>
          <span>{t("arknights.categories.resources", { count: card.resources.length })}</span>
        </div>
        <button className="icon-btn" type="button" onClick={close} aria-label={t("common.actions.close")}><Icon name="x" size={16} /></button>
      </div>
      {card.bundles.length > 0 && <ArknightsBundles characterName={card.mod.characterName} modName={card.mod.modName}
        storyIndex={view.storyIndex} bundles={card.bundles} total={card.mod.bundles.length} onChanged={() => view.refresh(card.mod.characterName)}>
        {bundle => {
          const resource = card.resources.find(entry => entry.key === (bundle.bundle || bundle.key));
          const others = resource.mods.filter(mod => mod !== card.mod);
          return <details className="ak-related">
            <summary>{others.length ? t("arknights.library.related", { count: others.length }) : t("arknights.library.source")}</summary>
            <code>{resource.path}</code>
            {others.map(mod => <button key={mod.characterName + "/" + mod.modName} type="button" className="link-btn" onClick={() => open(mod, resource.key)}>
              {mod.displayName || mod.importDisplayName || mod.modName}
            </button>)}
          </details>;
        }}
      </ArknightsBundles>}
      <div className="ak-library-resource-list">
        {card.resources.filter(resource => !card.bundles.some(b => (b.bundle || b.key) === resource.key)).map(resource => <section key={resource.key}>
          <header>
            <strong>{resource.name}</strong>
          </header>
          {resource.path && <code>{resource.path}</code>}
          {resource.mods.map(mod =>
            <button type="button" key={mod.characterName + "/" + mod.modName} onClick={() => open(mod, resource.key)}>
              <span className={mod.enabled ? "is-enabled" : ""} aria-label={t(mod.enabled ? "common.status.enabled" : "common.status.disabled")} />
              <span>{mod.displayName || mod.importDisplayName || mod.modName}</span><Icon name="chevron-right" size={14} />
            </button>)}
        </section>)}
      </div>
    </dialog>
  );
}

function StoryList({ view, rail }) {
  const sections = view.all ? [["story"]] : view.sections;
  return sections.map(([id]) => {
    const rows = view.all ? view.stories : view.stories.filter(group => group.kind === id);
    if (!rows.length) return null;
    return <section className="ak-library-section" key={id} data-kind={id}>
      <CategoryGrid className="ak-library-grid ak-story-grid" count={rows.length}
        title={view.all ? categoryName("story") : storyName(id)}
        onViewAll={view.all && !rail ? () => view.select("story") : null}>
        {limit => rows.slice(0, limit).map(group => {
          const status = t("arknights.categories.enabled", { active: group.enabled, total: group.mods.length });
          const props = { type: "button", "data-story": group.id, title: group.title + " · " + status,
            onClick: () => view.storyIndex.open(group.id) };
          const conflict = group.overlap && <span className="subject-stacked" title={categoryName("stacked")}><Icon name="alert" size={14} /></span>;
          if (rail) return <button key={group.id} {...props} className={`character-rail-item${group.enabled ? " is-lit" : ""}`}
            aria-current={view.storyId === group.id || undefined}>
            <SubjectCover card={group.cover} rail />
            <span className="character-rail-name">{group.title}</span>
            {conflict}
            <span className="character-rail-count">{group.enabled}/{group.mods.length}</span>
          </button>;
          return <button key={group.id} {...props} className="ak-story-card">
            <SubjectCover card={group.cover} />
            <span className="ak-story-label">
              <strong>{group.title}</strong>
              <span>{[
                group.cg > 0 && t("arknights.stories.cgCount", { count: group.cg }),
                group.portraits > 0 && t("arknights.stories.portraitCount", { count: group.portraits })
              ].filter(Boolean).join(" · ")}</span>
              <span className={group.enabled ? "is-enabled" : ""}>{status} {conflict}</span>
            </span>
          </button>;
        })}
      </CategoryGrid>
    </section>;
  });
}

function StoryDetail({ view }) {
  return view.sections.map(([type]) => {
    const cards = view.cards.filter(card => card.group === type);
    if (!cards.length) return null;
    return <section className="ak-library-section" key={type} data-kind={type}>
      <h2>{storyName(type)} <span>{cards.length}</span></h2>
      <div className="ak-story-mods">
        {cards.map(card => {
          const { characterName, modName } = card.mod;
          const parts = card.bundles;
          const key = type + "/" + card.id;
          const labels = parts.length === card.resources.length ? parts.map(part => part.name) : card.resources.map(resource => resource.name);
          const scope = parts.length > 1 ? bundleSummary(parts) : t("arknights.categories.resources", { count: labels.length });
          const switches = parts.length > 0 && <ArknightsBundles storyIndex={view.storyIndex} characterName={characterName}
            modName={modName} bundles={parts} total={card.mod.bundles.length} compact={parts.length === 1}
            onChanged={() => view.refresh(characterName)} />;
          return <article key={card.id} className="ak-story-mod" data-subject={card.key}>
            <div className="ak-story-row">
              <button type="button" data-character={characterName} data-subject-mod={modName} onClick={() => view.open(card.mod, card.key)}
                aria-current={view.selected === card.id || undefined}
                title={card.title + " · " + scope} className="ak-story-open">
                <SubjectCover card={card} />
                <span className="ak-story-label">
                  <strong>{card.title}{card.subtitle && " · " + card.subtitle}</strong>
                  <span>{labels.length > 3 ? labels.slice(0, 2).join(" · ") + " · " + t("arknights.categories.resources", { count: labels.length }) : labels.join(" · ")}</span>
                </span>
              </button>
              {card.overlap && <span className="subject-stacked" title={categoryName("stacked")}><Icon name="alert" size={14} /></span>}
              {parts.length === 1 && switches}
              {!parts.length && <span className="ak-story-legacy">{t(card.mod.enabled ? "common.status.enabled" : "arknights.stories.openMod")}</span>}
            </div>
            {parts.length > 1 && <details open={view.expanded.has(key)} onToggle={event => view.expand(key, event.currentTarget.open)}>
              <summary>{t("arknights.library.selection")} · {scope}</summary>
              {switches}
            </details>}
          </article>;
        })}
      </div>
    </section>;
  });
}

export function ArknightsSubjects({ view, query, target, rail = false }) {
  const [detail, setDetail] = React.useState(null);
  const active = detail && view.cards.find(card => card.id === detail);
  const filtered = !!query || view.section !== "all" || view.status !== "all";
  const empty = !view.cards.length && !view.stories?.length && !view.loadingStories;
  if (view.all && !view.error && !view.loading && empty && view.hasOperators) return null;
  if (view.error || view.loading || empty || view.missingStory) {
    const message = view.error || (view.loading ? t("common.status.loading")
      : view.missingStory ? storyName("missing") : filtered ? t("characters.search.noMatches") : t("arknights.categories.empty"));
    return <div className={rail ? "character-rail-empty" : "empty-state"} role="status">{message}</div>;
  }
  return (
    <div className={rail ? "ak-library-rail" : "ak-library"} data-library={view.category}>
      {view.loadingStories && <div className="ak-story-loading" role="status">{storyName("loading")}</div>}
      {view.stories?.length > 0 && <StoryList view={view} rail={rail} />}
      {view.story && <StoryDetail view={view} />}
      {view.category !== "story" && view.sections.map(([id]) => {
        const cards = view.cards.filter(card => card.group === id);
        if (!cards.length) return null;
        return <section className="ak-library-section" key={id} data-kind={id}>
          <CategoryGrid className="ak-library-grid" title={id !== view.category && categoryName(id)}
            count={cards.length} onViewAll={!rail && view.all ? () => view.select(id) : null}>
            {limit => cards.slice(0, limit).map(card => {
              const { characterName, modName } = card.mod;
              const enabled = card.state !== "disabled";
              const status = card.bundles.length > 1 ? bundleSummary(card.bundles) : t(enabled ? "common.status.enabled" : "common.status.disabled");
              const open = t("arknights.categories.open", { character: characterName, mod: card.title });
              const current = target?.characterName === characterName && target?.modName === modName;
              const button = { type: "button", "data-character": characterName, "data-subject-mod": modName,
                title: card.title + " · " + status, "aria-label": open + " · " + status,
                onClick: () => view.open(card.mod, card.key) };
              if (rail) return <button key={card.id} {...button} className={`character-rail-item${enabled ? " is-lit" : ""}`} aria-current={current || undefined}>
                <SubjectCover card={card} rail />
                <span className="character-rail-name">{card.title}</span>
              </button>;
              return <article key={card.id} data-subject={card.key} className={`ak-library-card${enabled ? " is-lit" : ""}`}>
                <button {...button} className="ak-library-open">
                  <SubjectCover card={card} />
                  <strong>{card.title}{card.subtitle && <small> · {card.subtitle}</small>}</strong>
                </button>
                <button className="ak-library-meta" type="button" onClick={() => setDetail(card.id)}
                  title={card.overlap ? categoryName("stacked") : categoryName("details")}
                  aria-label={t("arknights.categories.detailsFor", { name: card.title })}>
                  <span className={enabled ? "is-enabled" : ""}>{status}</span>
                  {card.overlap && <span className="subject-stacked"><Icon name="alert" size={14} /></span>}
                  <span>{t("arknights.categories.resources", { count: card.resources.length })}</span>
                  <Icon name="chevron-right" size={13} />
                </button>
              </article>;
            })}
          </CategoryGrid>
        </section>;
      })}
      {active && <ResourceDetails card={active} view={view} close={() => setDetail(null)} />}
    </div>
  );
}
