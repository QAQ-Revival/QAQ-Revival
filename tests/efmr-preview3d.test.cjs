"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { EventEmitter } = require("node:events");
const { catalog } = require("../app/src/main/games/endfield/preview3d/catalog.cjs");
const { loadModel } = require("../app/src/main/games/endfield/preview3d/mesh.cjs");
const { hasCover, saveCover } = require("../app/src/main/games/endfield/preview3d/covers.cjs");
const gallery = require("../app/src/main/mods/preview-gallery.cjs");
const store = require("../app/src/main/mods/store.cjs");

function fixture(t) {
  const parent = fs.realpathSync.native(os.tmpdir());
  const temp = fs.mkdtempSync(path.join(parent, "efmr-preview3d-"));
  const before = { QAQR_USER_DATA: process.env.QAQR_USER_DATA, QAQR_DATA_DIR: process.env.QAQR_DATA_DIR };
  process.env.QAQR_USER_DATA = path.join(temp, "profile");
  process.env.QAQR_DATA_DIR = path.join(temp, "data");
  const library = path.join(process.env.QAQR_DATA_DIR, "EFMR", "Mods");
  const root = path.join(library, "Actor", "DISABLED_Test");
  fs.mkdirSync(root, { recursive: true });
  t.after(() => {
    store.close();
    for (const [key, old] of Object.entries(before)) {
      if (old == null) delete process.env[key];
      else process.env[key] = old;
    }
    assert.equal(path.dirname(fs.realpathSync.native(temp)), parent);
    fs.rmSync(temp, { recursive: true });
  });
  function write(file, data) {
    const target = path.join(root, file);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.writeFileSync(target, data);
  }
  return { root, library, write };
}

function sample(t) {
  const f = fixture(t);
  f.write("ef-vulkan.mod", [
    "version=1", "requires=base-textures, entry-parts", "entry=Modules/Outfit.ini", "part=Parts/resources.efpart"
  ].join("\n"));
  f.write("Modules/Outfit.ini", "[ResourceIndex]\nfilename=wrong.buf");
  f.write("Modules/Outfit.efvk", [
    "[CommandListDrawCoat]", "vb0 = ref ResourcePosition0", "vb1 = ResourceUV", "material.diffuse = ResourceMap",
    "if $lod_level == 0", "ib=ResourceIB", "drawindexed=3,3,-1", "drawindexed=3,3,-1",
    "elif $lod_level == 2", "ib=ResourceLow", "drawindexed.translucent=3,0,0,0.5", "endif",
    "[ResourceBase0]", "stride=16"
  ].join("\n"));
  f.write("Parts/resources.efpart", [
    'filename="..\\Assets\\base.buf"', "[ResourcePosition0]", "stride=16",
    "[ResourceIB]", "format=DXGI_FORMAT_R16_UINT", "filename=../Assets/high.ib",
    "[ResourceLow]", "format=R32_UINT", "filename=../Assets/low.ib",
    "[ResourceUV]", "stride=8", "filename=../Assets/UV.buf",
    "[ResourceMap]", "filename=../Assets/diffuse.dds"
  ].join("\n"));
  f.write("Assets/Base.buf", new Float32Array([0,0,0,1, 1,0,0,1, 0,0,2,1, 50,50,50,1]));
  f.write("Assets/UV.buf", new Float32Array([0,0, 1,0, 0,1, 1,1]));
  f.write("Assets/high.ib", new Uint16Array([99,99,99, 1,2,3]));
  f.write("Assets/low.ib", new Uint32Array([0,1,2]));
  const dds = Buffer.alloc(164);
  dds.write("DDS ");
  dds.write("DX10", 84);
  for (const [offset, value] of [[4,124],[12,4],[16,4],[76,32],[80,4],[128,99],[132,3],[140,1]]) dds.writeUInt32LE(value, offset);
  dds.fill(23, 148);
  f.write("Assets/diffuse.dds", dds);
  return f;
}

