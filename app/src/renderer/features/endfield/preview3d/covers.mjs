import { t } from "../../../../shared/i18n/index.mjs";
import { createScene, frame } from "./scene.mjs";
import { modelControls, enabled } from "./variants.mjs";

async function renderCover(canvas, data, signal) {
  const { parts, defaults } = modelControls(data);
  const visible = parts.filter(part => enabled(part, defaults));
  if (!visible.length) return null;
  const scene = createScene(canvas, data);
  try {
    await scene.loadTextures();
    signal.throwIfAborted();
    const camera = frame(visible);
    const hidden = new Set(parts.filter(part => !enabled(part, defaults)));
    scene.draw(camera, { hidden, wire: false, materials: true });
    // Copy in this turn, before WebGL releases the back buffer. Never save an empty view.
    const output = document.createElement("canvas");
    output.width = canvas.width;
    output.height = canvas.height;
    const ctx = output.getContext("2d");
    ctx.drawImage(canvas, 0, 0);
    const pixels = ctx.getImageData(0, 0, output.width, output.height).data;
    let coverage = 0;
    for (let i = 3; i < pixels.length && coverage < 64; i += 4) if (pixels[i]) coverage++;
    if (coverage < 64) return null;
    ctx.globalCompositeOperation = "destination-over";
    const gradient = ctx.createRadialGradient(480, 315, 20, 480, 315, 620);
    gradient.addColorStop(0, "#485266");
    gradient.addColorStop(1, "#181c27");
    ctx.fillStyle = gradient;
    ctx.fillRect(0, 0, output.width, output.height);
    const jpeg = await new Promise(resolve => output.toBlob(resolve, "image/jpeg", .91));
    if (!jpeg) throw Error(t("mods.efmr3d.badCover"));
    return new Uint8Array(await jpeg.arrayBuffer());
  } finally { scene.dispose(); }
}

async function generate(characterName, modName, getCanvas, signal) {
  const session = crypto.randomUUID();
  const call = (action, payload) => window.api.efmrPreview3D({ session, action, batch: true, characterName, modName, ...payload });
  const cancel = () => { void call("close"); };
  signal.addEventListener("abort", cancel, { once: true });
  try {
    const source = await call("open");
    if (!source.models?.length) return source;
    let error;
    for (const [model, item] of source.models.entries()) {
      signal.throwIfAborted();
      const data = await call("load", { model, lod: item.lods[0] });
      signal.throwIfAborted();
      if (data.error) { error = data.error; continue; }
      const bytes = await renderCover(getCanvas(), data, signal);
      signal.throwIfAborted();
      if (bytes) return await call("save", { bytes });
    }
    return { error: error || t("mods.efmr3d.noMesh") };
  } finally {
    signal.removeEventListener("abort", cancel);
    if (!signal.aborted) await call("close");
  }
}

export async function generateCovers(characterName, signal, report) {
  const result = await window.api.getMods(characterName);
  if (!result?.success) throw Error(result?.error || t("mods.errors.read"));
  const mods = result.mods.filter(mod => mod.loader === "efmr" && !mod.previewUrl);
  let canvas;
  const getCanvas = () => canvas ??= Object.assign(document.createElement("canvas"), { width: 960, height: 720 });
  let done = 0, saved = 0;
  const skipped = [];
  const update = name => report({ done, saved, skipped: [...skipped], total: mods.length, name });
  try {
    for (const mod of mods) {
      if (signal.aborted) break;
      const name = mod.displayName || mod.name;
      update(name);
      try {
        const result = await generate(characterName, mod.name, getCanvas, signal);
        if (result.saved) saved++;
        else if (!signal.aborted) skipped.push({ name, reason: result.error || t("mods.efmr3d.protected") });
      } catch (error) {
        if (signal.aborted) break;
        skipped.push({ name, reason: error.message });
        if (error.message === t("mods.efmr3d.webgl")) throw error;
      }
      done++;
    }
    update("");
  } finally {
    canvas?.getContext("webgl2")?.getExtension("WEBGL_lose_context")?.loseContext();
  }
}
