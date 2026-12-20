import { cardPart, compareArt, compareThemeArt, homeThemeId } from "../../../../shared/arknights-art.mjs";

// The small picture of one part in a list: the artwork itself, a portrait's body, or a model in
// its first pose, so a row shows the part and not its Mod's cover. It is drawn once at the size
// a row needs and kept by the manager; a list opened again reads those small files only.
// The ones still to draw are drawn one after another, behind the preview the user is looking at.
const ROLE_ORDER = ["dynamic", "front", "battle", "build", "back", "entrance", "portrait"];
const STAGE_ORDER = ["1", "1+", "2"];
const asked = new Map();
let painter;
const waiting = [];
let running = 0;
let line = Promise.resolve();

function inPart(index, item, part) {
  const key = index.partKeys?.[item.id];
  return !!key && (key === part || key.split("::", 1)[0] === part);
}

// A name card's own pictures are filed with the effects. Elsewhere an effect is no one's picture.
const effect = item => Number(item.category === "effect" && !cardPart(item));

function representative(index, part, prefer) {
  const items = index.items.filter(item => (!item.bundleObject || item.type === "Sprite") && inPart(index, item, part));
  const theme = homeThemeId(part);
  if (theme) return items.find(item => item.category === "themeIcon" && item.name === theme) ||
    items.filter(item => item.kind === "image").sort(compareThemeArt)[0];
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

// Only one pose at a time, but the next extraction can overlap the drawing.
function render(result, { kind, role }) {
  return new Promise(resolve => {
    painter ||= new Worker(new URL("./partStill.worker.js", import.meta.url), { type: "module" });
    painter.onmessage = event => resolve(event.data);
    painter.onerror = () => { painter.terminate(); painter = null; resolve(null); };
    painter.postMessage({ result, kind, role });
  });
}

async function load(place) {
  const { source, part, prefer, wanted } = place;
  if (!wanted()) return null;
  const kept = await window.api.arknightsPreviewStill({ source, part, prefer });
  if (!kept?.success || kept.url) return kept?.url || null;
  if (!wanted()) return null;
  const { index } = kept;
  const item = representative(index, part, place.test && { test: place.test });
  if (!item) return null;
  const reply = await window.api.arknightsPreviewExtract({ source, key: index.key, ids: [item.id], priority: "prefetch" });
  const result = reply?.success && reply.results?.[item.id];
  if (!result || result.error) return null;
  const drawing = line.then(() => wanted() ? render(result, item) : null);
  line = drawing.catch(() => {});
  const frame = await drawing;
  if (frame) window.api.arknightsPreviewStill({ source, part, prefer, frame, key: index.key }).catch(() => {});
  return frame;
}

function pump() {
  // A fast scroll or a change of operator must not leave an entire list in
  // the tools' queue. Discard work with no viewers before sending any IPC.
  while (running < 4 && waiting.length) {
    const entry = waiting.shift();
    running++;
    load(entry).then(entry.resolve, entry.reject).finally(() => {
      running--;
      pump();
    });
  }
}

export function partStill(source, part, prefer, signal) {
  if (homeThemeId(part)) prefer = { id: "theme-emblem" };
  const id = JSON.stringify([source, part, prefer?.id || ""]);
  let entry = asked.get(id);
  if (!entry) {
    const viewers = new Set();
    const wanted = () => [...viewers].some(viewer => !viewer?.aborted);
    entry = { ...Promise.withResolvers(), source, part, prefer: prefer?.id || "", test: prefer?.test, viewers, wanted };
    asked.set(id, entry);
    waiting.push(entry);
    const forget = () => { if (asked.get(id) === entry) asked.delete(id); };
    entry.promise.then(value => {
      viewers.clear();
      if (value) setTimeout(forget, 20000);
      else forget();
    }, forget);
  }
  entry.viewers.add(signal);
  pump();
  return entry.promise;
}
