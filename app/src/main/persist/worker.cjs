"use strict";
const { workerData: { dataRoot, ctx, dirs, refresh, enabled }, parentPort } = require("node:worker_threads");
process.env.QAQR_DATA_DIR = dataRoot;
const store = require("../mods/store.cjs");
const migration = require("./migration.cjs");
const runtime = require("./runtime.cjs");
const history = require("./history.cjs");
try {
  history.recover(ctx);
  const first = migration.migrate(ctx);
  if (!first && (refresh || dirs.length)) store.transaction(() => {
    if (refresh) migration.indexDirectory(ctx, ctx.mods);
    else for (const dir of dirs) migration.indexDirectory(ctx, dir);
  });
  if (enabled) runtime.sync(ctx);
  parentPort.postMessage(true);
} finally {
  store.close();
}
