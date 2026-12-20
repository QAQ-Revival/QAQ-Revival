import { t } from "../../../shared/i18n/index.mjs";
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

function family(bundle) {
  if (bundle.startsWith("audio/")) return "voice";
  if (bundle.startsWith("avg/characters/")) return "story";
  if (/^avg\/(?:imgs|images|bg|backgrounds)\//.test(bundle)) return "cg";
  return "other";
}

function describe(key) {
  const [bundle, role, skin] = key.split("::");
  return role ? { key, bundle, kind: role, skin } : { key, bundle, kind: family(bundle), skin: "" };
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
    if (!key || item.bundleObject || family(bundleOf(key)) === "voice") continue;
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
    if (loose) whole.push(mod);
  }

  const outfits = new Map();
  for (const entry of parts.values()) {
    const [named] = resourceParts([{ key: entry.key, bundle: entry.bundle, kind: entry.kind, skin: entry.skin }], sections);
    const outfit = ROLES.includes(entry.kind) ? "outfit:" + entry.skin : entry.kind;
    entry.title = named.name || bundleTitle(entry);
    entry.owner = ROLES.includes(entry.kind) ? named.group : t("arknights.parts.sections." + entry.kind);
    entry.versions.sort((a, b) => Number(b.enabled) - Number(a.enabled) || order.compare(modTitle(a.mod), modTitle(b.mod)));
    entry.active = entry.versions.filter(version => version.enabled);
    entry.conflict = entry.active.length > 1 || entry.active.some(version => version.conflict);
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

// What a list row says under the part's name.
export function partSummary(entry) {
  if (entry.active.length) return entry.active.map(version => modTitle(version.mod)).join(" · ");
  return t(entry.versions.length ? "arknights.parts.original" : "arknights.parts.none");
}

// The cards of a part's page: what is in use first, the game's own next, the
// rest after. The order is taken once when the page opens, so a card does not
// jump away under the pointer when it is chosen.
export function partCards(entry) {
  const used = entry.versions.filter(version => version.enabled);
  const rest = entry.versions.filter(version => !version.enabled);
  return [...used.map(version => version.id), null, ...rest.map(version => version.id)];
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
