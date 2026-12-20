import { cardPart, compareArt } from "../../../../shared/arknights-art.mjs";
import { SpineView, loadImage } from "./spineView.js";

// The small picture of one part in a list: the artwork itself, a portrait's
// body, or a model in its first pose. Everything comes from the files the
// preview already writes, so a row shows the part and not its Mod's cover.
const LONG_SIDE = 256;
const ROLE_ORDER = ["dynamic", "front", "battle", "build", "back", "entrance", "portrait"];
const STAGE_ORDER = ["1", "1+", "2"];
const listings = new Map();
const stills = new Map();
let canvas = null;
let drawing = Promise.resolve();

function inPart(index, item, part) {
  const key = index.partKeys?.[item.id];
  return !!key && (key === part || key.split("::", 1)[0] === part);
}

// A row asks for its listing as it scrolls in. Rows of one source share the
// request, and a later visit asks again so a changed Mod is read anew.
function listing(source) {
  const key = JSON.stringify(source);
  if (!listings.has(key)) {
    const request = window.api.arknightsPreviewOpen(source).then(result => {
      if (!result?.success) throw Error(result?.error || "preview");
      return result;
    });
    listings.set(key, request);
    const forget = () => { if (listings.get(key) === request) listings.delete(key); };
    request.then(() => setTimeout(forget, 20000), forget);
  }
  return listings.get(key);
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

function draw(result, role) {
  const job = drawing.catch(() => {}).then(async () => {
    const model = await (await fetch(new URL(result.model, result.base))).json();
    const pages = await Promise.all(model.atlas.pages.map(page => loadImage(new URL(page.image, result.base))));
    canvas ||= document.createElement("canvas");
    const view = new SpineView(canvas);
    try {
      view.load(model, pages, role);
      const box = view.bounds;
      const scale = LONG_SIDE / Math.max(box.width, box.height, 1);
      canvas.width = Math.max(1, Math.round(box.width * scale));
      canvas.height = Math.max(1, Math.round(box.height * scale));
      view.resetCamera();
      view.render();
      return canvas.toDataURL("image/png");
    } finally { view.dispose(); }
  });
  drawing = job;
  return job;
}

// Resolves to a URL, or to null when the source has nothing to show for the part.
export async function partStill(source, part, prefer) {
  const index = await listing(source);
  const key = index.key + "|" + part + "|" + (prefer?.id || "");
  if (stills.has(key)) return stills.get(key);
  const item = representative(index, part, prefer);
  if (!item) return null;
  const request = (async () => {
    const reply = await window.api.arknightsPreviewExtract({ source, key: index.key, ids: [item.id], priority: "prefetch" });
    const result = reply?.success && reply.results[item.id];
    if (!result || result.error) return null;
    if (item.kind === "image") return new URL(result.image, result.base).href;
    if (item.kind === "portrait") return new URL(result.variants[0].image, result.base).href;
    return draw(result, item.role);
  })();
  stills.set(key, request);
  if (stills.size > 400) stills.delete(stills.keys().next().value);
  request.catch(() => stills.delete(key));
  return request;
}
