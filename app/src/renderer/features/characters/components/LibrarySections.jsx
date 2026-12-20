import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { matchesLoader, shownMods, withLoaderCounts } from "../../../lib/modLoaders.js";
import { Icon } from "../../../components/Icon.jsx";
import { normalizeSearchValue } from "../model/characterHelpers.js";
import { CategoryGrid } from "./CategoryGrid.jsx";

const label = id => t("characters.categories." + id);

export function LibraryTabs({ view, rail = false }) {
  if (!view) return null;
  const ids = ["all", "characters", ...view.sections.filter(([id]) => id !== "characters").map(([id]) => id)];
  if (rail) return (
    <select className="select character-rail-category" aria-label={t("navigation.charactersOverview")}
      value={view.id} onChange={event => view.select(event.target.value)}>
      {ids.map(id => <option key={id} value={id}>{label(id)}</option>)}
    </select>
  );
  return (
    <div className="segmented character-categories" role="group" aria-label={t("navigation.charactersOverview")}>
      {ids.map(id => <button type="button" key={id} data-library-category={id}
        aria-pressed={view.id === id} className={view.id === id ? "active" : ""} onClick={() => view.select(id)}>
        {label(id)}
      </button>)}
    </div>
  );
}

export function useFolderView(library, characters) {
  return React.useMemo(() => {
    if (!library) return null;
    const sections = library.sections(characters);
    const id = library.id === "characters" || sections.some(([key]) => key === library.id) ? library.id : "all";
    return { ...library, sections, id };
  }, [library, characters]);
}

// Load only non-character groups. Searching, sorting and filtering use the
// same compact snapshots and never ask the game to change Mod state.
export function useResourceSections(view, gameId, filter, loaders, includeEmpty, query, order) {
  const [snapshot, setSnapshot] = React.useState({});
  const sections = view?.sections;
  React.useEffect(() => {
    if (!sections) return;
    let current = true;
    const groups = sections.filter(([id]) => id !== "characters").flatMap(([, rows]) => rows);
    async function read() {
      const results = new Map();
      for (const group of groups) {
        if (!current) return;
        if (!group.modCount) continue;
        try {
          const result = await window.api.getMods({ overview: true, gameId, characterName: group.name });
          if (result?.success) results.set(group.name, result.mods);
        } catch { /* The group itself remains accessible. */ }
      }
      if (current) setSnapshot({ sections, results });
    }
    if (groups.length) read();
    return () => { current = false; };
  }, [sections, gameId]);
  if (!view) return [];
  const rows = [];
  const term = normalizeSearchValue(query);
  const matches = value => normalizeSearchValue(value).includes(term);
  for (const [id, buckets] of sections) {
    if (id === "characters" || (view.id !== "all" && view.id !== id)) continue;
    const folders = [];
    for (const group of withLoaderCounts(buckets, filter, loaders)) {
      if (!group.modCount && (view.id === "all" || !includeEmpty || filter)) continue;
      const loaded = snapshot.sections === sections;
      const mods = loaded ? snapshot.results.get(group.name) : null;
      const showAll = !term || matches(label(id)) || matches(group.name);
      const items = shownMods(mods || [], loaders, filter).filter(mod =>
        matchesLoader(mod, filter) && (showAll || matches(mod.name) || matches(mod.displayName || "")));
      if (showAll || items.length) folders.push({
        ...group, items, modCount: mods ? items.length : group.modCount, error: loaded && !mods && group.modCount > 0,
      });
    }
    if (order === "name") {
      folders.sort((a, b) => a.name.localeCompare(b.name, "zh"));
      for (const group of folders) group.items.sort((a, b) => (a.displayName || a.name).localeCompare(b.displayName || b.name, "zh"));
    } else if (order === "modCount") folders.sort((a, b) => b.modCount - a.modCount);
    if (folders.length) rows.push({ id, folders, count: folders.reduce((sum, group) => sum + group.modCount, 0) });
  }
  return rows;
}

function ResourceCard({ view, group, mod, showFolder }) {
  return <button type="button" className="library-resource"
    onClick={() => view.open({ characterName: group.name, modName: mod.name })}>
    {mod.previewUrl ? <img src={mod.previewUrl} alt="" loading="lazy" /> : <Icon name="layers" size={20} />}
    <span>{mod.displayName || mod.name}<small>{[showFolder && group.name, mod.loaderLabel,
      t(mod.enabled ? "common.status.enabled" : "common.status.disabled")].filter(Boolean).join(" · ")}</small></span>
    {mod.enabled && <i aria-hidden="true" />}
  </button>;
}

export function LibrarySections({ view, sections, onSelect, onMenu, pinned, rename }) {
  // Several directories can belong to a single category. Share the same
  // two rows across them and keep the folder controls in the full view.
  if (view.id === "all") return sections.map(({ id, count, folders }) => {
    const items = folders.flatMap(group => group.items.map(mod => ({ group, mod })));
    return <section key={id} className="library-section" data-resource-category={id}>
      <CategoryGrid className="library-resources" title={label(id)} count={count} onViewAll={() => view.select(id)}>
        {limit => items.slice(0, limit).map(({ group, mod }) =>
          <ResourceCard key={group.name + "/" + mod.name} view={view} group={group} mod={mod} showFolder={folders.length > 1} />)}
      </CategoryGrid>
    </section>;
  });
  return sections.map(({ id, count, folders }) => (
    <section key={id} className="library-section" data-resource-category={id}>
      {folders.length > 1 && <h2>{label(id)} <span>{count}</span></h2>}
      {folders.map(group => (
        <div key={group.name} className="library-folder">
          <div className="library-folder-actions">
            {folders.length === 1 && <h2>{label(id)} <span>{count}</span></h2>}
            {rename.renamingChar === group.name ? <input className="input" autoFocus ref={rename.renameInputRef}
              value={rename.renameValue} onChange={e => rename.setRenameValue(e.target.value)}
              onKeyDown={e => {
                if (e.key === "Escape") rename.setRenamingChar(null);
                if (e.key === "Enter" && !e.nativeEvent.isComposing) e.currentTarget.blur();
              }}
              onBlur={() => rename.handleRename(group.name)} /> :
            <button type="button" className="btn btn-ghost btn-sm" title={t("characters.categories.open", { name: group.name })} onClick={() => onSelect(group.name)}
              onContextMenu={event => { event.preventDefault(); onMenu(event, group.name, pinned.has(group.name)); }}>
              <Icon name="folder" size={15} />{folders.length > 1 || group.name !== label(id) ? group.name : null} <Icon name="chevron-right" size={13} />
            </button>}
            <button type="button" className="icon-btn icon-btn-sm" aria-label={t("characters.categories.manage", { name: group.name })}
              onClick={event => onMenu(event, group.name, pinned.has(group.name))}><Icon name="more" size={15} /></button>
          </div>
          {group.error && <p role="alert">{t("characters.categories.readFailed")}</p>}
          {!!group.items.length && <div className="library-resources">
            {group.items.map(mod => <ResourceCard key={mod.name} view={view} group={group} mod={mod} />)}
          </div>}
        </div>
      ))}
    </section>
  ));
}
