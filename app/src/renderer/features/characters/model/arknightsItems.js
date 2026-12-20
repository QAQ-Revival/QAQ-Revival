import { t } from "../../../../shared/i18n/index.mjs";
import { LISTED, listedName, fileCategory, OTHER_SECTIONS, otherSection } from "../../arknights/listed.js";
import { normalizeSearchValue } from "./characterHelpers.js";

// The categories whose things are listed one by one, as a story or an operator is: every name card,
// every home theme and background, every piece of music and every sound the game has, and the
// rest of each category that only Mods hold. Each category is split into its kinds, in this order.
export const ITEM_SECTIONS = {
  namecards: ["namecards"],
  interface: ["themes", "homeBackgrounds", "portraitsUI", "ui"],
  other: OTHER_SECTIONS,
  audio: ["music", "storySounds", "operatorSounds", "enemySounds", "activitySounds", "generalSounds", "voice"],
};
// The game's own list each kind is taken from; the kinds without one are what Mods hold.
const SOURCE = {
  namecards: "namecards", themes: "themes", homeBackgrounds: "homeBackgrounds", music: "music",
  storySounds: "sounds", operatorSounds: "sounds", enemySounds: "sounds", activitySounds: "sounds", generalSounds: "sounds",
};
const SOUNDS = new Set(LISTED.sounds.sections);

export const itemCategory = category => Object.hasOwn(ITEM_SECTIONS, category);
export const listedKinds = category => [...new Set((category === "all" ? Object.values(ITEM_SECTIONS).flat() : ITEM_SECTIONS[category] || [])
  .map(section => SOURCE[section]).filter(Boolean))];
// The page of one thing keeps its id: "item:" and its logical path.
export const itemId = key => "item:" + key;
export const itemKey = id => typeof id === "string" && id.startsWith("item:") ? id.slice(5) : "";

export function itemSectionName(section) {
  if (SOUNDS.has(section)) return t("arknights.parts.sections." + section);
  return t("arknights.categories.groups." + section);
}

