// The tabs of a library, the kinds below one, and the folders in them. All of it lies that way on disk and comes with
// the list (main/characters/shelves.cjs); here it only gets its order on the page and its names.
export const ALL = "*";
export const CHARACTERS = "角色";
// The tabs and kinds every library starts with have a name in each language. Others are called what their folder is.
const NAMES = {
  角色: "characters", NPC: "npc", 武器: "weapons", 场景与载具: "world", 界面: "interface", 公用: "shared", 功能: "utilities", 其他: "other"
};
const KINDS = { 大世界: "scenes", 滑翔翼: "gliders", 载具: "vehicles" };
// A place is "武器", or "场景与载具/滑翔翼" where a tab has kinds.
export const placeOf = row => row.kind ? `${row.tab}/${row.kind}` : row.tab;
export const toPlace = place => {
  const [tab, kind = null] = place.split("/");
  return { tab, kind };
};
export function nameKey(place) {
  const { tab, kind } = toPlace(place), names = kind ? KINDS : NAMES, name = kind || tab;
  return Object.hasOwn(names, name) ? `characters.${kind ? "kinds" : "categories"}.${names[name]}` : null;
}
export function libraryLayout(rows, layout) {
  const tabs = layout?.tabs || [], kindsOf = new Map(tabs.map(tab => [tab.name, tab.kinds]));
  const kinds = tab => (kindsOf.get(tab) || []).map(kind => `${tab}/${kind}`);
  const byTab = new Map(tabs.map(tab => [tab.name, []]));
  for (const row of rows) byTab.get(row.tab)?.push(row);
  return {
    rows, kinds, tabs: [ALL, ...tabs.map(tab => tab.name)],
    sections: [...byTab].filter(([, entries]) => entries.length),
    // Where a folder can be put. Until the library is sorted on disk there is nowhere else to go.
    places: layout?.sorted ? tabs.flatMap(tab => tab.kinds ? kinds(tab.name) : [tab.name]) : [],
  };
}
// Before the tabs were folders, the window kept what the player had filed by hand: { name: "world.gliders" }.
const TAB_OF = Object.fromEntries(Object.entries(NAMES).map(([name, id]) => [id, name]));
const KIND_OF = Object.fromEntries(Object.entries(KINDS).map(([name, id]) => [id, name]));
export function formerPlaces(saved) {
  if (!saved || typeof saved !== "object" || Array.isArray(saved)) return [];
  return Object.entries(saved).flatMap(([name, choice]) => {
    const [tab, kind] = String(choice).split(".");
    return Object.hasOwn(TAB_OF, tab) ? [{ name, place: { tab: TAB_OF[tab], kind: KIND_OF[kind] || null } }] : [];
  });
}
