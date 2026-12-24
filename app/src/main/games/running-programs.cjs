"use strict";

// The running programs with one of `names`, with the file each runs from. Asks the kernel directly: unlike
// PowerShell's Path, this also names the file of a program that runs as administrator while the manager does not.
// `file` is empty when Windows does not tell, as for some protected processes.
const path = require("node:path");
let kernel;
function load() {
  return kernel ||= (() => {
    const koffi = require("koffi");
    const lib = koffi.load(path.join(process.env.SystemRoot || "C:\\Windows", "System32", "kernel32.dll"));
    const entry = koffi.struct({
      size: "uint32_t", usage: "uint32_t", pid: "uint32_t", heap: "uintptr_t", module: "uint32_t", threads: "uint32_t",
      parent: "uint32_t", priority: "int32_t", flags: "uint32_t", name: koffi.array("char16_t", 260, "String")
    });
    const pointer = koffi.inout(koffi.pointer(entry));
    return {
      entrySize: koffi.sizeof(entry),
      snapshot: lib.func("__stdcall", "CreateToolhelp32Snapshot", "intptr_t", ["uint32_t", "uint32_t"]),
      first: lib.func("__stdcall", "Process32FirstW", "int", ["intptr_t", pointer]),
      next: lib.func("__stdcall", "Process32NextW", "int", ["intptr_t", pointer]),
      open: lib.func("__stdcall", "OpenProcess", "intptr_t", ["uint32_t", "int", "uint32_t"]),
      image: lib.func("__stdcall", "QueryFullProcessImageNameW", "int", ["intptr_t", "uint32_t", "void *", koffi.inout("uint32_t *")]),
      close: lib.func("__stdcall", "CloseHandle", "int", ["intptr_t"])
    };
  })();
}
function imageOf(api, pid) {
  const QUERY_LIMITED_INFORMATION = 0x1000;
  const handle = api.open(QUERY_LIMITED_INFORMATION, 0, pid);
  if (!handle) return "";
  try {
    const text = Buffer.alloc(65536), length = [text.length / 2];
    return api.image(handle, 0, text, length) ? text.toString("utf16le", 0, length[0] * 2) : "";
  } finally {
    api.close(handle);
  }
}
function runningPrograms(names) {
  const wanted = new Set(names.map(name => name.toLowerCase())), found = [];
  const api = load(), PROCESSES = 2;
  const snapshot = api.snapshot(PROCESSES, 0);
  if (snapshot === -1) throw Error("CreateToolhelp32Snapshot failed");
  try {
    const entry = { size: api.entrySize, usage: 0, pid: 0, heap: 0, module: 0, threads: 0, parent: 0, priority: 0, flags: 0, name: "" };
    for (let more = api.first(snapshot, entry); more; more = api.next(snapshot, entry)) {
      if (wanted.has(entry.name.toLowerCase())) found.push({ name: entry.name, pid: entry.pid, file: imageOf(api, entry.pid) });
      entry.size = api.entrySize;
    }
  } finally {
    api.close(snapshot);
  }
  return found;
}

module.exports = { runningPrograms };
