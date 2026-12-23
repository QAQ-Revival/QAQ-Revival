"use strict";

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");

const SCHEMA = 3;
const GENERATION = /^incremental-bundle-build-v\d+$/;
// Schema 2 recorded the tools package hash instead; every build that wrote it came from this generation.
const SCHEMA_2_GENERATION = "incremental-bundle-build-v1";

// The worker checks each bundle it reuses by content: the game original, the ordered inputs and the
// bundle's own bytes. A rebuilt tools package therefore keeps the bundles. Its hash changes with
// every build (source commit, binaries that are not reproducible), so it cannot be the cache key.
// The tools declare a new incremental-bundle-build generation when the same inputs must produce
// different bundles; only that starts over. A package without one keeps the whole-package rule.
function buildGeneration(manifest) {
  const declared = Array.isArray(manifest?.capabilities) ? manifest.capabilities.find(name => GENERATION.test(name)) : null;
  return declared || crypto.createHash("sha256").update(JSON.stringify(manifest)).digest("hex");
}
function recordedGeneration(state) {
  if (state?.schemaVersion === SCHEMA) return state.buildGeneration || null;
  return state?.schemaVersion === 2 ? SCHEMA_2_GENERATION : null;
}
// reusable: the worker may take bundles from this build, also for a game that moved, since it
// compares every original by content. unchanged: the build can be used as it is.
// Another version of the game's bundles is always built for. The game puts updated bundles beside
// those it was installed with, so the originals a build was made from can all still be there,
// unchanged, while the game no longer loads them. Bundles whose original stayed the same are kept.
// A build that left Mods out is tried again only then, or when the tools can take more of them:
// trying on every launch made each one a build of its own.
function evaluate(state, { generation, gamePath, resourceFingerprint, gameVersion, partialBindings }) {
  const previous = recordedGeneration(state);
  const same = !!generation && previous === generation;
  // v2 explicitly rechecks the texture layout of v1 bundles before reuse.
  // The index may be migrated in place, but its old manifest cannot launch.
  // v3 verifies the HD flag per rebuilt package. Switching the stock option
  // must not wipe the entire on-disk cache, including unrelated audio and UI.
  const v3 = /^incremental-bundle-build-v3(?:\+stock)?$/;
  const v4 = /^incremental-bundle-build-v[4567](?:\+stock)?(?:\+[0-9a-f]{16})?$/;
  const reusable = same || (previous === SCHEMA_2_GENERATION && generation === "incremental-bundle-build-v2") ||
    ((v3.test(generation) || v4.test(generation)) && (previous === "incremental-bundle-build-v2" || v3.test(previous))) ||
    (v4.test(generation) && v4.test(previous));
  const settled = (state?.gameVersion || "") === (gameVersion || "") &&
    (!state?.skippedMods?.length || (!!gameVersion && !!state.partialBindings === !!partialBindings));
  return { reusable, unchanged: same && settled && state.gamePath === gamePath && state.resourceFingerprint === resourceFingerprint };
}
function record({ generation, gamePath, resourceFingerprint, gameVersion, partialBindings }, { bundleCount, resourceCount, skippedMods = [] }) {
  return { schemaVersion: SCHEMA, resourceFingerprint, buildGeneration: generation, gamePath, gameVersion, ...(partialBindings ? { partialBindings } : {}), bundleCount, resourceCount, skippedMods };
}
// The state of a directory while it is built in: its bundles are of this generation and may be
// taken over, but it is not a build to launch from.
function started({ generation, gamePath }) {
  return { schemaVersion: SCHEMA, buildGeneration: generation, gamePath, building: true };
}

// What builds of earlier versions left in the data root when they did not reach their end. Those
// worked in a directory of their own and moved it into place; their bundles are still taken over.
const LEFTOVER = /^(?:\.qaqr-bundles-[a-z0-9_]{8}|bundle-build-[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})$/;
function leftoverBuilds(root) {
  try {
    // A linked directory is not a real one here, so it is neither read nor removed.
    return fs.readdirSync(root, { withFileTypes: true }).filter(entry => entry.isDirectory() && LEFTOVER.test(entry.name)).map(entry => path.join(root, entry.name)).sort();
  } catch { return []; }
}
function discard(directories) {
  for (const directory of directories) {
    try { fs.rmSync(directory, { recursive: true, force: true }); }
    catch { /* Still in use; the next finished build removes it. */ }
  }
}

module.exports = { buildGeneration, evaluate, record, started, leftoverBuilds, discard };
