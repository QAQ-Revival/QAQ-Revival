import { normalizeSearchValue } from "./characterHelpers.js";

export const categories = ["operators", "story", "cg", "audio", "interface", "other"];
const pathOrder = new Intl.Collator("en", { numeric: true });

// One position for the current selection. The grid and the rail can both
// select a category, while opening a Mod keeps the same selection alive.
export function createCategorySelection(category) {
  let top = 0;
  return {
    category,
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

function subjectName(key, category, operators) {
  const stem = key.split("/").at(-1).replace(/^\?/, "").replace(/\.[^.]+$/, "");
  if (category !== "story") return stem;
  const npc = stem.match(/^avg_npc_(\d+)(?:_(\d+))?/);
  if (npc) return "NPC " + npc[1] + (npc[2] ? " · " + npc[2] : "");
  const portrait = stem.match(/^avg_(?:char_)?(\d+_[a-z0-9]+)(?:_(\d+))?/);
  const name = portrait && operators.get("char_" + portrait[1]);
  return name ? name + (portrait[2] ? " " + portrait[2] : "") : stem;
}

export function groupSubjects(mods, category, characters, query) {
  const operators = new Map();
  for (const character of characters) {
    for (const term of character.searchTerms || []) {
      if (/^char_\d+_/i.test(term)) operators.set(term.toLowerCase(), character.name);
    }
  }
  const groups = new Map();
  const matched = new Set();
  const search = normalizeSearchValue(query);
  for (const mod of mods) {
    const { characterName, modName } = mod;
    const id = characterName + "/" + modName;
    for (const subject of mod.subjects) {
      if (subject.category !== category) continue;
      const key = subject.key || "?" + id;
      const name = subject.key ? subjectName(key, category, operators) : modName;
      if (search && ![name, key, id].some(value => normalizeSearchValue(value).includes(search))) continue;
      const group = groups.get(key) || { key, name, path: subject.key.replace(/^\?/, ""), mods: new Map(), enabled: 0 };
      if (group.mods.has(id)) continue;
      group.mods.set(id, mod);
      if (mod.enabled) group.enabled++;
      groups.set(key, group);
      matched.add(id);
    }
  }
  const subjects = Array.from(groups.values(), group => ({ ...group, mods: [...group.mods.values()] }));
  subjects.sort((a, b) => b.enabled - a.enabled || pathOrder.compare(a.key, b.key));
  return { subjects, modCount: matched.size };
}

export function subjectTarget({ characterName, modName }) {
  return { gameId: "arknights", characterName, modName };
}
