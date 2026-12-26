import { t } from "../../../../shared/i18n/index.mjs";
import { normalizeSearchValue } from "./characterHelpers.js";
import { isOperator, subjectName } from "./arknightsCategories.js";

const kinds = ["main", "activity", "rogue", "record", "other"];
const order = new Intl.Collator("en", { numeric: true });
const isStory = subject => subject.category === "story" || subject.category === "cg";
const modId = mod => mod.characterName + "/" + mod.modName;

export function compareStories(a, b) {
  return kinds.indexOf(a.kind) - kinds.indexOf(b.kind) ||
    (a.order ?? Infinity) - (b.order ?? Infinity) || order.compare(a.id, b.id);
}

export function operatorNames(characters = []) {
  const result = {};
  for (const character of characters) if (isOperator(character)) {
    for (const term of character.searchTerms) if (/^char_\d+_[a-z0-9]+$/i.test(term)) result[term.toLowerCase()] = character.name;
  }
  return result;
}

// The initial catalogue joins the already-read library. Newly imported Mods
// can carry more recent, target-specific references on their subjects.
export function storyIndexFor(mods, catalogue) {
  const { stories = {}, refs = {}, modRefs = {}, albums = {}, names = {} } = catalogue || {};
  const perMod = { ...modRefs };
  for (const mod of mods) {
    const id = modId(mod);
    let current;
    for (const subject of mod.subjects) {
      if (!isStory(subject) || !Array.isArray(subject.storyIds)) continue;
      current ||= {};
      current[subject.key] = subject;
    }
    if (current) perMod[id] = current;
  }
  return { stories, refs, modRefs: perMod, albums, names, mods, ready: !!catalogue };
}

function matchesStatus(entry, status) {
  if (status === "enabled") return entry.state !== "disabled" && entry.state !== "none";
  // "game" is everything the game has; "all" is everything a Mod touches.
  return status === "all" || status === "game" || entry.state === status;
}

// What the game shows in each story, counted once per catalogue: its pictures, its
// portraits, cover and the ordered keys needed when opening the story.
const counted = new WeakMap();
function storyCounts(index) {
  const owner = index.stories || index;
  const saved = counted.get(owner);
  if (saved && saved.albums === index.albums && saved.refs === index.refs) return saved.counts;
  const counts = new Map();
  const rank = key => key.startsWith("avg/characters/") ? 1 : /\/avg_img_ep_\d+\.ab/.test(key) ? 2 : /^avg\/(?:bg|backgrounds)\/|::bg_/.test(key) ? 3 : 4;
  const add = (id, key) => {
    if (!counts.has(id)) counts.set(id, { cg: 0, portraits: 0, cover: "", rank: 0, keys: [] });
    const entry = counts.get(id);
    entry.keys.push(key);
    if (key.startsWith("avg/characters/")) entry.portraits++;
    else entry.cg++;
    if (rank(key) > entry.rank) Object.assign(entry, { cover: key, rank: rank(key) });
  };
  for (const [key, images] of Object.entries(index.albums || {})) {
    // A picture of an album stands for the story by its own key, as its part does.
    const album = /^avg\/(?:imgs|bg)\//.test(key);
    for (const [picture, ids] of Object.entries(images)) for (const id of ids) add(id, album ? key + "::picture::" + picture : key);
  }
  for (const [key, ref] of Object.entries(index.refs || {})) if (!index.albums?.[key]) for (const id of ref.storyIds || []) add(id, key);
  counted.set(owner, { albums: index.albums, refs: index.refs, counts });
  return counts;
}

export function storyPartKeys(index, id) {
  return index && id !== "unassigned" ? storyCounts(index).get(id)?.keys || [] : [];
}

// A story no Mod touches yet: listed so that what is still to be made can be seen, and opened
// by part to look at what the game has for it.
export function bareStory(index, id) {
  const story = index?.stories?.[id];
  if (!story) return null;
  const count = storyCounts(index).get(id) || { cg: 0, portraits: 0, cover: "" };
  return {
    id, title: story.title, kind: kinds.includes(story.kind) ? story.kind : "other", order: story.order ?? Infinity,
    mods: [], cg: count.cg, portraits: count.portraits, enabled: 0, state: "none", bare: true, coverKey: count.cover,
    search: [story.title, id].map(normalizeSearchValue).join("\n"),
  };
}

