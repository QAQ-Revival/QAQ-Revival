// A preview item may use the Unity name, a converted filename or a binding
// target. The chapter catalogue always uses the texture's Unity name.
export function textureName(value) {
  return (value || "").toLowerCase().replaceAll("\\", "/").split("/").at(-1)
    .split("__texture_").at(-1).replace(/\.png$/, "").replace(/__binding_[0-9a-f]{12}$/, "");
}

// What a story picture is called: the game's files only number them, sometimes with a word for
// what is on them. `words` are the kinds in the language shown.
export function pictureTitle(name, words = { background: "背景", episode: "标题图" }) {
  const join = (...parts) => parts.filter(Boolean).join(" · ");
  const rest = value => (value || "").replace(/^_+/, "").replaceAll("_", " ");
  let found = /^(?:pic_rogue_\d+_|\d+_(?:i|mini)|(?:avg_)?(?:ac)?\d+_)(\d+)(?:_(\d+))?(?:_([a-z]))?$/.exec(name);
  if (found) return "CG " + join(...found.slice(1));
  if ((found = /^(?:avg_)?ep_?(\d+)(.*)$/.exec(name))) return join(words.episode + " " + found[1], rest(found[2]));
  if ((found = /^(?:\d+_g|bg_(?:\d+_g)?)(\d+)(?:_(.+))?$/.exec(name))) return join(words.background + " " + found[1], rest(found[2]));
  if ((found = /^bg_(.+)$/.exec(name))) return join(words.background, rest(found[1]));
  if ((found = /^(?:avg_)?(?:pic_rogue_\d+_|\d+_(?:i|mini)?|ac\d+_)(\d+)(.*)$/.exec(name))) return join("CG " + found[1], rest(found[2]));
  if ((found = /^(?:avg_|cg_|\d+_|ac\d+_|pic_rogue_\d+_)+(.+)$/.exec(name))) return join("CG", rest(found[1]));
  return name;
}

export function imageStories(images, value) {
  const key = textureName(value);
  const name = Object.hasOwn(images, key) ? key : key.replace(/(?:\[alph[ae]\]|_alpha)$/, "");
  return Object.hasOwn(images, name) ? images[name] : [];
}

export const isNameCard = key => /(?:^|\/)arts\/ui\/namecardskin\//i.test(key);
export const homeThemeId = key => /^arts\/ui\/hometheme\/(?:\[uc\])?(tm_\w+)\.ab$/i.exec(key)?.[1]?.toLowerCase();

// A theme's common gallery has a wide preview and a square emblem.
// Loose replacements only contain the individual UI components.
export function compareThemeArt(a, b) {
  const rank = item => {
    if (item.category === "themePreview") return 0;
    if (item.category === "themeIcon") return 1;
    const name = textureName(item.name);
    if (/^btn_(battle|building|squad|char_repo)$/.test(name)) return 2;
    if (/^\d+$|mask|shadow|outline|^line_|^empty$/.test(name)) return 5;
    return /^btn_|logo/.test(name) ? 3 : 4;
  };
  return rank(a) - rank(b) || compareArt(a, b);
}

export function cardPart(item) {
  if (item.kind !== "image" || !isNameCard(item.bundle || item.source)) return null;
  const name = textureName(item.name);
  if (name === "bg") return "cardBackground";
  if (/^name_card_long_\d+$/.test(name)) return "cardLong";
  if (/^name_card_short_\d+$/.test(name)) return "cardShort";
  if (/^sdk_\d+$/.test(name)) return "cardVertical";
  return "cardExtras";
}

export const cardParts = ["cardBackground", "cardLong", "cardShort", "cardVertical", "cardExtras"];
const order = new Intl.Collator("en", { numeric: true });

// Resolve the same first picture in the main process (thumbnail) and in
// the player. A mask is never a substitute for a missing illustration.
export function compareArt(a, b) {
  const rank = item => {
    const part = cardPart(item);
    if (part) return cardParts.indexOf(part);
    const name = textureName(item.name);
    if (/(?:\[alph[ae]\]|_alpha)$/.test(name)) return 3;
    if (/^avg_ep\d/.test(name)) return 2;
    return name.startsWith("bg_") ? 1 : 0;
  };
  return rank(a) - rank(b) || order.compare(textureName(a.name), textureName(b.name));
}
