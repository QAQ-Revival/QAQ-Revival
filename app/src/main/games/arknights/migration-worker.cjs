"use strict";

const { parentPort, workerData } = require("node:worker_threads");
const { dataRoot, deploy, ...options } = workerData;
if (dataRoot) process.env.QAQR_DATA_DIR = dataRoot;

let last = 0;
try {
  if (deploy) require("./deployment.cjs").deploy(deploy);
  const result = deploy ? null : require("./migration.cjs").migrate({
    ...options,
    progress(done, total) {
      if (done !== total && Date.now() - last < 100) return;
      last = Date.now();
      parentPort.postMessage({ done, total });
    }
  });
  parentPort.postMessage({ result });
} catch (error) {
  parentPort.postMessage({ error: error.message });
} finally {
  require("../../mods/store.cjs").close();
}
