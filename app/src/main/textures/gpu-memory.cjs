"use strict";

const path = require("node:path");
const { Worker, isMainThread, parentPort } = require("node:worker_threads");

// Win64 layout and method indices from dxgi.h and dxgi1_4.h. No D3D device,
// reservation, telemetry loop or access to any other process is needed.
function adapters(koffi) {
  const dxgi = koffi.load(path.join(process.env.SystemRoot || "C:\\Windows", "System32", "dxgi.dll"));
  const factory1 = Buffer.from("78ae0a776ff2ba4da829253c83d1b387", "hex");
  const adapter3 = Buffer.from("a467596492131043a7988053ce3e93fd", "hex");
  const create = dxgi.func("int32_t __stdcall CreateDXGIFactory1(void *iid, void *out)");
  const method = (slot, ...args) => {
    const proto = koffi.proto("__stdcall", "int32_t", ["void *", ...args]);
    return (object, ...values) => {
      const table = koffi.decode(object, "void *");
      const fn = koffi.decode(table, 8 * slot, "void *");
      return koffi.call(fn, proto, object, ...values);
    };
  };
  const queryInterface = method(0, "void *", "void *"), release = method(2);
  const enumAdapters1 = method(12, "uint32_t", "void *"), getDesc1 = method(10, "void *");
  const queryVideoMemoryInfo = method(14, "uint32_t", "uint32_t", "void *");
  function localBudget(adapter) {
    const result = Buffer.alloc(8);
    if (queryInterface(adapter, adapter3, result) < 0) return null;
    const current = result.readBigUInt64LE();
    if (!current) return null;
    try {
      const info = Buffer.alloc(32);
      // Node 0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL. Only Budget belongs
      // in the comparison. CurrentUsage would describe the caller.
      if (queryVideoMemoryInfo(current, 0, 0, info) < 0) return null;
      return Number(info.readBigUInt64LE(0));
    } finally { release(current); }
  }
  const result = Buffer.alloc(8);
  if (create(factory1, result) < 0) return [];
  const factory = result.readBigUInt64LE();
  if (!factory) return [];
  const devices = [];
  try {
    for (let index = 0; ; index++) {
      const next = Buffer.alloc(8);
      const status = enumAdapters1(factory, index, next);
      if ((status >>> 0) === 0x887a0002) return devices; // DXGI_ERROR_NOT_FOUND
      const adapter = next.readBigUInt64LE();
      if (status < 0 || !adapter) return [];
      try {
        const desc = Buffer.alloc(312);
        if (getDesc1(adapter, desc) < 0) return [];
        if (desc.readUInt32LE(304) & 3) continue; // remote or software
        devices.push({
          name: desc.toString("utf16le", 0, 256).split("\0", 1)[0].trim(),
          vendorId: desc.readUInt32LE(256), deviceId: desc.readUInt32LE(260),
          luid: desc.readBigUInt64LE(296).toString(16),
          bytes: Number(desc.readBigUInt64LE(272)), budget: localBudget(adapter)
        });
      } finally { release(adapter); }
    }
  } finally { release(factory); }
}

// A unique active Electron adapter can disambiguate hybrid systems. Equal
// vendor/device IDs on two boards cannot tell those boards apart.
function selectAdapter(devices, gpuDevices = []) {
  const valid = size => Number.isSafeInteger(size) && size > 0;
  // Distinct adapters may have the exact same model and memory size.
  // LUIDs stay internal. Unknown IDs are not evidence of a duplicate.
  const unique = new Map();
  for (const [index, device] of devices.entries()) {
    unique.set(device.luid && device.luid !== "0" ? device.luid : index, device);
  }
  devices = [...unique.values()];
  let chosen;
  if (devices.length === 1) chosen = devices[0];
  else {
    const active = gpuDevices.filter(item => item.active === true);
    if (active.length === 1 && active[0].vendorId && active[0].deviceId) {
      const matching = devices.filter(item => item.vendorId === active[0].vendorId && item.deviceId === active[0].deviceId);
      if (matching.length === 1) chosen = matching[0];
    }
    if (!chosen && devices.length > 1) {
      const budgets = devices.map(device => device.budget).filter(valid);
      if (!budgets.length) return null;
      return {
        source: "dxgiRange", count: devices.length, sampled: budgets.length,
        name: devices.every(item => item.name === devices[0].name) ? devices[0].name : "",
        minBudget: Math.min(...budgets), maxBudget: Math.max(...budgets)
      };
    }
  }
  if (!chosen?.name) return null;
  const { name, bytes, budget } = chosen;
  if (valid(budget)) return { source: "dxgi", name, budget, bytes: valid(bytes) ? bytes : null };
  return valid(bytes) ? { source: "capacity", name, bytes } : null;
}

async function readGpuMemory({ enumerate, activeDevices, registry }) {
  try {
    const devices = await enumerate();
    let active = [];
    if (devices.length > 1) {
      try { active = await activeDevices(); } catch { /* Report the DXGI range. */ }
    }
    const selected = selectAdapter(devices, active);
    if (selected) return selected;
  } catch { /* DXGI is optional. */ }
  const estimate = await registry();
  return Number.isSafeInteger(estimate?.bytes) && estimate.bytes > 0 ? { ...estimate, source: "registry" } : null;
}

// One short-lived worker per scan. Loading graphics libraries can stall
// the UI thread. A worker thread shares the manager's process budget.
function enumerate() {
  if (process.platform !== "win32" || process.arch !== "x64") return Promise.resolve([]);
  return new Promise(resolve => {
    const worker = new Worker(__filename);
    worker.once("message", resolve);
    worker.once("error", () => resolve([]));
    worker.once("exit", () => resolve([]));
  });
}
if (!isMainThread && require.main === module) {
  try { parentPort.postMessage(adapters(require("koffi"))); }
  catch { parentPort.postMessage([]); }
}

module.exports = { adapters, selectAdapter, readGpuMemory, enumerate };
