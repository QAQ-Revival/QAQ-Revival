"use strict";

// Where the folders of a library lie. A library is sorted into tabs on disk, and the disk decides:
//   Mods/<Tab>/<Item>/<Mod>             a tab with items (a character, a weapon ...) directly below it
//   Mods/_<Tab>_/<Kind>/<Item>/<Mod>    a tab with kinds, each holding items
// so anyone can add, rename or remove a tab or a kind in Explorer. The marker file says a library is sorted; one
// without it is the older flat layout, Mods/<Item>/<Mod>, which goes on working until libraries.cjs has it sorted.
//
// Everything else in the manager knows an item by its name alone. A name found under two tabs belongs to the first;
// the other is called "<name> (<Tab>)". Arknights is the exception, see library.cjs.
const fs = require("node:fs");
const path = require("node:path");
const MARKER = ".qaqr-layout.json", LAYOUT = 3;
// The folder a library that is being sorted has until it is done (shelf-migration.cjs).
const SORTING = ".qaqr-sorting";
const WITH_KINDS = /^_(.+)_$/;
// A folder with files like these at its top is a Mod someone dropped in, not a tab or an item.
const MOD_FILE = /\.(?:ini|pak|utoc|ucas|buf|ib|vb|dds|efvk)(?:\.disabled)?$/i;

const CHARACTERS = "角色", WORLD = "场景与载具", SCENES = "大世界";
// The tabs a library starts with. `loose` are the folders that stood for a tab before there were any.
const TABS = [
  { name: CHARACTERS },
  { name: "NPC", aliases: ["NPC", "NPCs", "非玩家角色", "剧情人物"], loose: ["NPC"] },
  { name: "武器", aliases: ["武器", "武器皮肤", "光锥", "Weapon", "Weapons", "Light Cones"], loose: ["武器", "光锥"] },
  { name: WORLD, kinds: [
    { name: SCENES, aliases: ["大世界", "世界", "地图", "场景", "World", "Environment"], loose: ["大世界"] },
    { name: "滑翔翼", aliases: ["滑翔翼", "风之翼", "Glider", "Gliders"], loose: ["滑翔翼"] },
    { name: "载具", aliases: ["载具", "Vehicle", "Vehicles"], loose: ["载具"] }
  ] },
  { name: "界面", aliases: ["UI", "HUD", "界面", "用户界面", "Interface"], loose: ["UI"] },
  { name: "公用", optional: true, aliases: ["通用", "公用", "公共", "共享", "通用资源", "公用资源", "公共资源", "共享资源", "模块依赖", "依赖",
    "Common", "Shared", "Dependencies", "ModularFollow", "ModularMenuFocus", "ModularPalette"], loose: [] },
  { name: "功能", aliases: ["功能", "功能性", "工具", "功能模组", "Utilities", "Utility"], loose: ["功能"] },
  { name: "其他", aliases: ["其他", "其它", "杂项", "未分类", "Other", "Others", "Misc"], loose: ["其他"] }
];
const normalize = name => String(name).trim().normalize("NFKC").toLowerCase();
const places = TABS.flatMap(tab => tab.kinds ? tab.kinds.map(kind => ({ ...kind, tab: tab.name, kind: kind.name })) : [{ ...tab, tab: tab.name, kind: null }]);
const named = new Map(places.flatMap(place => (place.aliases || []).map(alias => [normalize(alias), place])));
const loose = new Set(places.flatMap(place => place.loose || []));
// The place a folder's name speaks for, or null: then it is a character.
const placeOfName = name => {
  const place = named.get(normalize(name));
  return place ? { tab: place.tab, kind: place.kind } : null;
};
const defaultPlace = name => placeOfName(name) || { tab: CHARACTERS, kind: null };

