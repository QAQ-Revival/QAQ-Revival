import { t } from "../../../../shared/i18n/index.mjs";
import { imageStories } from "../../../../shared/arknights-art.mjs";
import { LISTED, listedIn } from "../../arknights/listed.js";
import { normalizeSearchValue } from "./characterHelpers.js";
import { groupSubjects } from "./arknightsCategories.js";
import { partName } from "../../arknights/modLibrary.js";
import { outsideStories, storyListing } from "./arknightsStories.js";

function family(category, key) {
  if (category === "audio") {
    if (/(?:^|\/)(?:bgm|music)[/_.]/.test(key)) return "music";
    if (/(?:^|\/)voice(?:_\w+)?\//.test(key)) return "voice";
    return "sounds";
  }
  if (category === "namecards") return "namecards";
  if (category === "interface") {
    if (key.includes("/namecardskin/")) return "namecards";
    if (key.startsWith("arts/ui/hometheme/")) return "themes";
    if (key.startsWith("arts/ui/homebackground/")) return "homeBackgrounds";
    if (/char(?:portraits|avatars)|spritepack\/(?:portraits|avatars)/.test(key)) return "portraitsUI";
    return "ui";
  }
  if (/\/(?:\[uc\]tokens|token_)/.test(key)) return "summons";
  if (/(?:^|\/)(?:effects?|fx)[_/.]/.test(key)) return "effects";
  if (/^(?:chararts|skinpack|charpack|npcpack|arts\/dynchars)\/|(?:^|\?|_)char_\d+_/.test(key)) return "characters";
  if (key.startsWith("battle/")) return "battle";
  return "misc";
}

// A group is a view of the package's bindings, never a new switch or folder.
// Keep the complete bundle array so bulk actions can detect a partial scope.
export function resourceGroups(mods, characters, conflicts, names) {
  const byGroup = new Map();
  for (const mod of outsideStories(mods)) {
    const memberships = new Map();
    for (const subject of mod.subjects) {
      const id = family(subject.category, subject.key);
      if (!memberships.has(id)) memberships.set(id, []);
      memberships.get(id).push(subject);
    }
    for (const [id, subjects] of memberships) {
      if (!byGroup.has(id)) byGroup.set(id, []);
      byGroup.get(id).push({ ...mod, subjects });
    }
  }
  return [...byGroup].map(([id, mods]) => {
    const kind = mods[0].subjects[0].category;
    const title = t("arknights.categories.groups." + id);
    const { cards, subjects } = groupSubjects(mods, kind, characters, "", {}, "all", "all", conflicts, names);
    const enabled = cards.filter(card => card.state !== "disabled").length;
    const terms = [title, ...cards.flatMap(card => [card.title, card.id]), ...subjects.flatMap(file => [file.name, file.key])];
    return {
      id, kind, title, mods, enabled, count: subjects.length, cover: cards.find(card => card.active) || cards[0],
      overlap: cards.some(card => card.overlap),
      state: !enabled ? "disabled" : cards.every(card => card.state === "enabled") ? "enabled" : "partial",
      search: terms.map(normalizeSearchValue).join("\n"),
    };
  });
}

export function resourceListing(groups, category, query, status) {
  // Asked for everything, the kinds the game can list are there even where no Mod holds one.
  if (status === "game") {
    const bare = listedIn(category).filter(id => !groups.some(group => group.id === id)).map(id => {
      const title = t("arknights.categories.groups." + id);
      return { id, kind: LISTED[id].category, title, mods: [], enabled: 0, count: 0, cover: null, overlap: false, state: "none", bare: true,
        search: normalizeSearchValue(title) };
    });
    groups = [...groups, ...bare];
  }
  const filtered = category === "all" ? groups : groups.filter(group => group.kind === category);
  const { stories: resources, packages } = storyListing(filtered, query, "all", status);
  return { resources, packages, modCount: packages.size };
}

export function resourceDetail(group, characters, query, status, conflicts, names) {
  const view = groupSubjects(group.mods, group.kind, characters, query, {}, "all", status, conflicts, names);
  for (const card of view.cards) for (const unit of card.bundles) {
    if (["illustration", "battle", "base", "dynamic"].includes(unit.kind)) {
      unit.name = partName(unit);
    } else if (group.id === "namecards" && card.bundles.length === 1) unit.name = card.title;
  }
  return { ...view, resource: group };
}

// Preview only this chapter's rows, but leave the original selection keys
// intact: a texture atlas shared with another story still toggles together.
export function previewFilter(keys, storyId, albums = {}) {
  const visible = new Set(keys);
  const normalize = value => (value || "").toLowerCase().replaceAll("\\", "/").replace(/^game:/, "").replace(/\.[a-f0-9]{6}(?=\.ab$)/, "");
  return item => {
    const path = normalize(item.bundle || item.source);
    if (!visible.has(path)) {
      if (item.bundle) return false;
      const name = path.split("/").at(-1);
      return visible.has("?" + name) || visible.has(name) || keys.some(key => path.endsWith("/" + key));
    }
    const images = albums[path];
    if (!images || !storyId || storyId === "unassigned") return true;
    return imageStories(images, item.name).includes(storyId);
  };
}
