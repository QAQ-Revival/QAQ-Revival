import { t } from "../../../../shared/i18n/index.mjs";
import React from "react";
import { Icon } from "../../../components/Icon.jsx";
import {
  coverInitials,
  normalizeSearchValue,
  readCharacterPinnedSet,
} from "../model/characterHelpers.js";
import { pinyin, pinyinReady } from "../model/characterSearch.js";
import { withLoaderCounts } from "../../../lib/modLoaders.js";
import { useSubjectFilter } from "../hooks/useArknightsCategories.js";
import { ArknightsCategories, ArknightsSubjects } from "./ArknightsCategories.jsx";
import { isOperator } from "../model/arknightsCategories.js";
import { LibraryTabs, kindLabel, useFolderView } from "./LibrarySections.jsx";

const RAIL_COLLAPSED_KEY = "qaqr.characterRailCollapsed";

function readCollapsed() {
  try {
    return localStorage.getItem(RAIL_COLLAPSED_KEY) === "true";
  } catch {
    return false;
  }
}

function coversFrom(characters) {
  const covers = {};
  for (const character of characters) {
    if (character?.name && character.coverUrl)
      covers[character.name] = character.coverUrl;
  }
  return covers;
}

function matchesQuery(character, query) {
  const name = String(character?.name || "");
  const terms = [
    name,
    ...(Array.isArray(character?.searchTerms) ? character.searchTerms : []),
  ];
  if (pinyin && name) {
    try {
      terms.push(
        pinyin(name, { toneType: "none" }),
        pinyin(name, { toneType: "none", pattern: "first" }),
      );
    } catch {}
  }
  return terms.some((term) => normalizeSearchValue(term).includes(query));
}

