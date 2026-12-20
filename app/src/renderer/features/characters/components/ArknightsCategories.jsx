import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { imageStories } from "../../../../shared/arknights-art.mjs";
import { Icon } from "../../../components/Icon.jsx";
import { categories } from "../model/arknightsCategories.js";
import { itemSectionName } from "../model/arknightsItems.js";
import { horizontalStrip } from "../../../lib/horizontalStrip.js";
import { CategoryGrid } from "./CategoryGrid.jsx";

const categoryName = id => t(`arknights.categories.${id}`);
const storyName = id => t(`arknights.stories.${id}`);

export function ArknightsCategories({ view, rail = false }) {
  if (!view) return null;
  const available = categories;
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

function FilterGroup({ view, field, title, options }) {
  const ref = React.useRef(null);
  React.useLayoutEffect(() => {
    const strip = ref.current;
    horizontalStrip(strip);
    const active = strip.querySelector('[aria-pressed="true"]');
    if (active && strip.scrollWidth > strip.clientWidth) {
      const left = active.offsetLeft - strip.scrollLeft;
      if (left < 0 || left + active.offsetWidth > strip.clientWidth)
        strip.scrollLeft = active.offsetLeft - (strip.clientWidth - active.offsetWidth) / 2;
    }
  }, [view.category, view[field], options.length]);
  return <div className={"ak-filter-field ak-filter-" + field}>
    <span className="ak-filter-label">{title}</span>
    <div ref={ref} className="ak-filter-options" role="group" aria-label={title}>
      {options.map(([id, text, count]) => <button type="button" key={id}
        aria-pressed={view[field] === id} data-ak-filter={field + "-" + id}
        onClick={() => view.filter({ [field]: id })}>{text}{count != null && <small>{count}</small>}</button>)}
    </div>
  </div>;
}

export function ArknightsFilters({ view, statusOnly, sortOnly }) {
  const operator = view.category === "operators";
  const status = [["all", t("characters.filter.withContent")], ["game", categoryName(operator ? "allOperators" : "all")]];
  if (!view.all && !operator) status.push(["enabled", t("common.status.enabled")], ["partial", t("arknights.library.partial")],
    ["disabled", t("common.status.disabled")], ["overlap", categoryName("overlap")]);
  const sorts = [["common", t("characters.sort.usage")], ["modCount", t("characters.sort.modCount")], ["name", t("common.fields.name")]];
  if (sortOnly) return <FilterGroup view={view} field="sort" options={sorts} title={t("common.fields.sort")} />;
  const label = view.category === "story" ? storyName : itemSectionName;
  const sections = !statusOnly && !view.all && !operator && (view.sections.length > 1 || view.section !== "all")
    ? [["all", categoryName("allGroups")], ...view.sections.map(([id, count]) => [id, label(id), count])] : null;
  if (sections && !sections.some(([id]) => id === view.section)) sections.push([view.section, label(view.section), 0]);
  return <div className="ak-library-filters">
    <FilterGroup view={view} field="status" options={status} title={t("common.fields.display")} />
    {sections && <FilterGroup view={view} field="section" options={sections} title={categoryName("group")} />}
  </div>;
}

// A single observer serves the grid and rail. Keep full-size data URLs out
// of the category index and release them as cards leave the viewport.
let observer;
const observed = new Map();
export function SubjectCover({ card, rail, storyId }) {
  const ref = React.useRef(null);
  const [url, setUrl] = React.useState(null);
  React.useEffect(() => {
    const node = ref.current;
    observer ||= new IntersectionObserver(entries => {
      for (const entry of entries) observed.get(entry.target)?.(entry.isIntersecting);
    }, { scrollMargin: "260px 0px" });
    let visible = false, revision = 0;
    const load = () => {
      const current = ++revision;
      window.api.refreshCharacters({ arknightsSubjects: true, cover: card.id, coverKey: card.key, storyId }).then(result => {
        if (revision === current) setUrl(result.url || null);
      }).catch(() => {});
    };
    const update = event => {
      const data = event.detail;
      if (data.characterName === card.mod.characterName && data.modName === card.mod.modName) {
        if (storyId || card.key?.includes("/namecardskin/")) return load();
        revision++;
        setUrl(data.previewUrl);
      }
    };
    observed.set(node, next => {
      if (visible === next) return;
      visible = next;
      revision++;
      if (!visible) {
        window.removeEventListener("arknights-cover-changed", update);
        setUrl(null);
        return;
      }
      window.addEventListener("arknights-cover-changed", update);
      load();
    });
    observer.observe(node);
    return () => {
      revision++;
      observer.unobserve(node);
      observed.delete(node);
      window.removeEventListener("arknights-cover-changed", update);
    };
  }, [card.id, card.key, storyId, card.mod.characterName, card.mod.modName]);
  return <span ref={ref} className={rail ? "character-rail-avatar" : "ak-library-cover"}>
    {url ? <img alt="" src={url} decoding="async" onError={() => setUrl(null)} /> :
      <Icon name={card.resources.length > 1 ? "layers" : "image"} size={rail ? 16 : 28} />}
  </span>;
}

// The picture of a story no Mod touches: one of the game's own that this story shows, drawn by
// the same preview that shows a part. The preview code is loaded when the first one is needed.
export function GameCover({ bundle, storyId, albums, rail }) {
  const ref = React.useRef(null);
  const [url, setUrl] = React.useState(null);
  React.useEffect(() => {
    const node = ref.current;
    observer ||= new IntersectionObserver(entries => {
      for (const entry of entries) observed.get(entry.target)?.(entry.isIntersecting);
    }, { scrollMargin: "260px 0px" });
    let visible = false, revision = 0, controller;
    observed.set(node, next => {
      if (visible === next) return;
      visible = next;
      const current = ++revision;
      controller?.abort();
      if (!visible || !bundle) return setUrl(null);
      controller = new AbortController();
      const { signal } = controller;
      const images = albums?.[bundle];
      const prefer = images ? { id: storyId, test: item => imageStories(images, item.name).includes(storyId) } : undefined;
      import("../../arknights/preview/partStill.js").then(module => module.partStill({ kind: "bundle", bundle }, bundle, prefer, signal))
        .then(value => { if (revision === current) setUrl(value); }).catch(() => {});
    });
    observer.observe(node);
    return () => {
      controller?.abort();
      revision++;
      observer.unobserve(node);
      observed.delete(node);
    };
  }, [bundle, storyId, albums]);
  return <span ref={ref} className={rail ? "character-rail-avatar" : "ak-library-cover"}>
    {url ? <img alt="" src={url} decoding="async" onError={() => setUrl(null)} /> : <Icon name="image" size={rail ? 16 : 28} />}
  </span>;
}

// The picture of one thing of the game: the version the game shows now, drawn as a part is in its
// own page; a sound has none. The preview code is loaded when the first one is needed.
export function ItemCover({ item, rail }) {
  const ref = React.useRef(null);
  const [url, setUrl] = React.useState(null);
  const audio = item.kind === "audio";
  const owner = item.mods.find(mod => mod.enabled && (!mod.bundles?.length || mod.bundles.some(b => (b.bundle || b.key) === item.key && b.enabled))) ||
    (item.key.startsWith("?") ? item.mods[0] : null);
  const source = owner ? { kind: "mod", characterName: owner.characterName, modName: owner.modName } : { kind: "bundle", bundle: item.key };
  const sourceKey = JSON.stringify(source);
  React.useEffect(() => {
    const node = ref.current;
    if (audio || !node) return;
    observer ||= new IntersectionObserver(entries => {
      for (const entry of entries) observed.get(entry.target)?.(entry.isIntersecting);
    }, { scrollMargin: "260px 0px" });
    let visible = false, revision = 0, controller;
    observed.set(node, next => {
      if (visible === next) return;
      visible = next;
      const current = ++revision;
      controller?.abort();
      if (!visible) return setUrl(null);
      controller = new AbortController();
      const { signal } = controller;
      import("../../arknights/preview/partStill.js").then(module => module.partStill(JSON.parse(sourceKey), item.key, undefined, signal))
        .then(value => { if (revision === current) setUrl(value); }).catch(() => {});
    });
    observer.observe(node);
    return () => {
      controller?.abort();
      revision++;
      observer.unobserve(node);
      observed.delete(node);
    };
  }, [item.key, sourceKey, audio]);
  return <span ref={ref} className={rail ? "character-rail-avatar" : "ak-library-cover"}>
    {url ? <img alt="" src={url} decoding="async" onError={() => setUrl(null)} /> : <Icon name={audio ? "play" : "image"} size={rail ? 16 : 28} />}
  </span>;
}

// The things of a category one by one: name cards as tiles, as operators are, the rest as rows of
// cards, as stories are; each opens its own page.
function ItemList({ view, rail, id, rows }) {
  const overview = view.all && !rail;
  const summons = id === "summons";
  const title = overview ? categoryName(id) : itemSectionName(id);
  const tiles = !rail && (id === "namecards" || summons);
  return <section className="ak-library-section" data-kind={id}>
    <CategoryGrid className={tiles ? "ak-library-grid ak-item-tiles" : "ak-library-grid ak-story-grid"} count={rows.length} title={title}
      virtualRow={rail ? 36 : tiles ? 0 : 108} onViewAll={overview ? () => view.select(id) : null}>
      {(limit, start) => rows.slice(start, limit).map(item => {
        const status = item.bare ? categoryName("noMods") : t("arknights.categories.enabled", { active: item.enabled, total: item.mods.length });
        const members = view.storyIndex?.names?.members?.[item.key];
        const props = { type: "button", title: [members?.join("、") || item.title, status, item.key].join("\n"), "data-item": item.key,
          onClick: () => view.openResource({ id: item.id, kind: item.kind }) };
        const conflict = item.overlap && <span className="subject-stacked" title={categoryName("stacked")}><Icon name="alert" size={14} /></span>;
        if (rail) return <button key={item.id} {...props} className={`character-rail-item${item.enabled ? " is-lit" : ""}`}
          aria-current={view.resourceId === item.id || undefined}>
          <ItemCover item={item} rail />
          <span className="character-rail-name">{item.title}</span>
          {conflict}
          {!item.bare && <span className="character-rail-count">{item.enabled}/{item.mods.length}</span>}
        </button>;
        return <button key={item.id} {...props} className={tiles ? "ak-part-tile ak-item-tile" : "ak-story-card"}>
          <ItemCover item={item} />
          <span className="ak-story-label">
            <strong>{item.title}</strong>
            {!tiles && <span>{itemSectionName(item.section)}</span>}
            <span className={item.enabled ? "is-enabled" : ""}>{status} {conflict}</span>
          </span>
        </button>;
      })}
    </CategoryGrid>
  </section>;
}

function GroupList({ view, rail, id, rows }) {
  const category = categories.includes(id);
  const title = id !== view.category && (category ? categoryName(id) : storyName(id));
  return <section className="ak-library-section" data-kind={id}>
    <CategoryGrid className="ak-library-grid ak-story-grid" count={rows.length} title={title}
      virtualRow={rail ? 36 : 108} onViewAll={view.all && !rail ? () => view.select(id) : null}>
      {(limit, start) => rows.slice(start, limit).map(group => {
        const story = id === "story" || view.category === "story";
        const status = group.bare ? categoryName("noMods") : t("arknights.categories.enabled", { active: group.enabled, total: group.mods.length });
        const cover = group.bare && !story ? <span className={rail ? "character-rail-avatar" : "ak-library-cover"}><Icon name="layers" size={rail ? 16 : 28} /></span> :
          group.bare ? <GameCover bundle={group.coverKey} storyId={group.id} albums={view.storyIndex?.albums} rail={rail} /> :
          <SubjectCover card={group.cover} storyId={story ? group.id : undefined} rail={rail} />;
        const props = { type: "button", title: group.title + " · " + status,
          "data-story": story ? group.id : undefined, "data-resource-group": story ? undefined : group.id,
          onClick: () => story ? view.storyIndex.open(group.id) : view.openResource(group) };
        const conflict = group.overlap && <span className="subject-stacked" title={categoryName("stacked")}><Icon name="alert" size={14} /></span>;
        if (rail) return <button key={group.id} {...props} className={`character-rail-item${group.enabled ? " is-lit" : ""}`}
          aria-current={(view.storyId || view.resourceId) === group.id || undefined}>
          {cover}
          <span className="character-rail-name">{group.title}</span>
          {conflict}
          {!group.bare && <span className="character-rail-count">{group.enabled}/{group.mods.length}</span>}
        </button>;
        return <button key={group.id} {...props} className="ak-story-card">
          {cover}
          <span className="ak-story-label">
            <strong>{group.title}</strong>
            <span>{story ? [
              group.cg > 0 && t("arknights.stories.cgCount", { count: group.cg }),
              group.portraits > 0 && t("arknights.stories.portraitCount", { count: group.portraits })
            ].filter(Boolean).join(" · ") : group.bare ? categoryName("listedByGame") : t("arknights.categories.resources", { count: group.count })}</span>
            <span className={group.enabled ? "is-enabled" : ""}>{status} {conflict}</span>
          </span>
        </button>;
      })}
    </CategoryGrid>
  </section>;
}

export function ArknightsSubjects({ view, query, rail = false }) {
  const groups = new Map();
  for (const story of view.stories || []) {
    const id = view.all ? "story" : story.kind;
    if (!groups.has(id)) groups.set(id, []);
    groups.get(id).push(story);
  }
  for (const id of categories) {
    const rows = view.resources?.filter(group => group.kind === id);
    if (rows?.length) groups.set(id, rows);
  }
  // Things listed one by one: by kind in their category, by category in the list of everything.
  const items = new Map();
  for (const item of view.items || []) {
    const id = view.all ? item.kind : item.section;
    if (!items.has(id)) items.set(id, []);
    items.get(id).push(item);
  }
  const filtered = !!query || view.section !== "all" || view.status !== "game";
  const empty = !groups.size && !items.size && !view.loadingStories;
  if (view.all && !view.error && !view.loading && empty && view.hasOperators) return null;
  if (view.error || view.loading || empty) {
    const message = view.error || (view.loading ? t("common.status.loading")
      : filtered ? t("characters.search.noMatches") : t("arknights.categories.empty"));
    return <div className={rail ? "character-rail-empty" : "empty-state"} role="status">{message}</div>;
  }
  return <div className={rail ? "ak-library-rail" : "ak-library"} data-library={view.category}>
    {view.loadingStories && <div className="ak-story-loading" role="status">{storyName("loading")}</div>}
    {[...groups].map(([id, rows]) => <GroupList key={id} view={view} rail={rail} id={id} rows={rows} />)}
    {[...items].map(([id, rows]) => <ItemList key={"item:" + id} view={view} rail={rail} id={id} rows={rows} />)}
  </div>;
}
