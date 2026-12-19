"use strict";

const path = require("node:path");
const { Worker } = require("node:worker_threads");

function scan(paths) {
  return new Promise((resolve, reject) => {
    const worker = new Worker(path.join(__dirname, "capability-worker.cjs"), { workerData: paths });
    worker.once("message", resolve);
    worker.once("error", reject);
    worker.once("exit", () => reject(Error("Capability worker exited without a result")));
  });
}

// At most one package verification at a time, even during navigation.
// An enable/disable that races a scan also invalidates its pending result.
function createCapabilityQuery(paths, inspect = scan) {
  let cached = null, pending = null, generation = 0;
  function read(refresh = false) {
    if (pending) return pending;
    if (!refresh && cached && Date.now() - cached.checkedAt < 120000) return Promise.resolve(cached);
    const started = generation;
    pending = inspect(paths()).finally(() => { pending = null; }).then(matrix => {
      if (started !== generation) return read(true);
      cached = { ...matrix, checkedAt: Date.now() };
      return cached;
    });
    return pending;
  }
  return { read, invalidate() { generation++; cached = null; } };
}

module.exports = { createCapabilityQuery };
