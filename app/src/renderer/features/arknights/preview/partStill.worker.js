import { SpineView, loadImage } from "./spineView.js";

// This worker owns the WebGL context. Decoding, the first pose, GPU readback,
// resampling and WebP compression never run on the scrolling window.
const LONG_SIDE = 320;
let canvas;
function sized(target, width, height) {
  const scale = Math.min(1, LONG_SIDE / Math.max(width, height, 1));
  target.width = Math.max(1, Math.round(width * scale));
  target.height = Math.max(1, Math.round(height * scale));
  return target;
}

async function shrink(url) {
  const bitmap = await createImageBitmap(await (await fetch(url)).blob());
  try {
    const target = sized(new OffscreenCanvas(1, 1), bitmap.width, bitmap.height);
    const context = target.getContext("2d");
    context.imageSmoothingQuality = "high";
    context.drawImage(bitmap, 0, 0, target.width, target.height);
    return target.convertToBlob({ type: "image/webp", quality: 0.86 });
  } finally { bitmap.close(); }
}

async function pose(result, role) {
  const model = await (await fetch(new URL(result.model, result.base))).json();
  const pages = await Promise.all(model.atlas.pages.map(page => loadImage(new URL(page.image, result.base), page.straight)));
  canvas ||= new OffscreenCanvas(1, 1);
  const view = new SpineView(sized(canvas, 1, 1));
  try {
    view.load(model, pages, role);
    sized(canvas, view.bounds.width, view.bounds.height);
    view.resetCamera();
    view.render();
    return await canvas.convertToBlob({ type: "image/webp", quality: 0.9 });
  } finally { view.dispose(); pages.forEach(page => page.close()); }
}

self.onmessage = async ({ data: { result, kind, role } }) => {
  try {
    const blob = kind === "spine" ? await pose(result, role) :
      await shrink(new URL(kind === "portrait" ? result.variants[0].image : result.image, result.base).href);
    const reader = new FileReader();
    reader.onload = () => self.postMessage(reader.result);
    reader.onerror = () => self.postMessage(null);
    reader.readAsDataURL(blob);
  } catch { self.postMessage(null); }
};
