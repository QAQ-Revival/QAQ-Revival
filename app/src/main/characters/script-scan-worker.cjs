"use strict";

// Reads every script of a library, which can take a while, off the main thread.
const { parentPort, workerData } = require("node:worker_threads");
parentPort.postMessage(require("./script-paths.cjs").scan(workerData));