test("EFMR joins parts relative to the entry, chooses only the requested LOD and uses signed base vertices", async t => {
  const { root, write } = sample(t);
  const { models } = catalog(root);
  assert.equal(models.length, 1);
  const { levels } = models[0];
  assert.deepEqual([...levels.keys()], [0, 2]);
  assert.equal(levels.get(0).length, 1);
  write("Assets/low.ib", new Uint32Array([0,1,99]));
  const { meshes: [mesh], textures: [map] } = loadModel(root, levels.get(0));
  assert.deepEqual([...mesh.indices], [0,1,2]);
  assert.equal(mesh.positions.length, 12);
  assert.equal(mesh.uv[2], 1);
  assert.equal(mesh.parts[0].texture, 0);
  assert.equal(map.format, "BC7_UNORM_SRGB");
  assert.deepEqual([...map.data], Array(16).fill(23));
  const { frame } = await import("../app/src/renderer/features/endfield/preview3d/scene.mjs");
  assert.deepEqual(frame(mesh.parts).center, [.5, 0, 1]);
  assert.throws(() => loadModel(root, levels.get(2)), /low\.ib/);
  write("Assets/low.ib", new Uint32Array([0,0,0]));
  assert.throws(() => loadModel(root, levels.get(2)));
  write("Assets/Base.buf", new Float32Array([NaN,1,2,3]));
  assert.throws(() => loadModel(root, levels.get(0)), /Base\.buf/);
});

test("EFMR refuses external, linked and computed assets, skips dynamic draws and never follows scripts", t => {
  const { root, write } = fixture(t);
  write("Assets/body.buf", new Float32Array(12));
  write("Assets/Index.ib", new Uint32Array([0,1,2]));
  write("../outside/file.buf", new Float32Array(12));
  const cases = ["../outside/file.buf", path.resolve(root, "Assets/body.buf"), "$name.buf", "https://example.invalid/file.buf"];
  try {
    fs.symlinkSync(path.resolve(root, "../outside"), path.join(root, "linked"), "junction");
    cases.push("linked/file.buf");
  } catch (error) { if (error.code !== "EPERM") throw error; }
  for (const name of [...cases, "Assets/body.buf"]) {
    const draw = name === "Assets/body.buf" ? "$count,0,0" : "3,0,0";
    write("main.ini", ["[ResourcePosition]", "filename=" + name, "[ResourceIndex]", "filename=Assets/Index.ib",
      "[TextureOverride]", "vb0=ResourcePosition", "ib=ResourceIndex", "run=anything", "drawindexed=" + draw].join("\n"));
    assert.throws(() => catalog(root));
  }
});

test("EFMR uses VKINI over INI for fallback and keeps explicit outfit variants apart", t => {
  const { root, write } = fixture(t);
  write("ef-vulkan.mod", "entry=missing.ini");
  write("part.ini", "[ResourcePosition]\nfilename=wrong.buf");
  write("part.vkini", ["[ResourcePosition]", "stride=12", "filename=VB.buf", "[ResourceIndex]", "format=R32_UINT",
    "filename=Index.buf", "[TextureOverrideCloth]", "vb0=ResourcePosition", "ib=ResourceIndex",
    "if $Outfit == 0", "drawindexed=3,0,0", "elif $Outfit == 1", "drawindexed=3,3,0", "endif"].join("\n"));
  write("VB.buf", new Float32Array([0,0,0, 1,0,0, 0,1,0]));
  write("Index.buf", new Uint32Array([0,1,2, 2,1,0]));
  const { models } = catalog(root);
  assert.equal(models.length, 2);
  assert.deepEqual([...loadModel(root, models[1].levels.get(0)).meshes[0].indices], [2,1,0]);
});

test("EFMR 4:3 covers stay in the gallery database and cannot replace a selection made during rendering", t => {
  const { root, write } = fixture(t);
  const jpeg = Buffer.from("ffd8ffc000110802d003c003011100021100031100ffd9", "hex");
  assert.equal(hasCover(root), false);
  assert.throws(() => saveCover(root, null, new Uint8Array([1])));
  assert.match(saveCover(root, null, jpeg), /^data:image\/jpeg;base64,/);
  assert.deepEqual(fs.readdirSync(root), []);
  assert.equal(saveCover(root, null, jpeg), null);
  write("nested/choice.png", "chosen");
  gallery.selectImage(root, "nested/choice.png");
  assert.equal(saveCover(root, null, jpeg), null);
  assert.equal(gallery.findPreviewImageFile(root), path.join(root, "nested/choice.png"));
  write("other/preview.png", "author");
  assert.equal(saveCover(path.join(root, "other"), null, jpeg), null);
  const fresh = path.join(root, "fresh");
  write("fresh/images/manual.jpg", "manual");
  assert.equal(hasCover(fresh), false);
  gallery.selectImage(fresh, "images/manual.jpg");
  assert.equal(saveCover(fresh, null, jpeg), null);
  assert.equal(gallery.findPreviewImageFile(fresh), path.join(fresh, "images/manual.jpg"));
});