// Stays beside the Mod list so moving between characters never leaves the workspace.
function CharacterRail({ gameId, library, arknightsCategories, managerTarget, loaderFilter = "", loaders, cache, onCacheChange, selected, onSelect, onBack, resourcePage }) {
  const [collapsed, setCollapsed] = React.useState(readCollapsed);
  const [query, setQuery] = React.useState("");
  const [, setPinyinLoaded] = React.useState(!!pinyin);
  const list = React.useRef(null);
  const cached = cache?.characters;
  const characters = React.useMemo(
    () => withLoaderCounts(Array.isArray(cached) ? cached : [], loaderFilter, loaders),
    [cached, loaderFilter, loaders],
  );
  const covers = cache?.characterCovers || {};
  const categories = useSubjectFilter(arknightsCategories, characters, query, true);
  const folders = useFolderView(library, characters);
  const browsing = categories?.browsing;
  const backLabel = folders ? t(folders.id === "all" ? "navigation.charactersOverview" : `characters.categories.${folders.id}`)
    : browsing ? resourcePage ? t(`arknights.categories.${categories.parent.category}`) :
        categories.storyIndex.stories[categories.storyId]?.title || categories.resources?.find(group => group.id === categories.resourceId)?.title ||
        t(`arknights.categories.${categories.category}`) : t("mods.library.backToCharacters");
  const searchLabel = t(browsing ? "arknights.categories.search" : "characters.rail.search");
  // Counts for the open character arrive with its Mods, so only outside changes need a list read.
  const stale =
    !cache || (cache.needsRefresh && cache.staleCharacterName !== selected);
  React.useEffect(() => {
    if (!pinyin) pinyinReady.then(() => setPinyinLoaded(true));
  }, []);
  React.useEffect(() => {
    if (!stale) return void 0;
    let current = true;
    const timer = setTimeout(async () => {
      try {
        const result = await window.api.getCharacters();
        if (!current || !result?.success) return;
        const next = Array.isArray(result.characters) ? result.characters : [];
        onCacheChange?.({
          ...cache,
          characters: next,
          characterCovers: coversFrom(next),
          missingPath: false,
          loadError: "",
          needsRefresh: false,
        });
      } catch {}
    }, cache ? 400 : 0);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [stale, gameId]);
  const pinned = React.useMemo(() => readCharacterPinnedSet(gameId), [gameId]);
  const normalizedQuery = normalizeSearchValue(query);
  const rows = React.useMemo(() => {
    const available = gameId === "arknights" ? characters.filter(isOperator) : folders
      ? folders.sections.filter(([id]) => folders.id === "all" || id === folders.id).flatMap(([, entries]) => entries) : characters;
    if (normalizedQuery)
      return available.filter((item) => matchesQuery(item, normalizedQuery));
    const visible = available.filter(
      (item) => Number(item?.modCount || 0) > 0 || item?.name === selected,
    );
    // Order stays stable while Mods are toggled, so a row never jumps away from the pointer.
    return [
      ...visible.filter((item) => pinned.has(item.name)),
      ...visible.filter((item) => !pinned.has(item.name)),
    ];
  }, [gameId, characters, normalizedQuery, pinned, selected, folders]);
  // Headings: the tabs while all are on view, and the kinds of a tab that has several.
  const headingOf = name => {
    const type = folders?.typeOf(name), place = type && folders.kinds(type).length && folders.placeOf(name);
    return place ? kindLabel(place) : folders?.id === "all" ? t(`characters.categories.${type}`) : null;
  };
  const groupedRows = !folders ? rows : folders.sections.flatMap(([id]) => {
    const own = rows.filter(row => folders.typeOf(row.name) === id), kinds = folders.kinds(id);
    return kinds.length ? kinds.flatMap(place => own.filter(row => folders.placeOf(row.name) === place)) : own;
  });
  React.useLayoutEffect(() => {
    if (list.current) list.current.scrollTop = 0;
  }, [gameId, categories?.category, folders?.id, query, loaderFilter]);
  React.useEffect(() => {
    // Only navigation follows the selection. A filter change or a completed
    // category read must not reveal the old selection again.
    list.current
      ?.querySelector('[aria-current="true"]')
      ?.scrollIntoView({ block: "nearest" });
  }, [selected, managerTarget, collapsed, categories?.storyId, categories?.resourceId]);
  function toggleCollapsed() {
    setCollapsed((value) => {
      try {
        localStorage.setItem(RAIL_COLLAPSED_KEY, String(!value));
      } catch {}
      return !value;
    });
  }
  function moveFocus(event) {
    if (!["ArrowDown", "ArrowUp"].includes(event.key)) return;
    const items = [...list.current.querySelectorAll(".character-rail-item")];
    const index = items.indexOf(document.activeElement);
    const next = items[index + (event.key === "ArrowDown" ? 1 : -1)];
    if (!next) return;
    event.preventDefault();
    next.focus();
  }
  return (
    <aside
      className={`character-rail ${collapsed ? "is-collapsed" : ""}`}
      aria-label={t("characters.rail.label")}
    >
      <div className="character-rail-head">
        <button
          type="button"
          className="character-rail-back mod-view-back-btn"
          data-story-back={resourcePage ? "" : undefined}
          onClick={onBack}
          aria-label={backLabel}
          title={backLabel}
        >
          <Icon name="grid" size={15} />
          <span className="character-rail-label">
            {browsing || folders ? backLabel : t("characters.rail.allCharacters")}
          </span>
        </button>
        <button
          type="button"
          className="icon-btn icon-btn-sm character-rail-toggle"
          onClick={toggleCollapsed}
          aria-expanded={!collapsed}
          aria-label={t(
            collapsed ? "characters.rail.expand" : "characters.rail.collapse",
          )}
          title={t(
            collapsed ? "characters.rail.expand" : "characters.rail.collapse",
          )}
        >
          <Icon name={collapsed ? "chevron-right" : "chevron-left"} size={15} />
        </button>
      </div>
      <ArknightsCategories view={categories} rail />
      <LibraryTabs view={folders} rail />
      <div className="character-rail-search search-field">
        <Icon name="search" size={14} />
        <input
          type="text"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Escape") setQuery("");
          }}
          placeholder={searchLabel}
          aria-label={searchLabel}
        />
      </div>
      <div className="character-rail-list" ref={list} onKeyDown={moveFocus}>
        {categories?.all && rows.length > 0 && <h2 className="ak-operator-heading">{t("arknights.categories.operators")} <span>{rows.length}</span></h2>}
        {(!browsing || categories.all) && groupedRows.map((character, index) => {
          const name = character.name;
          const label = folders?.labelOf(name) || name;
          const heading = headingOf(name);
          const first = heading && (!index || headingOf(groupedRows[index - 1].name) !== heading);
          const enabled = Number(character.enabledPartCount ?? character.enabledCount ?? 0);
          const isCurrent = name === selected && !(categories?.all && managerTarget?.subjectKey);
          return (
            <React.Fragment key={name}>
            {first && <h2 className="library-rail-heading">{heading}</h2>}
            <button
              type="button"
              className={`character-rail-item ${enabled > 0 ? "is-lit" : ""}`}
              aria-current={isCurrent ? "true" : void 0}
              title={name}
              onClick={() => onSelect(name)}
            >
              <span className="character-rail-avatar">
                {covers[name] ? (
                  <img src={covers[name]} alt="" draggable={false} loading="lazy" />
                ) : (
                  coverInitials(name)
                )}
              </span>
              <span className="character-rail-name">{label}</span>
              <span className="character-rail-count">
                {enabled > 0 || character.partCount != null ? (
                  <strong>{enabled}</strong>
                ) : null}
                {enabled > 0 || character.partCount != null ? "/" : ""}
                {character.partCount ?? character.modCount ?? 0}
              </span>
            </button>
            </React.Fragment>
          );
        })}
        {browsing && <ArknightsSubjects view={{ ...categories, hasOperators: !!rows.length }} query={query} target={managerTarget} rail />}
        {!browsing && rows.length === 0 && (
          <div className="character-rail-empty">
            {t("characters.search.noMatches")}
          </div>
        )}
      </div>
    </aside>
  );
}
export { CharacterRail };
