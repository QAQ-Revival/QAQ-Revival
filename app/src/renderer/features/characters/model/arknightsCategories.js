import { normalizeSearchValue } from "./characterHelpers.js";
import { t } from "../../../../shared/i18n/index.mjs";
import { isNameCard } from "../../../../shared/arknights-art.mjs";
import { fileCategory, listedName } from "../../arknights/listed.js";

// "all" is all installed packages (including disabled ones), "game" also
// shows unmodified resources. Inspect the inventory before search and filters.
export function installedTabs(mods, characters) {
  const tabs = new Set();
  if (characters.some(character => character.modCount && isOperator(character))) tabs.add("operators");
  for (const mod of mods || []) {
    for (const subject of mod.subjects) {
      tabs.add(fileCategory(subject.key || "?", subject.category));
    }
  }
  if (tabs.size || mods?.length) tabs.add("all");
  return tabs;
}

// Every category is offered, with or without Mods: an empty one shows what is still to be made.
export const categories = ["all", "operators", "story", "namecards", "interface", "audio", "other"];

// The library index files name cards with the rest of the interface. Here they are a category of
// their own, as the game lists them.
export function withCategories(mods) {
  return mods.map(mod => mod.subjects.some(subject => subject.category === "interface" && isNameCard(subject.key))
    ? { ...mod, subjects: mod.subjects.map(subject => subject.category === "interface" && isNameCard(subject.key) ? { ...subject, category: "namecards" } : subject) }
    : mod);
}
const pathOrder = new Intl.Collator("en", { numeric: true });
const titleOrder = new Intl.Collator("zh", { numeric: true });

export function isOperator(character) {
  return !/^char_\d+_/i.test(character.name) &&
    (character.searchTerms || []).some(term => /^char_\d+_[a-z0-9]+$/i.test(term));
}

// One position for the current selection. The grid and the rail can both
// select a category, while opening a Mod keeps the same selection alive.
export function createCategorySelection(category) {
  let top = 0;
  return {
    category, section: "all", status: "game", sort: "common", query: "",
    trackGridScroll(grid, ready, filtersChanged, showScrollTop) {
      if (filtersChanged) top = 0;
      grid.scrollTop = ready ? top : 0;
      showScrollTop(grid.scrollTop > 300);
      if (!ready) return;
      const save = () => {
        top = grid.scrollTop;
        showScrollTop(top > 300);
      };
      grid.addEventListener("scroll", save, { passive: true });
      return () => grid.removeEventListener("scroll", save);
    },
  };
}

// `names`: the game's own names of the things it lists whole, where it has them.
export function subjectName(key, category, operators, ref = {}, names) {
  // A mark such as [uc] belongs to the file, not to the name of what it holds.
  const stem = key.split("/").at(-1).replace(/^\?/, "").replace(/\.[^.]+$/, "").replace(/^\[[a-z]+\]/i, "");
  if (category === "cg") {
    const number = stem.match(/^(?:pic_rogue_\d+_|\d+_(?:i|mini))(\d+)(?:_(\d+))?$/);
    if (number) return "CG " + number[1] + (number[2] ? " · " + number[2] : "");
    const atlas = stem.match(/^(?:avg_img|asp)_(\d+)_(\d+)$/);
    if (atlas) return t("arknights.stories.atlas", { number: atlas[1], part: Number(atlas[2]) + 1 });
    return stem;
  }
  if (category !== "story") return listedName(names, key) || stem;
  const known = operators.get(ref.operatorId);
  if (known) {
    const variant = stem.match(/_(\d+)$/)?.[1];
    return variant ? known + " " + variant : known;
  }
  const npc = stem.match(/^avg_npc_(\d+)(?:_(\d+))?/);
  if (npc) return "NPC " + npc[1] + (npc[2] ? " · " + npc[2] : "");
  if (stem === "char_empty") return t("arknights.categories.blank");
  const portrait = stem.match(/^(?:avg(?:new)?_(?:char_)?|char_)(\d+_[a-z0-9]+)(?:_(\d+))?/);
  const name = portrait && operators.get("char_" + portrait[1]);
  if (name) return name + (portrait[2] ? " " + portrait[2] : "");
  if (portrait) return t("arknights.stories.person", { number: portrait[1].split("_")[0] }) + (portrait[2] ? " · " + portrait[2] : "");
  return stem;
}

