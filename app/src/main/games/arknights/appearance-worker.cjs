"use strict";

const { parentPort, workerData } = require("node:worker_threads");
if (workerData?.dataRoot) process.env.QAQR_DATA_DIR = workerData.dataRoot;
const { inspectAppearance, inspectSubjectEntries } = require("./appearance.cjs");

parentPort.on("message", ({ id, action, entries, modDirs, sections }) => {
  try {
    let result;
    if (action === "subjects") result = inspectSubjectEntries(entries);
    else if (action === "conflicts") result = require("./deployment.cjs").findConflicts(entries).map(({ id, hash, mods, bundle }) => ({ id, hash, mods, bundle }));
    else result = modDirs.map(dir => inspectAppearance(dir, sections));
    parentPort.postMessage({ id, result });
  } catch (error) {
    parentPort.postMessage({ id, error: error.message });
  }
});
