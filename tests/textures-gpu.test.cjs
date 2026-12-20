"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { adapters, selectAdapter, readGpuMemory } = require("../app/src/main/textures/gpu-memory.cjs");

test("simulated DXGI calls use only node 0 LOCAL Budget and release all acquired interfaces", () => {
  const releases = [];
  // No native library or device is opened. Addresses and vtable slots are synthetic.
  const mock = {
    load: () => ({ func: () => (_iid, result) => { result.writeBigUInt64LE(1n); return 0; } }),
    proto: () => null,
    decode: (object, offset) => typeof offset === "number" ? offset / 8 : object,
    call(slot, _proto, object, ...args) {
      switch (slot) {
        case 12:
          if (args[0] >= 3) return 0x887a0002;
          args[1].writeBigUInt64LE(BigInt(2 + args[0]));
          return 0;
        case 10:
          args[0].write("Test GPU", "utf16le");
          args[0].writeUInt32LE(0x10de, 256);
          args[0].writeUInt32LE(123, 260);
          args[0].writeBigUInt64LE(object, 296);
          args[0].writeBigUInt64LE(12n << 30n, 272);
          if (object === 2n) args[0].writeUInt32LE(2, 304);
          return 0;
        case 0:
          if (object === 4n) return -1;
          args[1].writeBigUInt64LE(5n);
          return 0;
        case 14:
          assert.equal(object, 5n);
          assert.deepEqual(args.slice(0, 2), [0, 0]);
          args[2].writeBigUInt64LE(9n << 30n, 0);
          args[2].writeBigUInt64LE(123456n, 8);
          return 0;
        case 2: releases.push(object); return 0;
        default: assert.fail("Unexpected method " + slot);
      }
    }
  };
  const actual = adapters(mock);
  const device = { name: "Test GPU", vendorId: 0x10de, deviceId: 123, bytes: 12 * 2 ** 30 };
  assert.deepEqual(actual, [{ ...device, luid: "3", budget: 9 * 2 ** 30 }, { ...device, luid: "4", budget: null }]);
  assert.deepEqual(releases, [2n, 5n, 3n, 4n, 1n]);
});

test("multi-adapter selection requires unique evidence and capacity fallbacks never become budgets", async () => {
  const gpu = { name: "A", vendorId: 1, deviceId: 10, bytes: 1024, budget: 768 };
  const larger = { ...gpu, name: "B", deviceId: 20, bytes: 2048, budget: 1792 };
  const active = [{ vendorId: 1, deviceId: 10, active: true }];
  const devices = [larger, gpu];
  assert.deepEqual(selectAdapter(devices, active), { name: "A", bytes: 1024, budget: 768, source: "dxgi" });
  assert.deepEqual(selectAdapter(devices, []), {
    source: "dxgiRange", count: 2, sampled: 2, minBudget: 768, maxBudget: 1792, name: ""
  });
  assert.deepEqual(selectAdapter([{ ...gpu, budget: 0 }]), { name: "A", source: "capacity", bytes: 1024 });
  assert.deepEqual(await readGpuMemory({
    enumerate: async () => devices.map(item => ({ ...item, budget: null })), activeDevices: async () => [],
    registry: async () => ({ name: "Largest", bytes: 4096 })
  }), { name: "Largest", bytes: 4096, source: "registry" });
  assert.equal(await readGpuMemory({ enumerate: async () => { throw Error(); }, registry: async () => null }), null);
});

test("three identical adapters keep independent budgets when Electron cannot identify one", async () => {
  const MiB = 1024 ** 2;
  const devices = ["abc1", "abc2", "abc3"].map(luid => ({
    name: "Example", vendorId: 0x10de, deviceId: 0x1234, luid, budget: 15209 * MiB, bytes: 15977 * MiB
  }));
  const expected = { source: "dxgiRange", count: 3, sampled: 3, name: "Example", minBudget: 15209 * MiB, maxBudget: 15209 * MiB };
  const inactive = devices.map(({ vendorId, deviceId }) => ({ vendorId, deviceId, active: false }));
  assert.deepEqual(selectAdapter(devices, inactive), expected);
  assert.deepEqual(selectAdapter([...devices, { ...devices[1] }], [{ ...inactive[0], active: true }]), expected);
  devices[0].budget = 12000 * MiB;
  devices[1].budget = null;
  assert.deepEqual(await readGpuMemory({
    enumerate: async () => devices, activeDevices: async () => { throw Error("No active adapter"); },
    registry: async () => assert.fail("DXGI already returned local budgets")
  }), { ...expected, sampled: 2, minBudget: 12000 * MiB });
});