// Stories are alternate views over the same Mod and selection keys. One
// atlas can have a different set of stories for each Mod's changed targets.
export function buildStoryGroups(index, characters, everything = false) {
  const operators = new Map(Object.entries(operatorNames(characters)));
  const groups = new Map();
  for (const mod of index.mods) {
    const id = modId(mod);
    const files = new Map();
    const parts = new Map();
    for (const part of mod.bundles || []) {
      const key = part.bundle || part.key;
      if (!parts.has(key)) parts.set(key, []);
      parts.get(key).push(part);
    }
    for (const subject of mod.subjects) {
      if (!isStory(subject)) continue;
      const { key, category } = subject;
      const ref = index.modRefs[id]?.[key] ?? index.refs[key] ?? subject;
      const ids = ref.storyIds?.filter(story => index.stories[story]) || [];
      const file = { ...ref, key, category };
      const name = subjectName(key, category, operators, file);
      const terms = [name, key, ref.portraitId, ref.operatorId, operators.get(ref.operatorId)];
      for (const story of ids.length ? ids : ["unassigned"]) {
        if (!files.has(story)) files.set(story, new Map());
        files.get(story).set(key, { file, terms, units: parts.get(key) });
      }
    }
    for (const [storyId, entries] of files) {
      const story = index.stories[storyId];
      const group = groups.get(storyId) || {
        id: storyId, title: story?.title || t("arknights.stories.unassigned"),
        kind: kinds.includes(story?.kind) ? story.kind : "other", order: story?.order ?? Infinity,
        mods: [], cg: 0, portraits: 0, enabled: 0, terms: [],
      };
      const subjects = [];
      let any = false, all = true, cg = false, portrait = false;
      for (const { file, terms, units } of entries.values()) {
        subjects.push(file);
        group.terms.push(...terms);
        if (file.category === "cg") cg = true;
        else portrait = true;
        if (units?.length) {
          any ||= units.some(unit => unit.enabled);
          all &&= units.every(unit => unit.enabled);
        } else {
          any ||= mod.enabled;
          all &&= mod.enabled;
        }
      }
      const member = { ...mod, subjects };
      group.mods.push(member);
      group.terms.push(id, mod.displayName, mod.packageName);
      if (cg) group.cg++;
      if (portrait) group.portraits++;
      if (any) group.enabled++;
      if (!all) group.inactive = true;
      // The episode title AB is shared across many chapters. Prefer a
      // scene specific to this story, then a portrait over generic titles.
      for (const file of subjects) {
        const scene = file.category === "cg" && !/\/avg_img_ep_\d+\.ab$/i.test(file.key);
        const rank = (scene ? 4 : file.category === "story" ? 2 : 0) +
          1 / (file.storyIds?.length || 1) + (any ? 0.001 : 0);
        if (!group.cover || rank > group.cover.rank) group.cover = { id, mod, key: file.key, resources: subjects, rank };
      }
      groups.set(storyId, group);
    }
  }
  for (const group of groups.values()) {
    group.state = !group.enabled ? "disabled" : group.inactive ? "partial" : "enabled";
    group.search = [...new Set([group.title, group.id, ...group.terms])].map(normalizeSearchValue).join("\n");
    delete group.terms;
  }
  if (everything) for (const id of Object.keys(index.stories || {})) if (!groups.has(id)) groups.set(id, bareStory(index, id));
  return [...groups.values()].sort(compareStories);
}

export function storyListing(groups, query, section = "all", status = "all") {
  const search = normalizeSearchValue(query);
  const exact = search && groups.filter(group => [group.title, group.id].some(term => normalizeSearchValue(term) === search));
  // A package named for one event can also replace a shared portrait in
  // unrelated chapters. An exact event query should open just that event.
  const matches = (exact?.length ? exact : groups).filter(group => (!search || group.search.includes(search)) && matchesStatus(group, status));
  const sections = [];
  for (const kind of kinds) {
    const count = matches.filter(group => group.kind === kind).length;
    if (count) sections.push([kind, count]);
  }
  const stories = matches.filter(group => section === "all" || section === group.kind);
  const packages = new Map();
  for (const group of stories) for (const mod of group.mods) packages.set(modId(mod), mod);
  return { stories, sections, packages, modCount: packages.size };
}

// The page of one story. Its parts come from the catalogue (features/arknights/parts.js).
export function storyDetail(story) {
  return { story, modCount: story.mods.length };
}
