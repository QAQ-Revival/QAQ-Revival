"use strict";

const { parentPort, workerData } = require("node:worker_threads");
if (workerData?.dataRoot) process.env.QAQR_DATA_DIR = workerData.dataRoot;
const { inspectAppearance, inspectSubjectEntries } = require("./appearance.cjs");
const path = require("node:path");
const cache = workerData?.dataRoot && workerData.lane !== "preview" && require("./library-cache.cjs").createLibraryCache(
  path.join(workerData.dataRoot, "Manager", "cache", "arknights"), workerData.lane
);
// An operator can be opened before the first full list has returned.
// Supply the small reverse index first, separately from display metadata.
if (cache && workerData.lane === "library") parentPort.postMessage({ routes: cache.routes() });

parentPort.on("message", ({ id, action, entries, modDirs, sections, options, task }) => {
  try {
    let result;
    if (action === "preview") {
      if (task === "cover") result = require("./art-cover.cjs").coverFile(options.dir, options.key, options.storyId, options.images);
      if (task === "listing") result = require("./game-bundles.cjs").gameBundles(options.gamePath, options.prefix);
      if (task === "bundle") result = require("./game-bundles.cjs").bundleInfo(options);
      if (task === "mod") result = require("./preview.cjs").modSource(options);
    } else if (action === "subjects") {
      if (!cache || !options) result = inspectSubjectEntries(entries);
      else {
        const routes = [];
        result = cache.batch(options, get => inspectSubjectEntries(entries, get, routes));
        result.routes = routes;
      }
    }
    else if (action === "conflicts") result = require("./deployment.cjs").findConflicts(entries).map(({ id, hash, mods, bundle }) => ({ id, hash, mods, bundle }));
    else if (cache) {
      const variant = JSON.stringify(sections.map(({ sectionId, kind, aliases }) => [sectionId, kind, aliases]));
      result = cache.batch({}, get => modDirs.map(dir =>
        get(dir, variant, listing => inspectAppearance(dir, sections, listing)))).result;
    } else result = modDirs.map(dir => inspectAppearance(dir, sections));
    parentPort.postMessage({ id, result });
  } catch (error) {
    parentPort.postMessage({ id, error: error.message });
  }
});
