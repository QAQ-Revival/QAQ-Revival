"use strict";

// Rewrites selected DDS textures in place through a conversion backend, one backed-up run at a time.
//
// A backend is { id, label, probe() -> { available, reason? }, convert(job) }, where a job is
//   { input, output, format, width, height, mips, signal }:
//   input   the untouched original (a copy in the backup folder), never written
//   output  a new file the backend creates; nothing else may be written
//   format  DXGI name without the prefix, e.g. "BC7_UNORM_SRGB", "BC5_UNORM", or the source format to keep it
//   width, height  the size to produce (equal to the source, or one step down)
//   mips    the number of levels to produce, 1 for none
//   signal  an AbortSignal; the backend stops and rejects when it fires
// The result must be a DDS that matches the request exactly, or the run is undone.
//
// Safety: an original is copied and verified before it is touched; each file is swapped in with a rename of a
// finished copy beside it; a failure or cancel puts every file of the run back from its backup and verifies it.
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const formats = require("./formats.cjs");

const MANIFEST = "manifest.json";

async function hashFile(file) {
  const hash = crypto.createHash("sha256");
  for await (const chunk of fs.createReadStream(file)) hash.update(chunk);
  return hash.digest("hex");
}

const inside = (root, file) => {
  const relative = path.relative(path.resolve(root), path.resolve(file));
  return !!relative && !relative.startsWith("..") && !path.isAbsolute(relative);
};

// Puts `source` at `target` through a sibling temporary file and a rename, so `target` is never half written.
async function swapIn(source, target, tag) {
  const temporary = `${target}.${tag}.qaqr-new`;
  try {
    await fs.promises.copyFile(source, temporary);
    await fs.promises.rename(temporary, target);
  } finally {
    await fs.promises.rm(temporary, { force: true });
  }
}

async function readDdsHeader(file) {
  const { size } = await fs.promises.stat(file);
  return formats.readHeader(file, size);
}

function runId(now) {
  const stamp = new Date(now).toISOString().replace(/[-:]/g, "").replace("T", "-").slice(0, 15);
  return `${stamp}-${crypto.randomBytes(3).toString("hex")}`;
}

