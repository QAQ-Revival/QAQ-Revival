"use strict";

const { parentPort, workerData } = require("node:worker_threads");
const { deploy, markerFingerprint } = require("./deployment.cjs");
const { evaluate } = require("./bundle-cache.cjs");

// Launch preparation owns the deployment for the lifetime of this worker.
// Keep the file lists, binding maps and marker here, off the Electron thread.
const { cached, current, dataRoot, ...options } = workerData;
if (dataRoot) process.env.QAQR_DATA_DIR = dataRoot;
let fingerprint;
const marker = deploy({
  ...options,
  canReuseBuild(resourceFingerprint) {
    fingerprint = resourceFingerprint;
    return evaluate(cached, { ...current, resourceFingerprint }).unchanged;
  }
});
if (!marker) parentPort.postMessage({ fingerprint: null });
else {
  const { owner, modCount, fileCount, updatedAt } = marker;
  parentPort.postMessage({ fingerprint: fingerprint || markerFingerprint(marker), summary: { owner, modCount, fileCount, updatedAt } });
}
