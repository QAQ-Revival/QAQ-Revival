import { t } from "../../../shared/i18n/index.mjs";
import { imageStories } from "../../../shared/arknights-art.mjs";
import { subjectName } from "../characters/model/arknightsCategories.js";
import { resourceParts } from "./modLibrary.js";

// A part is what the game shows as one thing: an outfit's artwork, its battle
// model, its base model, its animated artwork, or a whole bundle such as a
// story portrait. Its key is the one the switches already use, so every Mod
// that replaces the part is one version of it and the game's own is another.
const ROLES = ["illustration", "dynamic", "battle", "base"];
const order = new Intl.Collator("en", { numeric: true });
const bundleOf = key => key.split("::", 1)[0];
const bare = skin => /^char_\d+_[a-z0-9]+$/.test(skin);
const normalized = value => value.toLowerCase().replace(/[@#]/g, "_");
export const modTitle = mod => mod.displayName || mod.importDisplayName || mod.name || mod.modName;

// Enabled Mods are laid over the game in the order of their folders, operator
// then Mod name, so of several on one part the last is the one the game shows.
export function settle(entry) {
  entry.active = entry.versions.filter(version => version.enabled);
  entry.conflict = entry.active.length > 1 || entry.active.some(version => version.conflict);
  entry.effective = [...entry.active].sort((a, b) => a.id.localeCompare(b.id, "zh-CN")).at(-1) || null;
}

function family(bundle) {
  if (bundle.startsWith("audio/")) return "voice";
  if (bundle.startsWith("avg/characters/")) return "story";
  if (/^avg\/(?:imgs|images|bg|backgrounds)\//.test(bundle)) return "cg";
  return "other";
}

function describe(key) {
  const [bundle, role, outfit] = key.split("::");
  if (!role) return { key, bundle, kind: family(bundle), skin: "" };
  // The default look's artwork is one part per elite stage, named in its key.
  const staged = role === "illustration" && /^(char_\d+_[a-z0-9]+)_(1\+?|2)$/.exec(outfit);
  return staged ? { key, bundle, kind: role, skin: staged[1], stage: staged[2] } : { key, bundle, kind: role, skin: outfit };
}

// Whole bundles are named after what they show. The number at the end of a
// portrait's file is the only thing that tells an operator's portraits apart.
function bundleTitle(part) {
  const stem = part.bundle.split("/").at(-1).replace(/\.ab$/, "").replace(/^\[uc\]/, "");
  if (part.kind !== "story") return stem;
  const npc = stem.match(/^avg_npc_(\d+)(?:_(\d+))?$/);
  if (npc) return "NPC " + npc[1] + (npc[2] ? " · " + npc[2] : "");
  const number = stem.match(/_(\d+)$/)?.[1];
  return t("arknights.parts.portrait", { number: number || "1" }) +
    (stem.startsWith("avgnew_") ? " · " + t("arknights.parts.renewed") : "");
}

// `index` is the game's own listing for the operator (null while it loads or
// when the game cannot be read), `mods` the operator's Mods as the Mod list
// has them, `sections` the operator's outfits in the game's order.
export function operatorParts({ index, mods = [], sections = [], characterName = "" }) {
  const parts = new Map();
  const part = key => {
    if (!parts.has(key)) parts.set(key, { ...describe(key), items: [], versions: [] });
    return parts.get(key);
  };
  for (const item of index?.items || []) {
    const key = index.partKeys?.[item.id];
    // Voices cannot be replaced on PC. They stay with the game's own resources.
    if (!key || (item.bundleObject && item.type !== "Sprite") || family(bundleOf(key)) === "voice") continue;
    part(key).items.push(item);
  }
  // An item the game could not put under an outfit leaves its bundle as a
  // part of its own. Beside the outfit's parts it would only repeat them.
  const split = new Set([...parts.values()].filter(entry => ROLES.includes(entry.kind)).map(entry => entry.bundle));
  for (const [key, entry] of parts) if (!ROLES.includes(entry.kind) && split.has(entry.bundle)) parts.delete(key);

  const whole = [];
  for (const mod of mods) {
    const groups = mod.arknightsScope?.bundles || mod.bundles || [];
    const owner = { characterName: mod.characterName || characterName, modName: mod.name || mod.modName };
    let loose = !groups.length;
    for (const group of resourceParts(groups, sections, mod.conflicts || [])) {
      // A Mod's own split part is listed even where the game's listing is
      // missing. A bundle it holds whole is a part only as a story portrait:
      // an outfit bundle that could not be split stays with the whole Mod.
      if (!parts.has(group.key) && group.kind === "bundle" && family(group.bundle) !== "story") {
        loose = true;
        continue;
      }
      part(group.key).versions.push({ id: owner.characterName + "/" + owner.modName, owner, mod, group, enabled: !!group.enabled, conflict: !!group.conflict });
    }
    // A Mod filed elsewhere is listed for the portraits it holds of this operator, and only for them.
    if (loose && !mod.elsewhere) whole.push(mod);
  }

  const outfits = new Map();
  for (const entry of parts.values()) {
    const [named] = resourceParts([{ key: entry.key, bundle: entry.bundle, kind: entry.kind, skin: entry.skin, stage: entry.stage }], sections);
    const outfit = ROLES.includes(entry.kind) ? "outfit:" + entry.skin : entry.kind;
    entry.title = named.name || bundleTitle(entry);
    entry.owner = ROLES.includes(entry.kind) ? named.group : t("arknights.parts.sections." + entry.kind);
    entry.versions.sort((a, b) => Number(b.enabled) - Number(a.enabled) || order.compare(modTitle(a.mod), modTitle(b.mod)));
    settle(entry);
    if (!outfits.has(outfit)) outfits.set(outfit, { id: outfit, title: entry.owner, skin: entry.skin, kind: entry.kind, parts: [] });
    outfits.get(outfit).parts.push(entry);
  }
  // The default look first, then the outfits as the game lists them, then
  // what belongs to no outfit.
  const rank = section => {
    if (!ROLES.includes(section.kind)) return 100000 + ["story", "cg", "other"].indexOf(section.kind);
    if (bare(section.skin)) return -1;
    const at = sections.findIndex(item => item.aliases?.some(alias => normalized(alias) === normalized(section.skin)));
    return at < 0 ? 99999 : at;
  };
  const list = [...outfits.values()].sort((a, b) => rank(a) - rank(b) || order.compare(a.title, b.title));
  for (const section of list) {
    section.parts.sort((a, b) => ROLES.indexOf(a.kind) - ROLES.indexOf(b.kind) || order.compare(a.key, b.key));
    section.modded = section.parts.filter(entry => entry.active.length).length;
  }
  const all = list.flatMap(section => section.parts);
  return { sections: list, parts: all, whole, conflicts: all.filter(entry => entry.conflict).length };
}

// A story by part: every picture album, background and portrait the game
// shows in it, taken from the game's own story catalogue, so a part without a
// Mod is listed too. The switch of a story resource is its whole bundle;
// `story.mods` are the Mods that change something this story shows.
const STORY_KINDS = ["cg", "background", "story"];
function storyKind(bundle) {
  if (bundle.startsWith("avg/characters/")) return "story";
  return /^avg\/(?:bg|backgrounds)\//.test(bundle) ? "background" : "cg";
}

// Background albums and the chapter title pictures are numbered files with no
// name of their own in the game. They are called what they are, with their number.
function albumTitle(key) {
  const stem = key.split("/").at(-1).replace(/\.ab$/, "");
  const background = stem.match(/^avg_bkg_[a-z0-9]+?_(?:bg_)?([a-z0-9]+)_(\d+)$/);
  if (background) return t("arknights.parts.backgroundAlbum", { name: background[1], part: Number(background[2]) + 1 });
  const titles = stem.match(/^avg_img_ep_(\d+)$/);
  return titles ? t("arknights.parts.chapterTitles", { part: Number(titles[1]) + 1 }) : "";
}

export function storyParts({ story, index, conflicts = {}, operators = new Map() }) {
  const parts = new Map();
  const part = key => {
    if (!parts.has(key)) parts.set(key, { key, bundle: key, kind: storyKind(key), skin: "", items: [], versions: [], pictures: 0 });
    return parts.get(key);
  };
  if (story.id !== "unassigned") {
    for (const [key, images] of Object.entries(index?.albums || {})) {
      const count = Object.values(images).filter(ids => ids.includes(story.id)).length;
      if (count) part(key).pictures = count;
    }
    for (const [key, ref] of Object.entries(index?.refs || {})) if (ref.storyIds?.includes(story.id)) part(key);
  }
  const whole = [];
  for (const mod of story.mods || []) {
    const owner = { characterName: mod.characterName, modName: mod.modName };
    const id = owner.characterName + "/" + owner.modName;
    let loose = false;
    for (const subject of mod.subjects) {
      const groups = (mod.bundles || []).filter(group => (group.bundle || group.key) === subject.key);
      if (!groups.length) { loose = true; continue; }
      const enabled = groups.some(group => group.enabled);
      const group = groups.find(item => item.key === subject.key) || groups[0];
      part(subject.key).versions.push({ id, owner, mod, group, enabled,
        conflict: groups.some(item => item.enabled && conflicts[item.key]?.includes(id)) });
    }
    if (loose) whole.push(mod);
  }
  const sections = STORY_KINDS.map(kind => ({ id: kind, kind, skin: "", title: t("arknights.parts.sections." + kind), parts: [] }));
  for (const entry of parts.values()) {
    const ref = index?.refs?.[entry.key] || {};
    entry.title = albumTitle(entry.key) || subjectName(entry.key, entry.kind === "story" ? "story" : "cg", operators, ref);
    entry.owner = t("arknights.parts.sections." + entry.kind);
    if (entry.pictures) entry.note = t("arknights.parts.pictures", { count: entry.pictures });
    entry.versions.sort((a, b) => Number(b.enabled) - Number(a.enabled) || order.compare(modTitle(a.mod), modTitle(b.mod)));
    settle(entry);
    sections[STORY_KINDS.indexOf(entry.kind)].parts.push(entry);
  }
  const list = sections.filter(section => section.parts.length);
  for (const section of list) {
    section.parts.sort((a, b) => order.compare(a.key, b.key));
    section.modded = section.parts.filter(entry => entry.active.length).length;
  }
  const all = list.flatMap(section => section.parts);
  return { sections: list, parts: all, whole, conflicts: all.filter(entry => entry.conflict).length };
}

// A category whose every object is one bundle of its own, such as the name
// cards: each bundle the game lists is a part, and a Mod that holds the bundle
// is a version of it. `bundles` is the game's list, empty when it cannot be read.
export function bundleParts({ bundles = [], mods = [], conflicts = {}, kind, title, sections: kinds, sectionOf, names }) {
  const parts = new Map();
  const part = key => {
    if (!parts.has(key)) parts.set(key, { key, bundle: key, kind, skin: "", items: [], versions: [] });
    return parts.get(key);
  };
  for (const key of bundles) part(key);
  const whole = [];
  for (const mod of mods) {
    const owner = { characterName: mod.characterName, modName: mod.modName };
    const id = owner.characterName + "/" + owner.modName;
    let loose = false;
    for (const subject of mod.subjects) {
      const groups = (mod.bundles || []).filter(group => (group.bundle || group.key) === subject.key);
      if (!groups.length) { loose = true; continue; }
      part(subject.key).versions.push({ id, owner, mod, group: groups.find(item => item.key === subject.key) || groups[0],
        enabled: groups.some(group => group.enabled), conflict: groups.some(group => group.enabled && conflicts[group.key]?.includes(id)) });
    }
    if (loose) whole.push(mod);
  }
  const all = [...parts.values()];
  for (const entry of all) {
    entry.title = subjectName(entry.key, "other", new Map(), {}, names);
    entry.owner = title;
    entry.versions.sort((a, b) => Number(b.enabled) - Number(a.enabled) || order.compare(modTitle(a.mod), modTitle(b.mod)));
    settle(entry);
  }
  // What has a Mod comes first: it is what the page is opened for. The rest follows by name.
  all.sort((a, b) => Number(!!b.versions.length) - Number(!!a.versions.length) || order.compare(a.key, b.key));
  const sections = (kinds || [kind]).map(id => ({ id, kind, skin: "", title: kinds ? t("arknights.parts.sections." + id) : title,
    parts: all.filter(entry => !sectionOf || sectionOf(entry.key) === id) })).filter(section => section.parts.length);
  for (const section of sections) section.modded = section.parts.filter(entry => entry.active.length).length;
  const listed = sections.flatMap(section => section.parts);
  return { sections, parts: listed, whole, conflicts: listed.filter(entry => entry.conflict).length };
}

// The picture a story's row shows for an album: one this story uses.
export function storyPicture(index, story, entry) {
  const images = index?.albums?.[entry.key];
  if (!images || story.id === "unassigned") return undefined;
  return { id: story.id, test: item => imageStories(images, item.name).includes(story.id) };
}

// What a list row says under the part's name.
export function partSummary(entry) {
  const state = entry.effective ? modTitle(entry.effective.mod) :
    t(entry.versions.length ? "arknights.parts.original" : "arknights.parts.none");
  return entry.note ? state + " · " + entry.note : state;
}

// The cards of a part's page: what is in use first, the game's own next, the
// rest after. The order is taken once when the page opens, so a card does not
// jump away under the pointer when it is chosen.
export function partCards(entry) {
  const used = entry.versions.filter(version => version.enabled);
  const rest = entry.versions.filter(version => !version.enabled);
  return [...used.map(version => version.id), null, ...rest.map(version => version.id)];
}

// The window appends the game after all Mods. Resolve both sides from this
// part's effective selection, including the winner of an overlapping choice.
export function comparisonSides(part, candidate) {
  const index = version => version ? part.versions.indexOf(version) : part.versions.length;
  return [index(part.effective), index(candidate)];
}

// The request that gives a part to one version (null: back to the game).
// Every Mod that offers the part is named, so the main process can take it
// from the others and can tell a page that has gone stale.
export function partRequest(entry, chosen) {
  const others = entry.versions.map(version => version.owner);
  const expected = Object.fromEntries(entry.versions.map(version => [version.id, version.enabled]));
  const choice = chosen == null ? null : entry.versions.find(version => version.id === chosen)?.owner || null;
  return { key: entry.key, choice, others, expected };
}

// The switches a request stands for, in the shape the shared-story question
// reads: the chosen version goes on and every other version in use goes off.
export function partChanges(entry, chosen) {
  return entry.versions.filter(version => version.enabled !== (version.id === chosen)).map(version => ({
    ...version.owner, bundles: [version.group], keys: [version.group.key], enable: version.id === chosen,
  }));
}
