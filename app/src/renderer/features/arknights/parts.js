import { t } from "../../../shared/i18n/index.mjs";
import { pictureTitle } from "../../../shared/arknights-art.mjs";
import { targetsOverlap } from "../../../shared/arknights-library.mjs";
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

// The first active version supplies the thumbnail and the comparison reference.
export function settle(entry) {
  entry.versions.sort((a, b) => Number(b.enabled) - Number(a.enabled) || order.compare(modTitle(a.mod), modTitle(b.mod)));
  entry.effective = entry.versions.find(version => version.enabled) || null;
}
// A version of a kind the PC client cannot load, or that is still the author's file: it is
// listed with its part and can be looked at, but not used. Its name says which part it is of.
const levels = mod => String(mod.name || mod.modName || "").split("›");
function blockedPart(part, mod, owner, kind) {
  const title = levels(mod).slice(0, -1).at(-1) || modTitle(mod);
  const entry = part("raw:" + title, { kind, title, blocked: true });
  entry.versions.push({ id: owner.characterName + "/" + owner.modName, owner, mod, group: null, enabled: false, blocked: true });
  return entry;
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
export function operatorParts({ index, originalParts, mods = [], sections = [], characterName = "" }) {
  const parts = new Map();
  const part = (key, extra) => {
    if (!parts.has(key)) parts.set(key, { ...(extra ? { key, bundle: "", skin: "", ...extra } : describe(key)), items: [], versions: [] });
    return parts.get(key);
  };
  // Reuse the roster manifest while the preview worker opens the actual bundles.
  // Once available, its listing can also identify the exact preview items.
  if (!index) for (const key of originalParts || []) part(key);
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

  for (const mod of mods) {
    const groups = mod.arknightsScope?.bundles || mod.bundles || [];
    const owner = { characterName: mod.characterName || characterName, modName: mod.name || mod.modName };
    if (!groups.length) {
      if (!mod.elsewhere) blockedPart(part, mod, owner, mod.arknightsScope?.contentTypes?.includes("voice") ? "voice" : "other");
      continue;
    }
    for (const group of resourceParts(groups, sections))
      part(group.key).versions.push({ id: owner.characterName + "/" + owner.modName, owner, mod, group, enabled: !!group.enabled });
  }

  const outfits = new Map();
  for (const entry of parts.values()) {
    if (entry.blocked) {
      entry.owner = t("arknights.parts.sections." + entry.kind);
      settle(entry);
      if (!outfits.has(entry.kind)) outfits.set(entry.kind, { id: entry.kind, title: entry.owner, skin: "", kind: entry.kind, parts: [] });
      outfits.get(entry.kind).parts.push(entry);
      continue;
    }
    const [named] = resourceParts([{ key: entry.key, bundle: entry.bundle, kind: entry.kind, skin: entry.skin, stage: entry.stage }], sections);
    const outfit = ROLES.includes(entry.kind) ? "outfit:" + entry.skin : entry.kind;
    entry.title = named.name || bundleTitle(entry);
    entry.owner = ROLES.includes(entry.kind) ? named.group : t("arknights.parts.sections." + entry.kind);
    settle(entry);
    if (!outfits.has(outfit)) outfits.set(outfit, { id: outfit, title: entry.owner, skin: entry.skin, kind: entry.kind, parts: [] });
    outfits.get(outfit).parts.push(entry);
  }
  // The default look first, then the outfits as the game lists them, then
  // what belongs to no outfit.
  const rank = section => {
    if (!ROLES.includes(section.kind)) return 100000 + ["story", "cg", "other", "voice"].indexOf(section.kind);
    if (bare(section.skin)) return -1;
    const at = sections.findIndex(item => item.aliases?.some(alias => normalized(alias) === normalized(section.skin)));
    return at < 0 ? 99999 : at;
  };
  const list = [...outfits.values()].sort((a, b) => rank(a) - rank(b) || order.compare(a.title, b.title));
  for (const section of list) {
    section.parts.sort((a, b) => ROLES.indexOf(a.kind) - ROLES.indexOf(b.kind) || order.compare(a.key, b.key));
    section.modded = section.parts.filter(entry => entry.effective).length;
  }
  const all = list.flatMap(section => section.parts);
  return { sections: list, parts: all };
}

// A story by part: every picture, background and portrait the game shows in it, taken from the
// game's own story catalogue, so a part without a Mod is listed too. An album holds many
// pictures and each is a part; the album is named beside it.
const STORY_KINDS = ["cg", "background", "story"];
function storyKind(bundle, picture = "") {
  if (bundle.startsWith("avg/characters/")) return "story";
  return /^avg\/(?:bg|backgrounds)\//.test(bundle) || picture.startsWith("bg_") ? "background" : "cg";
}
const pictureOf = key => key.split("::picture::")[1] || "";

// Background albums and the chapter title pictures are numbered files with no
// name of their own in the game. They are called what they are, with their number.
function albumTitle(key) {
  const stem = key.split("/").at(-1).replace(/\.ab$/, "");
  const background = stem.match(/^avg_bkg_[a-z0-9]+?_(?:bg_)?([a-z0-9]+)_(\d+)$/);
  if (background) return t("arknights.parts.backgroundAlbum", { name: background[1], part: Number(background[2]) + 1 });
  const titles = stem.match(/^avg_img_ep_(\d+)$/);
  return titles ? t("arknights.parts.chapterTitles", { part: Number(titles[1]) + 1 }) : "";
}

export function storyParts({ story, index, operators = new Map() }) {
  const parts = new Map();
  const part = (key, extra) => {
    const bundle = bundleOf(key), picture = pictureOf(key);
    if (!parts.has(key)) parts.set(key, { key, bundle, picture, kind: storyKind(bundle, picture), skin: "", ...extra, items: [], versions: [] });
    return parts.get(key);
  };
  const albums = index?.albums || {};
  if (story.id !== "unassigned") {
    for (const [bundle, images] of Object.entries(albums)) for (const [picture, ids] of Object.entries(images))
      if (ids.includes(story.id)) part(/^avg\/(?:imgs|bg)\//.test(bundle) ? bundle + "::picture::" + picture : bundle);
    for (const [key, ref] of Object.entries(index?.refs || {})) if (!albums[key] && ref.storyIds?.includes(story.id)) part(key);
  }
  for (const mod of story.mods || []) {
    const owner = { characterName: mod.characterName, modName: mod.modName };
    const id = owner.characterName + "/" + owner.modName;
    const wanted = new Set(mod.subjects.map(subject => subject.key));
    const groups = (mod.bundles || []).filter(group => wanted.has(group.bundle || group.key));
    if (!groups.length) blockedPart(part, mod, owner, mod.subjects.some(subject => subject.category === "cg") ? "cg" : "story");
    for (const group of groups) part(group.key).versions.push({ id, owner, mod, group, enabled: !!group.enabled });
  }
  const words = { background: t("arknights.parts.background"), episode: t("arknights.parts.titlePicture") };
  const sections = STORY_KINDS.map(kind => ({ id: kind, kind, skin: "", title: t("arknights.parts.sections." + kind), parts: [] }));
  for (const entry of parts.values()) {
    entry.owner = t("arknights.parts.sections." + entry.kind);
    if (!entry.blocked) {
      const ref = index?.refs?.[entry.bundle] || {};
      const whole = albumTitle(entry.bundle) || subjectName(entry.bundle, entry.kind === "story" ? "story" : "cg", operators, ref);
      entry.title = entry.picture ? pictureTitle(entry.picture, words) : whole;
      if (entry.picture) entry.note = whole;
    }
    settle(entry);
    sections[STORY_KINDS.indexOf(entry.kind)].parts.push(entry);
  }
  const list = sections.filter(section => section.parts.length);
  for (const section of list) {
    section.parts.sort((a, b) => order.compare(a.bundle, b.bundle) || order.compare(a.picture || "", b.picture || ""));
    section.modded = section.parts.filter(entry => entry.effective).length;
  }
  return { sections: list, parts: list.flatMap(section => section.parts) };
}

// A category whose every object is one bundle of its own, such as the name
// cards: each bundle the game lists is a part, and a Mod that holds the bundle
// is a version of it. `bundles` is the game's list, empty when it cannot be read.
export function bundleParts({ bundles = [], mods = [], kind, title, sections: kinds, sectionOf, names }) {
  const parts = new Map();
  const part = key => {
    // Resources the game's files could not be told for have no original to go back to.
    if (!parts.has(key)) parts.set(key, { key, bundle: key, kind, skin: "", ...(key.startsWith("?") ? { blocked: true } : {}), items: [], versions: [] });
    return parts.get(key);
  };
  for (const key of bundles) part(key);
  for (const mod of mods) {
    const owner = { characterName: mod.characterName, modName: mod.modName };
    const id = owner.characterName + "/" + owner.modName;
    for (const subject of mod.subjects) {
      const group = (mod.bundles || []).find(item => (item.bundle || item.key) === subject.key) || null;
      part(subject.key).versions.push({ id, owner, mod, group, enabled: !!group?.enabled, blocked: !group });
    }
  }
  const all = [...parts.values()];
  for (const entry of all) {
    entry.title = subjectName(entry.key, "other", new Map(), {}, names);
    entry.owner = title;
    settle(entry);
  }
  // What has a Mod comes first: it is what the page is opened for. The rest follows by name.
  all.sort((a, b) => Number(!!b.versions.length) - Number(!!a.versions.length) || order.compare(a.key, b.key));
  const sections = (kinds || [kind]).map(id => ({ id, kind, skin: "", title: kinds ? t("arknights.parts.sections." + id) : title,
    parts: all.filter(entry => !sectionOf || sectionOf(entry.key) === id) })).filter(section => section.parts.length);
  for (const section of sections) section.modded = section.parts.filter(entry => entry.effective).length;
  return { sections, parts: sections.flatMap(section => section.parts) };
}

// What a list row says under the part's name.
export function partSummary(entry) {
  if (entry.blocked) return t("arknights.library.previewOnly");
  const active = entry.versions.filter(version => version.enabled);
  const state = active.length > 1 ? t("arknights.parts.activeVersions", { count: active.length }) :
    entry.effective ? modTitle(entry.effective.mod) :
    t(entry.versions.length ? "arknights.parts.original" : "arknights.parts.none");
  return entry.note ? state + " · " + entry.note : state;
}

// The cards of a part's page: what is in use first, the game's own next, the
// rest after. The order is taken once when the page opens, so a card does not
// jump away under the pointer when it is chosen.
export function partCards(entry) {
  const used = entry.versions.filter(version => version.enabled);
  const rest = entry.versions.filter(version => !version.enabled);
  return [...used.map(version => version.id), ...(entry.blocked ? [] : [null]), ...rest.map(version => version.id)];
}

// The window appends the game after all Mods. The version in use is on the left.
export function comparisonSides(part, candidate) {
  const index = version => version ? part.versions.indexOf(version) : part.versions.length;
  return [index(part.effective), index(candidate)];
}

// Clicking a green check releases just that version. Only the original clears the part.
export function partRequest(entry, chosen) {
  const selected = entry.versions.find(version => version.id === chosen);
  if (chosen != null && !selected) throw Error(t("arknights.errors.partChanged"));
  const others = selected?.enabled ? [selected.owner] : entry.versions.map(version => version.owner);
  const expected = Object.fromEntries(entry.versions.map(version => [version.id, version.enabled]));
  const choice = selected && !selected.enabled ? selected.owner : null;
  return { choice, others, expected };
}

// Only include the affected resources in the shared-story question.
export function partChanges(entry, chosen) {
  const selected = entry.versions.find(version => version.id === chosen);
  return entry.versions.filter(version => {
    if (chosen == null) return version.enabled;
    if (!selected || selected.enabled) return version === selected;
    return version === selected || (version.enabled && targetsOverlap(version.group?.targets, selected.group?.targets));
  }).map(version => ({
    ...version.owner, bundles: version.group ? [version.group] : [], keys: version.group ? [version.group.key] : [], enable: !version.enabled,
  }));
}
