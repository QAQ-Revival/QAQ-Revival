"use strict";

const path = require("node:path");
const fs = require("node:fs");
let scanner;
function load() {
  if (scanner !== undefined) return scanner;
  scanner = null;
  const library = path.join(__dirname, "character-index.dll");
  if (process.platform === "win32" && process.arch === "x64" && fs.existsSync(library)) {
    const api = require("koffi").load(library);
    scanner = api.func("int32_t qaqr_inventory(const uint16_t *paths, uint32_t length, _Out_ uint16_t *output, uint32_t capacity)");
  }
  return scanner;
}

// Only the read-only list and subject index use this. Mutations still check
// actual paths, link boundaries and ownership at the point of use.
class Child {
  constructor(record) {
    this.kind = record[0];
    this.name = record.slice(1);
  }
  isDirectory() { return this.kind === "D"; }
  isFile() { return this.kind === "F"; }
}

async function scanFolders(folders) {
  if (folders.length < 64) return null;
  try {
    const scan = load();
    if (!scan) return null;
    const paths = Buffer.from(folders.join("\0"), "utf16le");
    const result = Buffer.allocUnsafe(Math.min(16 << 20, Math.max(1 << 20, folders.length * 2048)));
    const length = await new Promise((resolve, reject) =>
      scan.async(paths, paths.length / 2, result, result.length / 2, (error, n) => error ? reject(error) : resolve(n)));
    if (length <= 0 || length > result.length / 2) return null;
    const records = result.toString("utf16le", 0, length * 2).split("\0");
    const listings = new Map();
    let at = 0;
    for (const folder of folders) {
      const children = [];
      while (records[at]) children.push(new Child(records[at++]));
      if (records[at++] !== "") return null;
      listings.set(folder, children);
    }
    return at === records.length - 1 ? listings : null;
  } catch {
    // Source-only builds and systems without a usable native library use
    // the bounded asynchronous JS reader.
    return null;
  }
}

module.exports = { scanFolders };