// Which kind a file belongs to, by where the game keeps it.
export function itemSection(key, category) {
  if (category === "other") return otherSection(key);
  if (category === "namecards" || key.includes("/namecardskin/")) return "namecards";
  if (category === "interface") {
    if (key.startsWith("arts/ui/hometheme/")) return "themes";
    if (key.startsWith("arts/ui/homebackground/")) return "homeBackgrounds";
    return /char(?:portraits|avatars)|spritepack\/(?:portraits|avatars)/.test(key) ? "portraitsUI" : "ui";
  }
  if (category === "audio") {
    if (key.startsWith(LISTED.music.prefix) || /(?:^|\/)(?:bgm|music)[/_.]/.test(key)) return "music";
    if (/(?:^|\/)voice(?:_\w+)?\//.test(key)) return "voice";
    return LISTED.sounds.sectionOf(key);
  }
  return "";
}

// The listed kind a section's things open by part with, if the game lists them all.
export const itemListedKind = section => SOURCE[section] || (OTHER_SECTIONS.includes(section) ? "other" : "");

const stem = key => key.split("/").at(-1).replace(/\.ab$/i, "").replace(/^\[[a-z]+\]/i, "");

// Whether a Mod gives this file now: it is switched on and, where it can switch parts, this one.
function gives(mod, key) {
  if (!mod.enabled) return false;
  const groups = (mod.bundles || []).filter(group => (group.bundle || group.key || "").toLowerCase() === key);
  return !groups.length || groups.some(group => group.enabled);
}

// `listings`: the game's files of each listed kind (LISTED ids), `mods` the library as the overview
// has it, `names` the game's names. Returns every thing of the category, the ones no Mod holds
// included; the caller filters by status.
export function categoryItems({ category, listings = {}, mods = [], names, refs }) {
  const categories = category === "all" ? Object.keys(ITEM_SECTIONS) : itemCategory(category) ? [category] : [];
  const items = new Map();
  const item = (key, kind, fallback) => {
    const id = key.toLowerCase();
    if (!items.has(id)) {
      const section = itemSection(id, kind);
      const title = listedName(names, id) || fallback || stem(id);
      items.set(id, { id: itemId(id), key: id, kind, section, title, mods: [], search: [title, stem(id), id, names?.members?.[id]?.join(" ")] });
    }
    return items.get(id);
  };
  for (const mod of mods) {
    for (const subject of mod.subjects || []) {
      const key = subject.key || "?" + mod.characterName + "/" + mod.modName;
      const kind = fileCategory(key, subject.category, refs);
      if (!categories.includes(kind)) continue;
      const entry = item(key, kind, !subject.key && (mod.displayName || mod.modName));
      if (!entry.mods.includes(mod)) entry.mods.push(mod);
    }
  }
  // One read of the game's manifest also covers future folders and resources
  // for which there is no Mod yet. Keep each physical bundle in one section.
  if (!listings.prepared) for (const keys of Object.values(listings)) for (const key of keys) {
    const kind = fileCategory(key, undefined, refs);
    if (categories.includes(kind)) item(key, kind);
  }
  for (const entry of items.values()) {
    entry.enabled = entry.mods.filter(mod => gives(mod, entry.key)).length;
    entry.bare = !entry.mods.length;
    entry.state = entry.bare ? "none" : !entry.enabled ? "disabled" : entry.enabled === entry.mods.length ? "enabled" : "partial";
    entry.overlap = entry.enabled > 1;
    entry.search = normalizeSearchValue([...entry.search, ...entry.mods.flatMap(mod => [mod.modName, mod.displayName, mod.importDisplayName])].filter(Boolean).join("\n"));
  }
  const order = new Intl.Collator("zh", { numeric: true });
  const rank = entry => ITEM_SECTIONS[entry.kind].indexOf(entry.section);
  // What has a Mod first within its kind, then by name.
  const rows = [...items.values()].sort((a, b) => categories.indexOf(a.kind) - categories.indexOf(b.kind) || rank(a) - rank(b) ||
    Number(b.bare === false) - Number(a.bare === false) || order.compare(a.title, b.title));
  for (const entry of listings.prepared || []) if (categories.includes(entry.kind) && !items.has(entry.key)) rows.push(entry);
  return rows;
}

function matchesStatus(entry, status) {
  if (status === "game") return true;
  if (entry.bare) return false;
  if (status === "overlap") return entry.overlap;
  if (status === "enabled") return entry.state !== "disabled";
  return status === "all" || entry.state === status;
}

export function itemListing(items, query, section = "all", status = "all") {
  const search = normalizeSearchValue(query);
  const matches = items.filter(entry => (!search || entry.search.includes(search)) && matchesStatus(entry, status));
  const counts = new Map();
  for (const entry of matches) counts.set(entry.section, (counts.get(entry.section) || 0) + 1);
  const sections = Object.values(ITEM_SECTIONS).flat().filter(id => counts.has(id)).map(id => [id, counts.get(id)]);
  const shown = matches.filter(entry => section === "all" || entry.section === section);
  const packages = new Map();
  for (const entry of shown) for (const mod of entry.mods) packages.set(mod.characterName + "/" + mod.modName, mod);
  return { items: shown, itemSections: sections, packages };
}

// The page of one thing lists the Mods that hold it, each for that thing alone.
export function itemGroup(entry) {
  return {
    id: entry.id, kind: entry.kind, title: entry.title, item: entry,
    mods: entry.mods.map(mod => ({ ...mod, subjects: mod.subjects
      .filter(subject => (subject.key || "?" + mod.characterName + "/" + mod.modName).toLowerCase() === entry.key)
      .map(subject => ({ ...subject, category: entry.kind })) })),
  };
}

const USAGE_KEY = "qaqr.arknights.recentSubjects";
function recentSubjects() {
  try {
    const ids = JSON.parse(localStorage.getItem(USAGE_KEY));
    if (Array.isArray(ids)) return ids;
  } catch { /* Storage can be unavailable. */ }
  return [];
}

export function rememberSubject(id) {
  if (!id) return;
  try {
    localStorage.setItem(USAGE_KEY, JSON.stringify([id, ...recentSubjects().filter(key => key !== id)].slice(0, 200)));
  } catch { /* Browsing still works without saved history. */ }
}

// Like the operator grid, "common" uses the last visit, with the existing
// catalogue order as a stable tie breaker. Installed items always come first.
export function orderSubjects(rows, sort = "common", recent = recentSubjects()) {
  const rank = new Map(recent.map((id, i) => [id, recent.length - i]));
  const order = new Intl.Collator("zh", { numeric: true });
  const count = row => row.mods.length;
  return rows.sort((a, b) => Number(!count(a)) - Number(!count(b)) ||
    (sort === "name" ? order.compare(a.title, b.title) :
      sort === "modCount" ? count(b) - count(a) : (rank.get(b.id) || 0) - (rank.get(a.id) || 0)));
}
