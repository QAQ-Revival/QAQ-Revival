"use strict";

// Installing a finished download again, without downloading it again: once more after a failed import, or to
// another loader, character or way of importing. The file is what the download left in the download folder; it
// stays there until the task is deleted with its files or the folder is cleaned (Settings > Maintenance).
const fs = require("node:fs");
const path = require("node:path");
const i18n = require("../../shared/i18n/core.cjs");

const MARKET_ARCHIVE = /\.(zip|rar|7z|mp4)$/i;
const fail = key => Error(i18n.t(`downloads.reinstall.errors.${key}`));

// `archive` and `mega` give the two stored download managers, `cacheDir` the download folder and `loaderIds` the
// loaders a game has now; `removePath` takes a file away the way the download managers do.
function createReinstall({ archive, mega, cacheDir, loaderIds, removePath }) {
  // A market download is one file directly in the download folder, named by the download itself.
  function marketFile(archivePath) {
    const file = String(archivePath || "").trim();
    const root = cacheDir();
    if (!file || !root || !path.isAbsolute(file)) throw fail("missing");
    const resolved = path.resolve(file);
    if (path.dirname(resolved).toLowerCase() !== path.resolve(root).toLowerCase() || !MARKET_ARCHIVE.test(resolved)) throw fail("outside");
    let stat;
    try { stat = fs.lstatSync(resolved); } catch { throw fail("missing"); }
    if (!stat.isFile()) throw fail("missing");
    return resolved;
  }
  // The paths to scan for an import, and the loader to install to ("" leaves it to the import).
  function sourcePaths({ provider, taskId, archivePath, gameId, loader } = {}) {
    const chosen = typeof loader === "string" ? loader : "";
    if (chosen && !loaderIds(gameId).includes(chosen)) throw fail("loader");
    let paths;
    if (provider === "archive") paths = archive().importPaths({ taskId }).paths;
    else if (provider === "mega") paths = mega().importPaths({ taskId }).paths;
    else paths = [marketFile(archivePath)];
    return { paths, loader: chosen };
  }
  // A market download keeps its file after an install. Deleting its task with files takes the file away, unless a
  // stored download names the same file.
  async function removeMarketArchive({ archivePath } = {}) {
    let file;
    try { file = marketFile(archivePath); } catch { return { removed: false }; }
    const referenced = new Set([...archive().referencedPaths(), ...mega().referencedPaths()].map(item => path.resolve(item).toLowerCase()));
    if (referenced.has(file.toLowerCase())) return { removed: false };
    await removePath(file);
    return { removed: true };
  }
  return { sourcePaths, removeMarketArchive };
}

function registerIpc({ ipcMain, ...options }) {
  const reinstall = createReinstall(options);
  for (const [channel, action] of [["downloads:source-paths", reinstall.sourcePaths], ["market:remove-downloaded-archive", reinstall.removeMarketArchive]]) {
    ipcMain.handle(channel, async (_event, payload) => {
      try {
        return { success: true, ...(await action(payload || {})) };
      } catch (error) {
        return { success: false, error: error?.message || String(error) };
      }
    });
  }
  return reinstall;
}

module.exports = { createReinstall, registerIpc };
