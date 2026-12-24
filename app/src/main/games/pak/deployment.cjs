"use strict";

// Puts the enabled Mods' packages into the game for one run and takes them out again.
// They go into one folder of QAQR's own below Content\Paks; the game mounts packages from any folder there. Links
// are used where both sides share a volume, copies otherwise. The library itself is never touched.
const fs = require("node:fs");
const path = require("node:path");
const { packages, plainName } = require("./files.cjs");
const RECORD = "deployment.json";
const isRealDirectory = file => {
  const stat = fs.lstatSync(file, { throwIfNoEntry: false });
  return !!stat && stat.isDirectory() && !stat.isSymbolicLink();
};
async function place(source, target) {
  await fs.promises.mkdir(path.dirname(target), { recursive: true });
  try {
    await fs.promises.link(source, target);
    return "link";
  } catch (error) {
    if (!["EXDEV", "EPERM", "EACCES", "ENOTSUP", "EMLINK", "EINVAL", "UNKNOWN", "EISDIR"].includes(error.code)) throw error;
    await fs.promises.copyFile(source, target, fs.constants.COPYFILE_EXCL);
    return "copy";
  }
}
// `stateRoot` holds the record of what is in the game. `folder` is QAQR's folder below Paks, as path segments.
function createPakDeployment({ stateRoot, folder }) {
  const record = path.join(stateRoot, RECORD);
  function read() {
    try {
      const value = JSON.parse(fs.readFileSync(record, "utf8"));
      return value && typeof value.target === "string" && Array.isArray(value.extras) ? value : null;
    } catch {
      return null;
    }
  }
  function write(value) {
    fs.mkdirSync(stateRoot, { recursive: true });
    fs.writeFileSync(record + ".tmp", JSON.stringify(value, null, 2));
    fs.renameSync(record + ".tmp", record);
  }
  // Only a folder with QAQR's own name below a Paks folder is ever removed, and never through a link.
  const owned = target => path.isAbsolute(target) && folder.every((part, index) => path.normalize(target).split(path.sep).at(index - folder.length) === part) &&
    path.normalize(target).split(path.sep).at(-folder.length - 1)?.toLowerCase() === "paks";
  async function clear() {
    const current = read();
    if (!current) return { removed: 0 };
    if (owned(current.target) && isRealDirectory(current.target)) await fs.promises.rm(current.target, { recursive: true, force: true, maxRetries: 4, retryDelay: 250 });
    for (const extra of current.extras) {
      // A file that is no longer the one put there belongs to someone else now.
      if (extra?.file && require("./hash.cjs").fileHash(extra.file) === extra.sha256) await fs.promises.rm(extra.file, { force: true });
    }
    // The folders around them stay when they hold anything else.
    const parents = [...folder.slice(0, -1).map((_, index) => path.join(current.target, ...Array(index + 1).fill(".."))), ...current.extras.map(extra => extra?.madeFolder)];
    for (const parent of parents.filter(Boolean)) await fs.promises.rmdir(parent).catch(() => {});
    await fs.promises.rm(record, { force: true });
    return { removed: current.files || 0 };
  }
  // mods: [{ character, name, path }]; extras: [{ source, file, sha256 }] single files the loader needs in the game.
  async function deploy({ paks, mods, extras = [] }) {
    await clear();
    const target = path.join(paks, ...folder);
    if (fs.lstatSync(target, { throwIfNoEntry: false })) {
      if (!isRealDirectory(target)) throw Object.assign(Error(target), { code: "PAK_TARGET_TAKEN" });
      await fs.promises.rm(target, { recursive: true, force: true });
    }
    const state = { target, files: 0, extras: [] }, skipped = [];
    // Written before anything is put in, so an interrupted run is still taken out.
    write(state);
    for (const mod of mods) {
      const all = packages(mod.path), ready = all.filter(item => item.complete);
      if (ready.length < all.length || !ready.length) skipped.push({ character: mod.character, name: mod.name, packages: all.filter(item => !item.complete).map(item => item.name) });
      const base = path.join(target, `${mod.character} - ${mod.name}`);
      for (const item of ready) for (const relative of Object.values(item.files)) {
        await place(path.join(mod.path, relative), path.join(base, path.dirname(relative), plainName(path.basename(relative))));
        state.files += 1;
      }
    }
    for (const extra of extras) {
      if (fs.existsSync(extra.file)) {
        // The same file from an earlier version of QAQR counts as this one's; anything else is left alone.
        if (require("./hash.cjs").fileHash(extra.file) === extra.sha256) state.extras.push({ file: extra.file, sha256: extra.sha256, madeFolder: path.dirname(extra.file) });
        continue;
      }
      state.extras.push({ file: extra.file, sha256: extra.sha256, madeFolder: path.dirname(extra.file) });
      write(state);
      await fs.promises.mkdir(path.dirname(extra.file), { recursive: true });
      await fs.promises.copyFile(extra.source, extra.file, fs.constants.COPYFILE_EXCL);
    }
    write(state);
    return { target, files: state.files, skipped };
  }
  return { deploy, clear, read };
}
module.exports = { createPakDeployment };
