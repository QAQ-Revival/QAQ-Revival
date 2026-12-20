"use strict";

const { parentPort, workerData } = require("node:worker_threads");
const { t } = require("../../../../shared/i18n/core.cjs");
const { catalog } = require("./catalog.cjs");
const { loadModel } = require("./mesh.cjs");

let source;
parentPort.on("message", selection => {
  try {
    if (!selection) {
      source = catalog(workerData);
      parentPort.postMessage({ models: source.models.map(({ name, levels }) => ({
        name, lods: Array.from(levels.keys()).sort((a, b) => a - b)
      })) });
      return;
    }
    const draws = source.models[selection.model]?.levels.get(selection.lod);
    if (!draws) throw Error(t("mods.efmr3d.expired"));
    const result = loadModel(workerData, draws, selection);
    const buffers = result.meshes.flatMap(mesh => [mesh.positions, mesh.normals, mesh.indices, mesh.uv, ...mesh.shapes.map(shape => shape.delta)])
      .concat(result.textures.map(texture => texture.data)).filter(Boolean);
    parentPort.postMessage(result, [...new Set(buffers.map(view => view.buffer))]);
  } catch (error) {
    parentPort.postMessage({ error: error.code ? t("mods.efmr3d.unreadable") : error.message });
  }
});
