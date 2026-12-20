// Existing directory names are still the keys used by loaders and presets.
// Only whole names are recognised. A custom character named "UI-chan" stays a character.
const aliases = {
  characters: [],
  npc: ["NPC", "NPCs", "非玩家角色", "剧情人物"],
  weapons: ["武器", "武器皮肤", "Weapon", "Weapons"],
  world: ["大世界", "世界", "地图", "场景", "滑翔翼", "风之翼", "载具", "World", "Glider", "Vehicles", "Environment"],
  interface: ["UI", "HUD", "界面", "用户界面", "Interface"],
  shared: ["通用", "公用", "公共", "共享", "通用资源", "公用资源", "公共资源", "共享资源", "模块依赖", "依赖", "Common", "Shared", "Dependencies",
    "ModularFollow", "ModularMenuFocus", "ModularPalette"],
  utilities: ["功能", "功能性", "工具", "功能模组", "Utilities", "Utility"],
  other: ["其他", "其它", "杂项", "未分类", "Other", "Others", "Misc"],
};
const normalize = name => name.trim().normalize("NFKC").toLowerCase();
const known = new Map(Object.entries(aliases).flatMap(([id, names]) => names.map(name => [normalize(name), id])));
export const libraryTypes = Object.keys(aliases);

export function categoryOf(name, preferences) {
  const choice = preferences?.[name];
  return libraryTypes.includes(choice) ? choice : known.get(normalize(name)) || "characters";
}

export function sectionsOf(rows, preferences) {
  const groups = new Map(libraryTypes.map(id => [id, []]));
  for (const row of rows) groups.get(categoryOf(row.name, preferences)).push(row);
  return [...groups].filter(([, entries]) => entries.length);
}
