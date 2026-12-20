import React from "react";
import { t } from "../../../../shared/i18n/index.mjs";
import { Icon } from "../../../components/Icon.jsx";
import { horizontalStrip } from "../../../lib/horizontalStrip.js";
import { normalizeSearchValue } from "../../characters/model/characterHelpers.js";
import { categories, isOperator, subjectName } from "../../characters/model/arknightsCategories.js";
import { buildStoryGroups, storyListing } from "../../characters/model/arknightsStories.js";
import { categoryItems, itemListing, itemSectionName } from "../../characters/model/arknightsItems.js";
import { resourceGroups } from "../../characters/model/arknightsResources.js";
import { GameCover, ItemCover, SubjectCover } from "../../characters/components/ArknightsCategories.jsx";
import operators from "./operators.json";

// The installed game's CharacterData wins field by field. AMR's compact
// offline roster covers a missing game or an older tools package.
export const label = (id, values) => t("overlay.library." + id, values);
export const categoryName = id => id === "interface" ? label("interface") : t("arknights.categories." + id);
export const kindName = id => t("arknights.stories." + id);
export const ownerOf = mod => ({ characterName: mod.characterName, modName: mod.modName || mod.name });
export const idOf = mod => mod.characterName + "/" + (mod.modName || mod.name);
export const Library = React.createContext(null);
export const useLibrary = () => React.useContext(Library);
const classes = ["PIONEER", "WARRIOR", "TANK", "SNIPER", "CASTER", "MEDIC", "SUPPORT", "SPECIAL"];
const sections = categories.filter(key => key !== "all");

export function buildDirectory(characters, favorites, view) {
  const roster = characters.filter(isOperator).map(character => {
    const table = view.storyIndex?.names?.operators;
    const ids = character.searchTerms.map(term => term.toLowerCase()).filter(term => /^char_\d+_[a-z0-9]+$/.test(term));
    const id = ids.find(term => table?.[term]) || ids.find(term => operators[term]);
    const live = table?.[id];
    const [role, stars, english] = operators[id] || [];
    const title = live?.name || character.name;
    const en = live?.en || english;
    return { ...character, title, profession: live?.profession || role, rarity: live?.rarity ?? stars, en,
      favorite: favorites.has(character.name), search: normalizeSearchValue([title, character.name, en, ...character.searchTerms].join(" ")) };
  });
  roster.sort((a, b) => Number(b.favorite) - Number(a.favorite) || b.modCount - a.modCount || (b.rarity || 0) - (a.rarity || 0));
  const stories = view.storyIndex?.ready ? buildStoryGroups(view.storyIndex, characters, view.conflicts, true) : [];
  const items = categoryItems({ category: "all", listings: view.listings, mods: view.mods || [], names: view.storyIndex?.names });
  const other = resourceGroups((view.mods || []).filter(mod => mod.subjects.some(s => s.category === "other")),
    characters, view.conflicts, view.storyIndex?.names).filter(group => group.kind === "other");
  // The PC catalogue has both individual game files and indivisible packages.
  const others = other.flatMap(group => {
    const files = new Map();
    for (const mod of group.mods) for (const subject of mod.subjects) {
      if (!subject.key) continue;
      const key = subject.key;
      if (!files.has(key)) files.set(key, { key, id: key, title: subjectName(key, "other", new Map(), {}, view.storyIndex?.names),
        section: group.id, kind: "other", mods: [], enabled: 0 });
      const file = files.get(key);
      file.mods.push(mod);
      if (mod.enabled) file.enabled++;
    }
    return [...files.values()].map(file => ({ ...file, overlap: file.enabled > 1,
      search: normalizeSearchValue([file.title, file.key, ...file.mods.map(m => m.modName)].join(" ")) }));
  });
  const result = { operators: roster, story: stories, other: others };
  for (const kind of ["namecards", "interface", "audio"]) result[kind] = items.filter(item => item.kind === kind);
  return result;
}

export function Action({ icon, title, onClick, active, danger, ...rest }) {
  return <button className={"amr-icon amr-icon-" + icon + (active ? " active" : "") + (danger ? " danger" : "")}
    aria-label={title} title={title} onClick={onClick} {...rest}><Icon name={icon} size={21} /></button>;
}

