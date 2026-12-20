import { t } from "../../../../shared/i18n/index.mjs";
import { LISTED, listedName } from "../../arknights/listed.js";
import { normalizeSearchValue } from "./characterHelpers.js";

// The categories whose things are listed one by one, as a story or an operator is: every name card,
// every home theme and background, every piece of music and every sound the game has, and the
// rest of each category that only Mods hold. Each category is split into its kinds, in this order.
export const ITEM_SECTIONS = {
  namecards: ["namecards"],
  interface: ["themes", "homeBackgrounds", "portraitsUI", "ui"],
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
export const itemListedKind = section => SOURCE[section] || "";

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
export function categoryItems({ category, listings = {}, mods = [], names }) {
  const categories = category === "all" ? Object.keys(ITEM_SECTIONS) : itemCategory(category) ? [category] : [];
  const items = new Map();
  const item = (key, kind) => {
    const id = key.toLowerCase();
    if (!items.has(id)) {
      const section = itemSection(id, kind);
      const title = listedName(names, id) || stem(id);
      items.set(id, { id: itemId(id), key: id, kind, section, title, mods: [], search: [title, stem(id), id] });
    }
    return items.get(id);
  };
  for (const kind of categories) {
    for (const section of ITEM_SECTIONS[kind]) {
      const source = SOURCE[section];
      if (!source) continue;
      for (const key of listings[source] || []) if (itemSection(key.toLowerCase(), kind) === section) item(key, kind);
    }
  }
  for (const mod of mods) {
    for (const subject of mod.subjects || []) {
      if (!subject.key || subject.key.startsWith("?") || !categories.includes(subject.category)) continue;
      const entry = item(subject.key, subject.category);
      if (!entry.mods.includes(mod)) entry.mods.push(mod);
    }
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
  return [...items.values()].sort((a, b) => categories.indexOf(a.kind) - categories.indexOf(b.kind) || rank(a) - rank(b) ||
    Number(b.bare === false) - Number(a.bare === false) || order.compare(a.title, b.title));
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
    mods: entry.mods.map(mod => ({ ...mod, subjects: mod.subjects.filter(subject => (subject.key || "").toLowerCase() === entry.key) })),
  };
}
