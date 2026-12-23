// The folders of an Arknights library (main/games/arknights/layout.cjs) as both processes know them.
// `depth` counts the levels under the category, for operators under the operator, down to the
// version. Things the game shows as one piece have no level for a part.
export const CATEGORIES = {
  operators: { folder: "干员", depth: 2 },
  npcs: { folder: "NPC", depth: 3 },
  albums: { folder: "剧情图集", depth: 3 },
  pictures: { folder: "剧情图片", depth: 2 },
  namecards: { folder: "名片", depth: 2 },
  interface: { folder: "界面", depth: 2 },
  audio: { folder: "音频", depth: 2 },
  other: { folder: "其他", depth: 2 },
};
// Joins the levels below a character's folder into the name of a Mod. No folder may contain it.
export const SEPARATOR = "›";

// Binding targets already use the loader's spelling (including #/@ aliases).
// A colour override can also supply its split mask. Treat that pair as one edit.
export function targetsOverlap(left, right) {
  if (!left?.length || !right?.length) return true;
  const key = target => target.replace(/\[alpha\](?=\.png$)/, "");
  const occupied = new Set(left.map(key));
  return right.some(target => occupied.has(key(target)));
}

// A character that is a category's folder and no operator.
export const isCategoryFolder = name => Object.values(CATEGORIES).some(({ folder }) => folder === name) && name !== CATEGORIES.operators.folder;