test("cancelling an EFMR batch stops the active worker before another Mod can start", async t => {
  const { generateCovers } = await import("../app/src/renderer/features/endfield/preview3d/covers.mjs");
  const controller = new AbortController();
  const calls = [];
  global.document = { createElement: () => ({ getContext: () => null }) };
  global.window = { api: {
    getMods: async () => ({ success: true, mods: [
      { loader: "efmi", name: "other" }, { loader: "efmr", name: "existing", previewUrl: "cover" },
      { loader: "efmr", name: "first" }, { loader: "efmr", name: "next" }
    ] }),
    efmrPreview3D: async ({ action, modName }) => {
      calls.push([action, modName]);
      if (action === "open") return { models: [{ lods: [0] }] };
      if (action === "load") controller.abort();
      return {};
    }
  } };
  t.after(() => { delete global.document; delete global.window; });
  const updates = [];
  await generateCovers("Actor", controller.signal, state => updates.push(state));
  assert.equal(updates[0].total, 2);
  assert.equal(updates.at(-1).saved, 0);
  assert.deepEqual(calls, [["open", "first"], ["load", "first"], ["close", "first"]]);
});

test("EFMR IPC confines the worker to the resolved Mod and ends the session on close", async t => {
  const { root, library, write } = sample(t);
  const sender = new EventEmitter();
  const stub = (file, exports) => {
    const id = require.resolve("../app/src/main/" + file);
    const old = require.cache[id];
    require.cache[id] = { id, exports, loaded: true };
    t.after(() => { if (old) require.cache[id] = old; else delete require.cache[id]; });
  };
  stub("games/settings.cjs", { getActiveGameScopeId: () => "endfield" });
  stub("mods/loaders.cjs", { loaderModsRoot: () => library, primaryFields: () => ({ loader: "efmr" }) });
  stub("characters/directories.cjs", { getCanonicalCharacterConfigKey: name => name });
  stub("characters/images.cjs", { IMAGES_PATH: process.env.QAQR_USER_DATA });
  const { register } = require("../app/src/main/games/endfield/preview3d/index.cjs");
  let invoke, change;
  register({ handle: (channel, handler) => { invoke = (action, args) => handler({ sender }, { session: "test", action, ...args }); } },
    (_, name) => ({ modPath: name === "foreign" ? path.dirname(library) : root, companion: name === "other" ? { loader: { id: "eff" } } : null }),
    (...args) => { change = args; });
  t.after(() => sender.emit("destroyed"));
  assert.ok((await invoke("open", { modName: "other" })).error);
  assert.ok((await invoke("open", { modName: "foreign" })).error);
  const source = await invoke("open");
  assert.deepEqual(source.models, [{ name: "Modules/Outfit", lods: [0,2] }]);
  const data = await invoke("load", { model: 0, lod: 2 });
  assert.deepEqual(data.meshes[0].indices, new Uint32Array([0,1,2]));
  assert.equal(data.textures[0].data.length, 16);
  const batch = { characterName: "Actor", modName: "Test", batch: true };
  const bytes = Buffer.from("ffd8ffc000110802d003c003011100021100031100ffd9", "hex");
  write(path.relative(root, path.join(process.env.QAQR_USER_DATA, "Actor", "Old_preview.jpg")), bytes);
  assert.deepEqual(await invoke("open", { ...batch, modName: "Old" }), { skipped: true });
  assert.ok((await invoke("open", batch)).models);
  assert.ok((await invoke("load", { ...batch, model: 0, lod: 0 })).meshes);
  assert.deepEqual(await invoke("save", { ...batch, bytes }), { saved: true });
  assert.deepEqual(change.slice(0, 3), ["Actor", "Test", "endfield"]);
  assert.deepEqual(await invoke("open", batch), { skipped: true });
  assert.ok((await invoke("load", { model: 0, lod: 0 })).meshes);
  await invoke("close");
  assert.ok((await invoke("load", { model: 0, lod: 0 })).error);
});
