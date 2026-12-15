"use strict";

const { parentPort, workerData } = require("node:worker_threads");
if (workerData?.dataRoot) process.env.QAQR_DATA_DIR = workerData.dataRoot;
const { inspectAppearance } = require("./appearance.cjs");

parentPort.on("message", ({ id, action, entries, modDirs, sections }) => {
  try {
    const result = action === "conflicts" ? require("./deployment.cjs").findConflicts(entries).map(({ id, hash, mods }) => ({ id, hash, mods })) : modDirs.map(dir => inspectAppearance(dir, sections));
    parentPort.postMessage({ id, result });
  } catch (error) {
    parentPort.postMessage({ id, error: error.message });
  }
});
