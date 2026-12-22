"use strict";

const path = require("node:path");
const fs = require("node:fs");
let scanner, tree;
function load() {
  if (scanner !== undefined) return scanner;
  scanner = tree = null;
  const library = path.join(__dirname, "character-index.dll");
  if (process.platform === "win32" && process.arch === "x64" && fs.existsSync(library)) {
    const api = require("koffi").load(library);
    scanner = api.func("int32_t qaqr_inventory(const uint16_t *paths, uint32_t length, _Out_ uint16_t *output, uint32_t capacity)");
    tree = api.func("int32_t qaqr_tree(const uint16_t *roots, uint32_t length, _Out_ uint16_t *output, uint32_t capacity)");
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

// Everything below some folders at once, each down to its own level: `roots` are { path, depth }.
// Calls visit(root, level, kind, name) for each entry, a folder before what is in it, and returns
// false without a usable library. It is fast enough to run where a switch waits for it.
function readTree(buffer, length, roots, visit) {
  if (length <= 0 || length > buffer.length / 2) return false;
  const records = buffer.toString("utf16le", 0, length * 2).split("\0");
  let at = 0;
  for (const root of roots) {
    for (let record; (record = records[at++]);) visit(root, record.charCodeAt(1) - 48, record[0], record.slice(2));
  }
  return at === records.length - 1;
}
function treeRequest(roots) {
  if (!roots.length) return null;
  try { load(); } catch { return null; }
  return tree && { paths: Buffer.from(roots.map(({ path, depth }) => depth + path).join("\0"), "utf16le"), result: Buffer.allocUnsafe(8 << 20) };
}
function scanTreeSync(roots, visit) {
  const request = treeRequest(roots);
  return !!request && readTree(request.result, tree(request.paths, request.paths.length / 2, request.result, request.result.length / 2), roots, visit);
}
async function scanTree(roots, visit) {
  const request = treeRequest(roots);
  if (!request) return false;
  const length = await new Promise((resolve, reject) =>
    tree.async(request.paths, request.paths.length / 2, request.result, request.result.length / 2, (error, n) => error ? reject(error) : resolve(n)));
  return readTree(request.result, length, roots, visit);
}

module.exports = { scanFolders, scanTree, scanTreeSync };