// backupRoot: the folder that holds one subfolder per run. roots: the Mod folders a file must sit in.
function createOptimizer({ backupRoot, backend = null, now = Date.now }) {
  let active = null;
  const runDir = id => {
    if (!/^[\w-]+$/.test(String(id))) throw Error("Invalid run");
    return path.join(backupRoot, id);
  };
  const readManifest = async id => JSON.parse(await fs.promises.readFile(path.join(runDir(id), MANIFEST), "utf8"));
  const writeManifest = async manifest => {
    const file = path.join(runDir(manifest.id), MANIFEST);
    await fs.promises.writeFile(`${file}.tmp`, JSON.stringify(manifest, null, 2));
    await fs.promises.rename(`${file}.tmp`, file);
  };

  async function status() {
    if (!backend) return { available: false, reason: "noBackend" };
    try {
      const probe = await backend.probe();
      return { available: !!probe?.available, reason: probe?.available ? null : probe?.reason || "unavailable", backend: backend.label || backend.id };
    } catch (error) {
      return { available: false, reason: "unavailable", detail: error.message };
    }
  }

  // Restores every replaced entry from its backup and checks the bytes. Returns the entries it could not restore.
  async function putBack(manifest, entries, tag) {
    const failed = [];
    for (const entry of [...entries].reverse()) {
      const backup = path.join(runDir(manifest.id), entry.backup);
      try {
        await swapIn(backup, entry.path, tag);
        if (await hashFile(entry.path) !== entry.hashBefore) throw Error("verify");
        entry.state = "restored";
      } catch (error) {
        entry.state = "restoreFailed";
        entry.error = error.message;
        failed.push(entry);
      }
    }
    return failed;
  }

  // items: [{ path, size, mtimeMs, plan: { format, width, height, mips } }] from a scan, already judged eligible.
  async function run({ items, roots, onProgress = () => {}, label = "" }) {
    if (active) throw Error("busy");
    const state = await status();
    if (!state.available) throw Error(state.reason);
    const controller = new AbortController();
    const id = runId(now());
    const manifest = { version: 1, id, label, createdAt: new Date(now()).toISOString(), backend: backend.id, status: "running", entries: [] };
    active = { id, controller };
    const dir = runDir(id);
    const report = (done, current) => onProgress({ runId: id, done, total: items.length, current });
    try {
      await fs.promises.mkdir(path.join(dir, "files"), { recursive: true });
      await fs.promises.mkdir(path.join(dir, "work"), { recursive: true });
      await writeManifest(manifest);
      for (let index = 0; index < items.length; index += 1) {
        const item = items[index];
        report(index, item.path);
        if (controller.signal.aborted) throw Object.assign(Error("canceled"), { canceled: true });
        const entry = { path: item.path, backup: path.join("files", `${index}${path.extname(item.path)}`), plan: item.plan, state: "pending" };
        manifest.entries.push(entry);
        if (!roots.some(root => inside(root, item.path)) || path.extname(item.path).toLowerCase() !== ".dds") {
          Object.assign(entry, { state: "skipped", reason: "outside" });
          continue;
        }
        const stat = await fs.promises.stat(item.path).catch(() => null);
        if (!stat || stat.size !== item.size || Math.round(stat.mtimeMs) !== Math.round(item.mtimeMs)) {
          Object.assign(entry, { state: "skipped", reason: "changed" });
          continue;
        }
        const backup = path.join(dir, entry.backup);
        await fs.promises.copyFile(item.path, backup, fs.constants.COPYFILE_EXCL);
        entry.hashBefore = await hashFile(item.path);
        if (await hashFile(backup) !== entry.hashBefore) throw Error("backupVerify");
        entry.sizeBefore = stat.size;
        entry.state = "backedUp";
        await writeManifest(manifest);
        const output = path.join(dir, "work", `${index}.dds`);
        await backend.convert({ input: backup, output, ...item.plan, signal: controller.signal });
        const produced = await readDdsHeader(output);
        if (produced.error || produced.format !== item.plan.format || produced.width !== item.plan.width || produced.height !== item.plan.height || produced.mips !== item.plan.mips) {
          throw Error("outputMismatch");
        }
        // From here the original may already be gone, so a failure puts the backup back.
        entry.state = "swapping";
        await swapIn(output, item.path, id);
        entry.hashAfter = await hashFile(item.path);
        entry.sizeAfter = (await fs.promises.stat(item.path)).size;
        entry.state = "replaced";
        await fs.promises.rm(output, { force: true });
        await writeManifest(manifest);
      }
      report(items.length, null);
      const replaced = manifest.entries.filter(entry => entry.state === "replaced");
      await fs.promises.rm(path.join(dir, "work"), { recursive: true, force: true });
      if (!replaced.length) {
        await fs.promises.rm(dir, { recursive: true, force: true });
        return { runId: null, replaced: 0, skipped: manifest.entries.length };
      }
      manifest.status = "completed";
      await writeManifest(manifest);
      return summary(manifest);
    } catch (error) {
      const replaced = manifest.entries.filter(entry => entry.state === "replaced" || entry.state === "swapping");
      const failed = await putBack(manifest, replaced, id);
      manifest.status = failed.length ? "rollbackFailed" : "rolledBack";
      manifest.error = error.message;
      if (failed.length) {
        await writeManifest(manifest).catch(() => {});
      } else {
        await fs.promises.rm(dir, { recursive: true, force: true }).catch(() => {});
      }
      throw Object.assign(Error(error.canceled ? "canceled" : error.message), { canceled: !!error.canceled, rolledBack: !failed.length, runId: failed.length ? id : null });
    } finally {
      active = null;
    }
  }

  function cancel() {
    active?.controller.abort();
    return !!active;
  }

  function summary(manifest) {
    const replaced = manifest.entries.filter(entry => entry.state === "replaced");
    return {
      runId: manifest.id,
      label: manifest.label,
      createdAt: manifest.createdAt,
      status: manifest.status,
      replaced: replaced.length,
      skipped: manifest.entries.filter(entry => entry.state === "skipped").length,
      sizeBefore: replaced.reduce((sum, entry) => sum + (entry.sizeBefore || 0), 0),
      sizeAfter: replaced.reduce((sum, entry) => sum + (entry.sizeAfter || 0), 0)
    };
  }

  async function listRuns() {
    let entries;
    try {
      entries = await fs.promises.readdir(backupRoot, { withFileTypes: true });
    } catch {
      return [];
    }
    const runs = [];
    for (const entry of entries) {
      if (!entry.isDirectory() || entry.name === active?.id) continue;
      try {
        runs.push(summary(await readManifest(entry.name)));
      } catch { /* Not a run folder. */ }
    }
    return runs.sort((a, b) => String(b.createdAt).localeCompare(String(a.createdAt)));
  }

  // Puts a run's originals back. A file changed since the run is left alone and reported.
  async function restore(id) {
    if (active) throw Error("busy");
    const manifest = await readManifest(id);
    const pending = manifest.entries.filter(entry => ["replaced", "restoreFailed", "conflict"].includes(entry.state));
    const ready = [], conflicts = [];
    for (const entry of pending) {
      const current = await hashFile(entry.path).catch(() => null);
      if (current === entry.hashBefore) entry.state = "restored";
      else if (current === entry.hashAfter || current === null) ready.push(entry);
      else {
        entry.state = "conflict";
        conflicts.push(entry.path);
      }
    }
    const failed = await putBack(manifest, ready, `restore-${id}`);
    manifest.status = failed.length || conflicts.length ? "partlyRestored" : "restored";
    if (manifest.status === "restored") await fs.promises.rm(runDir(id), { recursive: true, force: true });
    else await writeManifest(manifest);
    return { restored: manifest.entries.filter(entry => entry.state === "restored").length, failed: failed.length, conflicts };
  }

  // Drops a run's backups. Its converted files stay as they are.
  async function discard(id) {
    if (active?.id === id) throw Error("busy");
    await readManifest(id);
    await fs.promises.rm(runDir(id), { recursive: true, force: true });
  }

  return { status, run, cancel, listRuns, restore, discard, busy: () => !!active };
}

module.exports = { createOptimizer, hashFile };
