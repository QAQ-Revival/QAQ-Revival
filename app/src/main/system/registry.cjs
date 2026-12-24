"use strict";

// Binary values under HKEY_CURRENT_USER, read and written directly: reg.exe takes them on its command line, which is
// too short for the larger ones.
const path = require("node:path");
const HKCU = 0x80000001n, ANY = 0xffff, BINARY = 3, MISSING = 2, MORE = 234;
let api;
function load() {
  return api ||= (() => {
    const koffi = require("koffi");
    const lib = koffi.load(path.join(process.env.SystemRoot || "C:\\Windows", "System32", "advapi32.dll"));
    return {
      get: lib.func("__stdcall", "RegGetValueW", "long", ["uint64_t", "str16", "str16", "uint32_t", koffi.out("uint32_t *"), "void *", koffi.inout("uint32_t *")]),
      set: lib.func("__stdcall", "RegSetKeyValueW", "long", ["uint64_t", "str16", "str16", "uint32_t", "void *", "uint32_t"])
    };
  })();
}
// The bytes of a value, or null when there is none of that kind.
function readBinary(key, name) {
  const { get } = load(), type = [0], size = [0];
  let code = get(HKCU, key, name, ANY, type, null, size);
  if (code === MISSING || !code && type[0] !== BINARY) return null;
  while (!code || code === MORE) {
    const bytes = Buffer.alloc(Math.max(size[0], 1));
    size[0] = bytes.length;
    code = get(HKCU, key, name, ANY, type, bytes, size);
    if (!code) return bytes.subarray(0, size[0]);
  }
  throw Error(`RegGetValueW failed: ${code}`);
}
function writeBinary(key, name, bytes) {
  const code = load().set(HKCU, key, name, BINARY, bytes, bytes.length);
  if (code) throw Error(`RegSetKeyValueW failed: ${code}`);
}
module.exports = { readBinary, writeBinary };
