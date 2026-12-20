// A preview item may use the Unity name, a converted filename or a binding
// target. The chapter catalogue always uses the texture's Unity name.
export function textureName(value) {
  return (value || "").toLowerCase().replaceAll("\\", "/").split("/").at(-1)
    .split("__texture_").at(-1).replace(/\.png$/, "").replace(/__binding_[0-9a-f]{12}$/, "");
}

export function imageStories(images, value) {
  const key = textureName(value);
  const name = Object.hasOwn(images, key) ? key : key.replace(/(?:\[alph[ae]\]|_alpha)$/, "");
  return Object.hasOwn(images, name) ? images[name] : [];
}

export const isNameCard = key => /(?:^|\/)arts\/ui\/namecardskin\//i.test(key);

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