const read = directory => {
  try {
    return fs.readdirSync(directory, { withFileTypes: true });
  } catch (error) {
    if (error.code === "ENOENT" || error.code === "ENOTDIR") return [];
    throw error;
  }
};
const folders = entries => entries.filter(entry => entry.isDirectory() && !entry.name.startsWith("."));
const isMod = entries => entries.some(entry => entry.isFile() && MOD_FILE.test(entry.name));
const isShelved = modsPath => !!modsPath && fs.existsSync(path.join(modsPath, MARKER));
function order(names, known) {
  const rank = name => (known.indexOf(name) + 1) || known.length + 1;
  return [...names].sort((a, b) => rank(a.name) - rank(b.name) || a.name.localeCompare(b.name, "zh"));
}

// The tabs of a sorted library as they are on disk: { name, directory, kinds: null | [{ name, directory }] }.
function tabs(modsPath) {
  // What is switched off as a whole at the top is a Mod or what a cleanup set aside.
  const found = folders(read(modsPath)).filter(entry => !/^DISABLED_/i.test(entry.name)).flatMap(entry => {
    const directory = path.join(modsPath, entry.name), entries = read(directory);
    if (isMod(entries)) return [];
    const name = WITH_KINDS.exec(entry.name)?.[1];
    if (!name) return [{ name: entry.name, directory, kinds: null, entries }];
    const kinds = folders(entries).map(kind => ({ name: kind.name, directory: path.join(directory, kind.name) }));
    return [{ name, directory, kinds: order(kinds, TABS.find(tab => tab.name === name)?.kinds?.map(kind => kind.name) || []) }];
  });
  return order(found, TABS.map(tab => tab.name));
}
// Every item of a library, as directory entries with the place of each. `root` is its folder.
function items(modsPath, sorted = isShelved(modsPath)) {
  const entry = (name, root, tab = null, kind = null) => ({ name, root, tab, kind, isDirectory: () => true, isFile: () => false, isSymbolicLink: () => false });
  if (!sorted) return folders(read(modsPath)).map(({ name }) => entry(name, path.join(modsPath, name)));
  const taken = new Set(), found = [];
  for (const tab of tabs(modsPath)) for (const shelf of tab.kinds || [tab]) {
    for (const { name } of folders(shelf.entries || read(shelf.directory))) {
      const key = normalize(name), own = taken.has(key) ? `${name} (${tab.kinds ? shelf.name : tab.name})` : name;
      taken.add(normalize(own));
      found.push(entry(own, path.join(shelf.directory, name), tab.name, tab.kinds ? shelf.name : null));
    }
  }
  return found;
}
// A package made from a sorted library can come without the marker.
const looksSorted = directory => isShelved(directory) || folders(read(directory)).some(({ name }) => name === CHARACTERS || WITH_KINDS.test(name));
// Finds the folder of an item by name, or null when there is none. For several names in a row the library is read once.
function finder(modsPath) {
  if (!isShelved(modsPath)) return name => {
    const root = path.join(modsPath, name);
    return fs.existsSync(root) ? root : null;
  };
  const roots = new Map(items(modsPath).map(item => [normalize(item.name), item.root]));
  return name => roots.get(normalize(name)) || null;
}
const rootOf = (modsPath, name) => finder(modsPath)(name);
// Where a place is on disk. A tab the user removed is made again only for something that has to go there.
function directoryOf(modsPath, { tab, kind }) {
  const found = tabs(modsPath).find(item => item.name === tab);
  if (found && !found.kinds) return found.directory;
  if (found) return kind ? path.join(found.directory, kind) : found.kinds[0]?.directory || path.join(found.directory, SCENES);
  return kind ? path.join(modsPath, `_${tab}_`, kind) : path.join(modsPath, tab);
}
// The folder a new item gets: the existing one, or one at its place.
const newRoot = (modsPath, name, place) => rootOf(modsPath, name)
  || (isShelved(modsPath) ? path.join(directoryOf(modsPath, place || defaultPlace(name)), name) : path.join(modsPath, name));
