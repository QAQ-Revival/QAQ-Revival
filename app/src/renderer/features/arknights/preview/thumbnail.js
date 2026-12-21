// The frame a Mod's library card shows: its model at the start of its default animation, as the
// game frames a dynamic illustration, else the whole model. The manager loads this page in a
// hidden window and passes only file URLs of results the Arknights tools wrote.
import { SpineView, loadImage } from "./spineView.js";

const LONG_SIDE = 960;

window.renderThumbnail = async ({ model: modelUrl, base }) => {
  const model = await (await fetch(modelUrl)).json();
  const pages = await Promise.all(model.atlas.pages.map(page => loadImage(new URL(page.image, base), page.straight)));
  const canvas = document.getElementById("thumbnail");
  const view = new SpineView(canvas);
  try {
    view.load(model, pages);
    const box = view.bounds;
    const scale = LONG_SIDE / Math.max(box.width, box.height, 1);
    canvas.width = Math.max(1, Math.round(box.width * scale));
    canvas.height = Math.max(1, Math.round(box.height * scale));
    view.resetCamera();
    view.render();
    return canvas.toDataURL("image/png");
  } finally { view.dispose(); }
};