export function Header({ title, sub, actions, onTitle, children, back = true }) {
  const { pop, controls } = useLibrary();
  return <header className="amr-header">
    <div className="amr-tools">
      {back && <Action title={label("back")} icon="chevron-left" onClick={pop} />}
      <div className="amr-drag" />
      {actions}{controls}
    </div>
    <h1 title={title}>{onTitle ? <button onClick={onTitle} aria-label={label("switch")}>{title}<span>⇄</span></button> : title}</h1>
    {sub && <p>{sub}</p>}
    {children}
  </header>;
}

export function Menu({ onClose, children, right }) {
  React.useEffect(() => {
    const close = event => {
      if (event.key === "Escape") { event.stopImmediatePropagation(); onClose(); }
    };
    window.addEventListener("keydown", close, true);
    return () => window.removeEventListener("keydown", close, true);
  }, [onClose]);
  return <div className="amr-shade" onClick={onClose}>
    <div className={"amr-menu" + (right ? " right" : "")} role="menu">{children}</div>
  </div>;
}

export function Chips({ entries, value, onChange, children }) {
  return <div className="amr-filters">
    <div className="amr-chips" ref={horizontalStrip}>
      {entries.map(([key, name]) => <button key={key} aria-pressed={key === value} onClick={() => onChange(key)}>{name}</button>)}
    </div>
    {children}
  </div>;
}

export function Portrait({ op }) {
  return <span className="amr-portrait" data-rarity={op.rarity}>
    {op.coverUrl ? <img src={op.coverUrl} alt="" loading="lazy" decoding="async" /> : op.name.slice(0, 1)}
  </span>;
}

const Operator = React.memo(function Operator({ op, open }) {
  return <button className="amr-operator" data-operator={op.name} onClick={() => open(op.name)}>
    <Portrait op={op} />
    {op.modCount > 0 && <b className={op.enabledCount ? "on" : ""}>{op.enabledCount ? op.enabledCount + "/" : ""}{op.modCount}</b>}
    {op.favorite && <i><Icon name="heart" size={13} /></i>}
    <span>{op.title}</span>
  </button>;
});

// Exact spacers for chunks outside the scrollport keep long inventories cheap
// (several thousand sound files) without changing the scroll extent.
function Chunk({ height, children }) {
  const ref = React.useRef(null);
  const [show, setShow] = React.useState(false);
  React.useEffect(() => {
    const observer = new IntersectionObserver(([entry]) => setShow(entry.isIntersecting), { scrollMargin: "550px 0px" });
    observer.observe(ref.current);
    return () => observer.disconnect();
  }, []);
  return <div ref={ref} style={{ height }}>{show && children()}</div>;
}
function Rows({ items, render }) {
  if (items.length < 32) return items.map(render);
  const chunks = [];
  for (let i = 0; i < items.length; i += 16) {
    const rows = items.slice(i, i + 16);
    chunks.push(<Chunk key={i} height={rows.length * 84}>{() => rows.map(render)}</Chunk>);
  }
  return chunks;
}

export function FileCover({ item, view }) {
  if (item.kind === "other" || item.key.startsWith("?")) {
    const mod = item.mods.find(m => m.enabled) || item.mods[0];
    return mod && <SubjectCover card={{ id: idOf(mod), mod, key: item.key, resources: mod.subjects }} />;
  }
  return <ItemCover item={item} />;
}

