"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { Worker } = require("node:worker_threads");
const { t } = require("../../../../shared/i18n/core.cjs");
const { isPathInsideDirectory } = require("../../../system/paths.cjs");
const { getGameLoader } = require("../../definitions.cjs");
const settings = require("../../settings.cjs");
const loaders = require("../../../mods/loaders.cjs");
const { CUSTOM } = require("../../../mods/preview-gallery.cjs");
const { hasCover, saveCover } = require("./covers.cjs");

function resolveRoot(resolvePreviewMod, { characterName, modName, batch }) {
  if (settings.getActiveGameScopeId() === "endfield") {
    const { modPath, companion, options } = resolvePreviewMod(characterName, modName, "endfield");
    const id = companion?.loader.id || loaders.primaryFields("endfield").loader;
    if (id === "efmr") {
      const root = fs.realpathSync.native(loaders.loaderModsRoot("endfield", getGameLoader("endfield", id)));
      const actual = fs.realpathSync.native(modPath);
      if (isPathInsideDirectory(actual, root) && path.relative(root, actual)) {
        // Old manager versions kept primary Mod covers in the character image directory.
        // The detail panel can still show them even if the list has no previewUrl.
        if (batch && !companion) {
          const character = require("../../../characters/directories.cjs").getCanonicalCharacterConfigKey(characterName, "endfield");
          const directory = path.join(require("../../../characters/images.cjs").IMAGES_PATH, character);
          const prefix = modName.replace(/[<>:"/\\|?*]/g, "_") + "_preview";
          if (fs.existsSync(directory) && fs.readdirSync(directory).some(file => file.startsWith(prefix) && /\.(png|jpe?g|webp|gif)$/i.test(file))) {
            return { root: actual, legacy: true };
          }
        }
        return { root: actual, options };
      }
    }
  }
  throw Error(t("mods.efmr3d.wrongMod"));
}

// One catalog per open viewer. Only numeric selections can be sent to the worker after opening.
function register(ipc, resolvePreviewMod, notifyPreviewChanged) {
  const interactive = new Map(), covers = new Map();
  ipc.handle("efmr:preview-3d", async ({ sender }, request) => {
    const expired = { error: t("mods.efmr3d.expired") };
    try {
      const { action, session, model, lod, batch, characterName, modName } = request;
      const viewers = batch ? covers : interactive;
      if (typeof session !== "string" || !session || session.length > 80) return expired;
      const current = viewers.get(sender);
      if (action !== "open") {
        if (current?.session !== session) return expired;
        if (action === "close") return current.stop();
        if (batch && action === "save" && current.loaded) {
          const { root, options, legacy } = resolveRoot(resolvePreviewMod, request);
          if (root !== current.root) return expired;
          if (legacy) return { skipped: true };
          const image = saveCover(root, options, request.bytes);
          if (!image) return { skipped: true };
          notifyPreviewChanged(characterName, modName, "endfield", image, CUSTOM, true);
          return { saved: true };
        }
        if (action === "load" && Number.isSafeInteger(model) && Number.isSafeInteger(lod)) {
          const result = await current.ask({ model, lod, cover: !!batch });
          current.loaded = !!result.meshes?.length;
          return result;
        }
        return expired;
      }
      const { root, options, legacy } = resolveRoot(resolvePreviewMod, request);
      current?.stop();
      if (batch && (legacy || hasCover(root, options))) return { skipped: true };
      const worker = new Worker(path.join(__dirname, "worker.cjs"), { workerData: root });
      let pending;
      const finish = result => {
        if (pending) {
          clearTimeout(pending.timer);
          pending.resolve(result);
          pending = null;
        }
      };
      const stop = () => {
        if (viewers.get(sender)?.stop !== stop) return;
        viewers.delete(sender);
        sender.removeListener("destroyed", stop);
        sender.removeListener("did-navigate", stop);
        worker.terminate();
        finish(expired);
      };
      const ask = selection => new Promise(resolve => {
        if (pending) return resolve(expired);
        pending = { resolve, timer: setTimeout(stop, 45000) };
        worker.postMessage(selection);
      });
      viewers.set(sender, { session, stop, ask, root });
      sender.once("destroyed", stop);
      sender.once("did-navigate", stop);
      worker.on("message", finish);
      worker.once("error", stop);
      worker.once("exit", stop);
      const result = await ask(null);
      if (result.error) stop();
      return result;
    } catch (error) {
      return { error: error.code ? t("mods.efmr3d.unreadable") : error.message };
    }
  });
}

module.exports = { register };
