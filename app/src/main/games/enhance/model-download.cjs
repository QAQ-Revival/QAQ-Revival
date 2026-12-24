"use strict";

// The DLSS 5 model from GitHub, on the user's request. NVIDIA has no public download of it: the release is a third
// party's copy of NVIDIA's own signed file. Archive and library are pinned by hash, and the library then passes the
// same NVIDIA signature check as a file the user picks.
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const AdmZip = require("adm-zip");
const i18n = require("../../../shared/i18n/core.cjs");
const MODEL = {
  version: "310.9.16",
  page: "https://github.com/RankFTW/rhi-repo/releases/tag/dlssnr-310.9.16-nvidia",
  url: "https://github.com/RankFTW/rhi-repo/releases/download/dlssnr-310.9.16-nvidia/nvngx_dlssnr_310.9.16-nvidia.zip",
  archive: "5277355f0578d36f2a25413d8c7ff4c6f9966cea5bad714305f23b20173e09f6",
  library: "2bc19bc09a7b89dd44f73e2ac0108fcc586e2154bdd0830f242f4f040e28789f",
  libraryBytes: 266424944
};
const NAME = "nvngx_dlssnr.dll";
const LIMIT = 400 * 1024 * 1024, STALL = 45000;
const hash = bytes => crypto.createHash("sha256").update(bytes).digest("hex");
const fail = (key, values) => Error(i18n.t(`backend.enhance.download.${key}`, values));

// Fetches, checks and unpacks the model into `directory`; the caller takes it from there and removes it.
async function downloadModel({ fetch, directory, onBytes = () => {}, signal, model = MODEL, stall = STALL }) {
  const controller = new AbortController();
  const stop = () => controller.abort();
  signal?.addEventListener("abort", stop, { once: true });
  // 180 MB takes as long as the connection needs. Only a transfer that stands still is given up.
  let timer = setTimeout(stop, stall);
  const alive = () => { clearTimeout(timer); timer = setTimeout(stop, stall); };
  let bytes;
  try {
    if (signal?.aborted) stop();
    const response = await fetch(model.url, { signal: controller.signal });
    if (!response.ok || !response.body) throw fail("unavailable", { status: response.status });
    const total = Number(response.headers.get("content-length")) || 0, chunks = [];
    let received = 0;
    for await (const chunk of response.body) {
      alive();
      received += chunk.length;
      if (received > LIMIT) throw fail("mismatch");
      chunks.push(Buffer.from(chunk));
      onBytes(received, total);
    }
    bytes = Buffer.concat(chunks);
  } catch (error) {
    if (signal?.aborted) throw Object.assign(fail("canceled"), { canceled: true });
    if (controller.signal.aborted) throw fail("stalled");
    throw error;
  } finally {
    clearTimeout(timer);
    signal?.removeEventListener("abort", stop);
  }
  if (hash(bytes) !== model.archive) throw fail("mismatch");
  const entry = new AdmZip(bytes).getEntries().find(item => !item.isDirectory && path.posix.basename(item.entryName).toLowerCase() === NAME);
  if (!entry || entry.header.size !== model.libraryBytes) throw fail("mismatch");
  const library = entry.getData();
  if (hash(library) !== model.library) throw fail("mismatch");
  fs.mkdirSync(directory, { recursive: true });
  const file = path.join(directory, NAME);
  fs.writeFileSync(file, library);
  return file;
}

module.exports = { downloadModel, MODEL };