export function Categories() {
  const { data, view, push, openOperator, characters } = useLibrary();
  const category = view.category;
  const operator = category === "operators", story = category === "story";
  const [menu, setMenu] = React.useState("");
  const [query, setQuery] = React.useState(null);
  const [filter, setFilter] = React.useState("with");
  const [section, setSection] = React.useState("all");
  const list = data[category];
  const count = list.filter(entry => operator ? entry.modCount : entry.mods.length).length;
  const needle = normalizeSearchValue(React.useDeferredValue(query));
  const status = { with: "all", all: "game", on: "enabled", conflict: "overlap" }[filter];
  const groups = React.useMemo(() => {
    if (operator) return [{ id: "", rows: list.filter(op => (!needle || op.search.includes(needle)) &&
      (section === "all" || op.profession === section) && (filter === "all" || (filter === "with" && op.modCount) ||
      (filter === "on" && op.enabledCount) || (filter === "favorites" && op.favorite))) }];
    const rows = story ? storyListing(list, needle, section, status).stories : itemListing(list, needle, section, status).items;
    return [...Map.groupBy(rows, row => story ? row.kind : row.section)].map(([id, rows]) => ({ id, rows }));
  }, [list, operator, story, section, filter, status, needle]);
  const choices = operator ? classes : [...new Set(list.map(entry => story ? entry.kind : entry.section))];
  const groupName = id => operator ? label(id) : story ? kindName(id) : itemSectionName(id);
  const select = key => {
    if (key === category) return;
    view.select(key);
    setQuery(null);
    setFilter("with");
    setSection("all");
  };
  const summary = key => {
    const entries = data[key].filter(item => key === "operators" ? item.modCount : item.mods.length);
    const mods = key === "operators" ? entries.reduce((sum, op) => sum + op.modCount, 0) : new Set(entries.flatMap(entry => entry.mods.map(idOf))).size;
    return label(key === "operators" ? "operatorCount" : key === "story" ? "storyCount" : "itemCount", { count: entries.length, mods });
  };
  const row = entry => <button key={entry.id} className="amr-row amr-paper" data-entry={entry.id}
    onClick={() => push({ type: story ? "story" : "subject", id: entry.id, category })}>
    {story ? entry.bare ? <GameCover bundle={entry.coverKey} storyId={entry.id} albums={view.storyIndex.albums} /> :
      <SubjectCover card={entry.cover} storyId={entry.id} /> : <FileCover item={entry} view={view} />}
    <span className="amr-copy"><strong>{entry.title}</strong>
      <small>{story && entry.cg > 0 && <em>{label("cg", { count: entry.cg })}</em>}
        {story && entry.portraits > 0 && <em>{label("portraits", { count: entry.portraits })}</em>}
        {!entry.mods.length ? <em>{label("empty")}</em> : !story && <em>{label("count", { count: entry.mods.length })}</em>}
        {entry.overlap && <em className="warning">{label("conflict")}</em>}
      </small>
    </span>
  </button>;
  const loading = operator ? !characters : view.loading || !view.storyIndex.ready || !view.listingsReady;
  return <>
    <Header title={categoryName(category)} back={false} onTitle={() => setMenu("category")}
      sub={label(operator ? "operators" : story ? "stories" : "items", { count: list.length, modded: count })}
      actions={<Action title={label("search")} icon="search" active={query !== null} onClick={() => setQuery(query === null ? "" : null)} />}>
      {query !== null && <input type="search" autoFocus value={query} placeholder={t("arknights.categories.search")}
        onChange={event => setQuery(event.target.value)} onKeyDown={e => { if (e.key === "Escape") { e.stopPropagation(); setQuery(null); } }} />}
      <Chips entries={["with", "all", "on", operator ? "favorites" : "conflict"].map(key => [key, label(key)])}
        value={filter} onChange={setFilter}>
        <button className="amr-sort" onClick={() => setMenu("section")}><Icon name="filter" size={16} />
          {section === "all" ? label(operator ? "profession" : "type") : groupName(section)}<Icon name="chevron-down" size={15} /></button>
      </Chips>
    </Header>
    <div className="amr-scroll" key={[category, filter, section, needle].join("/")}>
      {!groups.some(group => group.rows.length) && <p className="amr-empty">{view.error || (loading ? t("common.status.loading") : t("characters.search.noMatches"))}</p>}
      {groups.map(group => operator ? <div key="grid" className="amr-grid">
        {group.rows.map(op => <Operator key={op.name} op={op} open={openOperator} />)}
      </div> : <section key={group.id}><h2>{groupName(group.id)}</h2><Rows items={group.rows} render={row} /></section>)}
    </div>
    {menu && <Menu right={menu === "section"} onClose={() => setMenu("")}>
      {(menu === "category" ? sections : ["all", ...choices]).map(key => {
        const chosen = key === (menu === "category" ? category : section);
        return <button key={key} role="menuitemradio" data-option={key} aria-checked={chosen}
          onClick={() => menu === "category" ? select(key) : setSection(key)}>
          <span>{menu === "category" ? categoryName(key) : key === "all" ? label("all") : groupName(key)}
            {menu === "category" && <small>{summary(key)}</small>}
          </span>{chosen && <Icon name="check" size={21} />}</button>;
      })}
    </Menu>}
  </>;
}
