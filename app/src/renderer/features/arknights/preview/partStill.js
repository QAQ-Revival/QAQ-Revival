import { cardPart, compareArt } from "../../../../shared/arknights-art.mjs";
import { SpineView, loadImage } from "./spineView.js";

// The small picture of one part in a list: the artwork itself, a portrait's body, or a model in
// its first pose, so a row shows the part and not its Mod's cover. It is drawn once at the size
// a row needs and kept by the manager; a list opened again reads those small files only.
// The ones still to draw are drawn one after another, behind the preview the user is looking at.
const LONG_SIDE = 320;
const ROLE_ORDER = ["dynamic", "front", "battle", "build", "back", "entrance", "portrait"];
const STAGE_ORDER = ["1", "1+", "2"];
const asked = new Map();
let canvas = null;
let line = Promise.resolve();

function inPart(index, item, part) {
  const key = index.partKeys?.[item.id];
  return !!key && (key === part || key.split("::", 1)[0] === part);
}

// A name card's own pictures are filed with the effects. Elsewhere an effect is no one's picture.
const effect = item => Number(item.category === "effect" && !cardPart(item));

function representative(index, part, prefer) {
  const items = index.items.filter(item => (!item.bundleObject || item.type === "Sprite") && inPart(index, item, part));
  const rank = (list, value) => (list.indexOf(value) + list.length + 1) % (list.length + 1);
  // Masks are never the picture. A story's row prefers a picture that story shows, a name card
  // shows its main picture, and effect textures come last.
  const images = items.filter(item => item.kind === "image" && !/(?:\[alph[ae]\]|_alpha)(?:\.png)?$/i.test(item.name))
    .sort((a, b) => Number(!!prefer?.test(b)) - Number(!!prefer?.test(a)) || rank(STAGE_ORDER, a.stage) - rank(STAGE_ORDER, b.stage) ||
      effect(a) - effect(b) || compareArt(a, b));
  const models = items.filter(item => item.kind === "spine").sort((a, b) => rank(ROLE_ORDER, a.role) - rank(ROLE_ORDER, b.role));
  // Animated artwork is the model; the pictures beside it are its effects.
  return (part.includes("::dynamic::") ? models[0] : null) || images[0] || items.find(item => item.kind === "portrait") || models[0] || null;
}

function sized(target, width, height) {
  const scale = Math.min(1, LONG_SIDE / Math.max(width, height, 1));
  target.width = Math.max(1, Math.round(width * scale));
  target.height = Math.max(1, Math.round(height * scale));
  return target;
}

// The picture is decoded away from the interface, and only its small copy is drawn here.
async function shrink(url) {
  const bitmap = await createImageBitmap(await (await fetch(url)).blob());
  try {
    const target = sized(document.createElement("canvas"), bitmap.width, bitmap.height);
    const context = target.getContext("2d");
    context.imageSmoothingQuality = "high";
    context.drawImage(bitmap, 0, 0, target.width, target.height);
    return target.toDataURL("image/webp", 0.86);
  } finally { bitmap.close(); }
}

async function pose(result, role) {
  const model = await (await fetch(new URL(result.model, result.base))).json();
  const pages = await Promise.all(model.atlas.pages.map(page => loadImage(new URL(page.image, result.base))));
  canvas ||= document.createElement("canvas");
  const view = new SpineView(sized(canvas, 1, 1));
  try {
    view.load(model, pages, role);
    sized(canvas, view.bounds.width, view.bounds.height);
    view.resetCamera();
    view.render();
    return canvas.toDataURL("image/webp", 0.9);
  } finally { view.dispose(); }
}

async function draw(place, index) {
  const item = representative(index, place.part, place.test && { test: place.test });
  if (!item) return null;
  const reply = await window.api.arknightsPreviewExtract({ source: place.source, key: index.key, ids: [item.id], priority: "prefetch" });
  const result = reply?.success && reply.results?.[item.id];
  if (!result || result.error) return null;
  const frame = item.kind === "spine" ? await pose(result, item.role) :
    await shrink(new URL(item.kind === "portrait" ? result.variants[0].image : result.image, result.base).href);
  // Kept for the next time. This time the drawing itself is shown.
  window.api.arknightsPreviewStill({ source: place.source, part: place.part, prefer: place.prefer, frame }).catch(() => {});
  return frame;
}

// Resolves to a URL, or to null when the source has nothing to show for the part.
export function partStill(source, part, prefer) {
  const place = { source, part, prefer: prefer?.id || "", test: prefer?.test };
  const id = JSON.stringify([source, part, place.prefer]);
  if (!asked.has(id)) {
    const request = window.api.arknightsPreviewStill({ source, part, prefer: place.prefer }).then(kept => {
      if (!kept?.success) throw Error(kept?.error || "preview");
      if (kept.url) return kept.url;
      const drawing = line.catch(() => {}).then(() => draw(place, kept.index));
      line = drawing;
      return drawing;
    });
    asked.set(id, request);
    // A later visit asks again, so a changed Mod is drawn anew.
    const forget = () => { if (asked.get(id) === request) asked.delete(id); };
    request.then(() => setTimeout(forget, 20000), forget);
  }
  return asked.get(id);
}
