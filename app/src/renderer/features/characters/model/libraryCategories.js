// The tabs of a library, and the folders below them. A folder is Mods/<name>; which tab it is under comes from its
// name or from what the user chose, never from where it lies. Only whole names are recognised: a custom character
// named "UI-chan" stays a character.
const aliases = {
  characters: [],
  npc: ["NPC", "NPCs", "非玩家角色", "剧情人物"],
  weapons: ["武器", "武器皮肤", "光锥", "Weapon", "Weapons", "Light Cones"],
  "world.scenes": ["大世界", "世界", "地图", "场景", "World", "Environment"],
  "world.gliders": ["滑翔翼", "风之翼", "Glider", "Gliders"],
  "world.vehicles": ["载具", "Vehicle", "Vehicles"],
  interface: ["UI", "HUD", "界面", "用户界面", "Interface"],
  shared: ["通用", "公用", "公共", "共享", "通用资源", "公用资源", "公共资源", "共享资源", "模块依赖", "依赖", "Common", "Shared", "Dependencies",
    "ModularFollow", "ModularMenuFocus", "ModularPalette"],
  utilities: ["功能", "功能性", "工具", "功能模组", "Utilities", "Utility"],
  other: ["其他", "其它", "杂项", "未分类", "Other", "Others", "Misc"],
};
const normalize = name => name.trim().normalize("NFKC").toLowerCase();
const known = new Map(Object.entries(aliases).flatMap(([place, names]) => names.map(name => [normalize(name), place])));
const typeOf = place => place.split(".")[0];
export const libraryTypes = [...new Set(Object.keys(aliases).map(typeOf))];
// From before there were tabs, everything that is no character went into one folder per kind. Those folders stand for
// the tab itself now: what lies in them is in no folder of its own yet.
const LOOSE = new Set(["NPC", "武器", "光锥", "大世界", "滑翔翼", "载具", "UI", "功能", "其他"]);
// Kinds a tab is divided into, where a game has more than one.
const KINDS = {
  "wuthering-waves": { world: ["scenes", "gliders", "vehicles"] },
  "genshin-impact": { world: ["scenes", "gliders"] },
  "neverness-to-everness": { world: ["scenes", "vehicles"] },
};
// Endfield's library was arranged by hand: its tabs still follow the folders there are, each under its own name.
const FOLLOWS_FOLDERS = new Set(["endfield"]);
const TABS = libraryTypes.filter(type => type !== "shared");

// "weapons", or "world.gliders" where a tab has kinds.
export function placeOf(name, preferences) {
  const choice = preferences?.[name], named = known.get(normalize(name));
  if (Object.hasOwn(aliases, choice || "")) return choice;
  if (libraryTypes.includes(choice)) return named && typeOf(named) === choice ? named : Object.keys(aliases).find(place => typeOf(place) === choice);
  return named || "characters";
}
export const categoryOf = (name, preferences) => typeOf(placeOf(name, preferences));
export function sectionsOf(rows, preferences) {
  const groups = new Map(libraryTypes.map(id => [id, []]));
  for (const row of rows) groups.get(categoryOf(row.name, preferences)).push(row);
  return [...groups].filter(([, entries]) => entries.length);
}
const isLoose = (gameId, name, preferences) => !FOLLOWS_FOLDERS.has(gameId) && LOOSE.has(name) && !preferences?.[name];

// What a game's library shows: its tabs, the kinds below one, and the folders. A folder that only stands for its tab
// is there while it holds Mods.
export function libraryLayout(gameId, rows, preferences) {
  const visible = rows.filter(row => !isLoose(gameId, row.name, preferences) || Number(row.modCount) > 0);
  const sections = sectionsOf(visible, preferences), used = new Set(sections.map(([id]) => id));
  const tabs = FOLLOWS_FOLDERS.has(gameId) ? libraryTypes.filter(id => id === "characters" || used.has(id))
    : libraryTypes.filter(id => TABS.includes(id) || used.has(id));
  const kinds = type => {
    const own = KINDS[gameId]?.[type] || [], all = Object.keys(aliases).filter(place => place.startsWith(type + ".")).map(place => place.split(".")[1]);
    const shown = all.filter(kind => own.includes(kind) || visible.some(row => placeOf(row.name, preferences) === `${type}.${kind}` && !FOLLOWS_FOLDERS.has(gameId)));
    return shown.length > 1 ? shown.map(kind => `${type}.${kind}`) : [];
  };
  return {
    rows: visible, sections, tabs: ["all", ...tabs], kinds,
    // Where a folder can be put.
    places: libraryTypes.flatMap(type => kinds(type).length ? kinds(type) : [type]),
    isLoose: name => isLoose(gameId, name, preferences),
  };
}