function sectionOf(category, mod, resources, operators) {
  if (category === "story") {
    const people = new Set();
    for (const resource of resources) {
      const id = resource.key.match(/(?:^|\/)(?:avg(?:new)?_(?:char_)?|char_)(\d+_[a-z0-9]+)/)?.[1];
      if (id && operators.has("char_" + id)) people.add(id);
    }
    if (people.size > 1 || /合集|·卷\d+/.test(mod.modName)) return "collections";
    if (people.size || [...operators.values()].includes(mod.characterName)) return "operators";
    return "npcs";
  }
  if (category === "cg") {
    if (/合集|·卷\d+/.test(mod.modName)) return "collections";
    if (resources.every(item => /^avg\/(?:bg|backgrounds)\//.test(item.key))) return "backgrounds";
    return "albums";
  }
  return category;
}

// The package name remains the identity for toggles, conflicts and presets.
// Trim importer boilerplate for display only. A user-supplied title wins.
function cardName(mod, category, titles) {
  if (mod.displayName) return mod.displayName;
  const name = mod.importDisplayName || mod.modName;
  if (mod.importDisplayName && category === "cg" && /^(?:剧情\s*CG\s*·\s*)?图集\s*\d+$/i.test(name) && titles.length) {
    const [first, next] = titles;
    // Shared backgrounds are reused across stories. Never promote a tied
    // or minor reference to the name of the entire album.
    if (!next || first[1] >= next[1] * 2) return first[0];
  }
  return name;
}

export function groupSubjects(mods, category, characters, query, titles = {}, section = "all", status = "all", conflicts = {}, names) {
  const operators = new Map();
  for (const character of characters) {
    if (!isOperator(character)) continue;
    for (const term of character.searchTerms || []) {
      if (/^char_\d+_/i.test(term)) operators.set(term.toLowerCase(), character.name);
    }
  }
  const groups = new Map();
  const cards = [];
  const search = normalizeSearchValue(query);
  for (const mod of mods) {
    const { characterName, modName } = mod;
    const id = characterName + "/" + modName;
    const bundles = new Map();
    for (const bundle of mod.bundles || []) {
      const path = bundle.bundle || bundle.key;
      if (!bundles.has(path)) bundles.set(path, []);
      bundles.get(path).push(bundle);
    }
    const resources = [];
    const scores = new Map();
    for (const subject of mod.subjects) {
      if (category !== "all" && subject.category !== category) continue;
      const key = subject.key || "?" + id;
      const group = groups.get(key) || {
        key, name: subject.key ? subjectName(key, subject.category, operators, subject, names) : modName,
        operatorId: subject.operatorId, portraitId: subject.portraitId,
        path: (subject.key || "").replace(/^\?/, ""), mods: new Map(), enabled: 0,
      };
      if (group.mods.has(id)) continue;
      group.mods.set(id, mod);
      if (bundles.get(key)?.some(item => item.enabled) ?? mod.enabled) group.enabled++;
      groups.set(key, group);
      resources.push(group);
      for (const [title, count] of Object.entries(titles[key] || {})) scores.set(title, (scores.get(title) || 0) + count);
    }
    if (!resources.length) continue;
    const ranked = [...scores].sort((a, b) => b[1] - a[1] || titleOrder.compare(a[0], b[0]));
    const family = category === "all" ? categories.find(id => mod.subjects.some(subject => subject.category === id || id === "story" && subject.category === "cg")) : category;
    const title = cardName(mod, family, ranked);
    const matching = !search || [id, title, mod.collectionName].some(value => normalizeSearchValue(value).includes(search)) ? resources :
      resources.filter(item => [item.name, item.key, item.portraitId, item.operatorId, ...Object.keys(titles[item.key] || {})]
        .some(value => normalizeSearchValue(value).includes(search)));
    if (!matching.length) continue;
    const group = category === "all" ? family : sectionOf(category, mod, resources, operators);
    // The detail panel and its bulk switch operate on matching resources.
    // Keep mod.bundles unchanged to identify the full package.
    const selected = matching.flatMap(item => {
      const chapter = Object.keys(titles[item.key] || {})[0];
      const name = item.name.replace(/^\d+_i(\d+)(?:_(\d+))?$/i, (_, image, variant) => "CG " + image + (variant ? " · " + variant : ""));
      return (bundles.get(item.key) || []).map(bundle => ({ ...bundle, name: chapter && chapter !== title ? chapter + " · " + name : name, conflict: conflicts[bundle.key]?.includes(id) }));
    }).sort((a, b) => pathOrder.compare(a.key, b.key));
    const active = selected.filter(bundle => bundle.enabled).length;
    cards.push({ id, mod, title, group, resources: matching, bundles: selected, active, key: matching[0].key,
      state: selected.length ? !active ? "disabled" : active === selected.length ? "enabled" : "partial" : mod.enabled ? "enabled" : "disabled" });
  }
  // Calculate overlaps from the whole category, independent of the current
  // search. Filtering out a competing Mod must not hide the warning.
  for (const group of groups.values()) group.mods = [...group.mods.values()];
  const labels = new Map();
  for (const card of cards) {
    card.overlap = card.bundles.some(bundle => bundle.conflict);
    labels.set(card.title, (labels.get(card.title) || 0) + 1);
  }
  for (const card of cards) {
    if (labels.get(card.title) > 1) {
      const album = card.mod.modName.match(/图集\s*\d+/)?.[0];
      card.subtitle = album && album !== card.title ? album : card.mod.characterName;
    }
  }
  const byGroup = new Map();
  for (const card of cards) byGroup.set(card.group, (byGroup.get(card.group) || 0) + 1);
  const order = category === "all" ? categories : ["operators", "npcs", "albums", "backgrounds", "collections"];
  const sections = [...byGroup].sort(([a], [b]) => order.indexOf(a) - order.indexOf(b));
  const filtered = cards.filter(card => (section === "all" || card.group === section) &&
    (status === "all" || status === "game" || (status === "overlap" ? card.overlap : card.state === status)));
  filtered.sort((a, b) => order.indexOf(a.group) - order.indexOf(b.group) || titleOrder.compare(a.title, b.title) || pathOrder.compare(a.id, b.id));
  const subjects = [...new Set(filtered.flatMap(card => card.resources))];
  subjects.sort((a, b) => b.enabled - a.enabled || pathOrder.compare(a.key, b.key));
  return { subjects, cards: filtered, sections, modCount: filtered.length };
}

export function subjectTarget({ characterName, modName }) {
  return { gameId: "arknights", characterName, modName };
}
