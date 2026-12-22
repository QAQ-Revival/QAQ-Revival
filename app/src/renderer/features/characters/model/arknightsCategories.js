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