// The place an item has in one library, for its folder in another loader's.
function placeOf(modsPath, name) {
  const key = normalize(name), item = isShelved(modsPath) && items(modsPath).find(entry => normalize(entry.name) === key);
  return item ? { tab: item.tab, kind: item.kind } : null;
}
// Mods that lie at the top of a sorted library instead of in an item.
const strays = modsPath => folders(read(modsPath)).filter(entry => isMod(read(path.join(modsPath, entry.name))));
// The item a path inside a library belongs to: { name, root, rest } with the folders below the item's; else null.
function identify(modsPath, target) {
  const relative = path.relative(modsPath, target), levels = relative.split(path.sep);
  if (!relative || levels[0] === ".." || path.isAbsolute(relative)) return null;
  const depth = !isShelved(modsPath) ? 1 : WITH_KINDS.test(levels[0]) ? 3 : 2;
  if (levels.length < depth) return null;
  const root = path.join(modsPath, ...levels.slice(0, depth));
  const name = depth === 1 ? levels[0] : items(modsPath).find(item => item.root.toLowerCase() === root.toLowerCase())?.name;
  return name ? { name, root, rest: levels.slice(depth) } : null;
}
// How many levels a path inside a library has down to its Mod's folder, for its first levels.
const modDepth = (modsPath, levels, sorted = isShelved(modsPath)) => sorted ? WITH_KINDS.test(levels[0]) ? 4 : 3 : /^characters?$/i.test(levels[0]) ? 3 : 2;
// `moved` says where the folders of the flat library went, for whoever has to find one again.
const writeMarker = (modsPath, moved) => fs.writeFileSync(path.join(modsPath, MARKER), JSON.stringify({ version: LAYOUT, ...(moved && { moved }) }) + "\n");
// The tabs a game has by default, and the folder of each place in them. `roster` is the game's bundled list, which names
// the kinds of scenery it has; `places` are those of the folders there are already. One kind alone needs no folder.
function arrange(roster, places = []) {
  const paths = new Map(), used = place => places.some(({ tab, kind }) => tab === place.tab && (kind || null) === (place.kind || null));
  for (const tab of TABS) {
    if (tab.optional && !used({ tab: tab.name })) continue;
    const kinds = (tab.kinds || []).filter(kind => kind.name === SCENES || kind.loose.some(name => roster.includes(name)) || used({ tab: tab.name, kind: kind.name }));
    if (kinds.length > 1) for (const kind of kinds) paths.set(`${tab.name}/${kind.name}`, `_${tab.name}_/${kind.name}`);
    else paths.set(tab.kinds ? `${tab.name}/${SCENES}` : tab.name, tab.name);
  }
  return { folders: [...paths.values()], folderOf: ({ tab, kind }) => paths.get(kind ? `${tab}/${kind}` : tab) };
}
function createTabs(modsPath, roster) {
  for (const folder of arrange(roster).folders) fs.mkdirSync(path.join(modsPath, folder), { recursive: true });
}
// The tabs with their kinds, and the place of each item, as the library shows them. A flat library that could not be
// sorted yet (its game is open, a folder is in use) already looks the same, by the names of its folders.
function overview(modsPath, roster, names) {
  if (isShelved(modsPath)) return { sorted: true, tabs: tabs(modsPath).map(({ name, kinds }) => ({ name, kinds: kinds && kinds.map(kind => kind.name) })) };
  const layout = arrange(roster, names.map(defaultPlace)), found = new Map();
  for (const folder of layout.folders) {
    const [tab, kind] = folder.split("/"), name = WITH_KINDS.exec(tab)?.[1] || tab;
    if (!found.has(name)) found.set(name, kind ? [] : null);
    if (kind) found.get(name).push(kind);
  }
  return { sorted: false, tabs: [...found].map(([name, kinds]) => ({ name, kinds })), placeOf: name => {
    const place = defaultPlace(name);
    return { tab: place.tab, kind: found.get(place.tab) ? place.kind : null };
  } };
}
module.exports = {
  MARKER, LAYOUT, SORTING, CHARACTERS, TABS, isShelved, looksSorted, tabs, items, finder, rootOf, newRoot, placeOf, strays, modDepth, directoryOf, identify, arrange, createTabs, overview, writeMarker,
  placeOfName, defaultPlace, isLoose: name => loose.has(name), isMod, read, folders
};
