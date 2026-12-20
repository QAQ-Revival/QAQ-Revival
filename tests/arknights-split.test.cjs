const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const store = require("../app/src/main/mods/store.cjs");
const files = require("../app/src/main/games/arknights/files.cjs");
const selection = require("../app/src/main/games/arknights/bundle-selection.cjs");
const split = require("../app/src/main/games/arknights/split.cjs");
const offline = require("../tools/arknights-split.cjs");
const base = "chararts/char_249_mlyss.ab";
const dynamic = "arts/dynchars/char_249_mlyss_2.ab";
const cover = "preview.png";

function fixture(t, disabled = false) {
  const parent = fs.realpathSync(os.tmpdir());
  const root = fs.mkdtempSync(path.join(parent, "ark-split-"));
  const data = path.join(root, "install", "data");
  const library = path.join(data, "Arknights/Mods");
  const profile = path.join(root, "profile");
  const home = path.join(library, "缪尔赛思");
  const dir = path.join(home, (disabled ? "DISABLED_" : "") + "缪尔赛思 · 原皮 · 动态立绘＋小人");
  const old = [process.env.QAQR_DATA_DIR, process.env.QAQR_USER_DATA];
  process.env.QAQR_DATA_DIR = data;
  process.env.QAQR_USER_DATA = path.join(root, "profileTmp");
  fs.mkdirSync(profile);
  fs.writeFileSync(path.join(profile, "config.json"), JSON.stringify({ games: [{ id: "arknights", modFolderPath: library }] }));
  t.after(() => {
    store.close();
    for (const [i,key] of ["QAQR_DATA_DIR","QAQR_USER_DATA"].entries()) {
      if (old[i] === undefined) delete process.env[key]; else process.env[key] = old[i];
    }
    assert.equal(path.dirname(fs.realpathSync(root)),parent);
    assert.ok(path.basename(root).startsWith("ark-split-"));
    fs.rmSync(root, { recursive: true, force: true });
  });
  const add = (sub, input) => {
    const place = path.join(dir, sub);
    fs.mkdirSync(place, { recursive: true });
    const resources = input.map(([target,bundle]) => {
      fs.writeFileSync(path.join(place, target), target);
      return { file: target, target, bundle };
    });
    fs.writeFileSync(path.join(place, files.RESOURCE_MANIFEST), JSON.stringify({
      schemaVersion: 1, resources, bundleAssets: { [base]: ["static"], [dynamic]: ["animation"] },
    }));
  };
  add("one", [["illust_char_249_mlyss_1.png", base], ["dyn_illust_char_249_mlyss.skel", dynamic]]);
  add("two", [["front_char_249_mlyss.atlas", "CharArts/char_249_mlyss.abcdef.ab"]]);
  fs.writeFileSync(path.join(dir, cover), "my custom cover");
  store.set(store.owner(dir), "selection", cover);
  store.set(store.owner(dir), "metadata", JSON.stringify({ notes: "my note" }));
  return { dir, home, options: { data, library, profile, backup: path.join(root, "archive") } };
}

test("automatic PC import keeps the original and metadata and publishes only matched changes", async t => {
  const { home, options } = fixture(t);
  const { convert, relocate } = require("../app/src/main/games/arknights/import-pc.cjs");
  const from = path.join(options.library, "其他", "DISABLED_A");
  fs.mkdirSync(from, { recursive: true });
  fs.writeFileSync(path.join(from, "char_249_mlyss.ab"), "original");
  store.set(store.owner(from), "metadata", "author");
  const mod = relocate(from, home, options.library);
  const plans = ["different", "identical", "unknown"].map((comparison, i) => ({
    id: String(i), matched: i < 2, bundle: base, comparison
  }));
  const args = { root: options.data, gamePath: __filename, characterIds: [],
    async runWorker({ output, selectedIds }) {
      if (output) {
        assert.deepEqual(selectedIds, ["0"]);
        fs.mkdirSync(path.join(output, "resources"), { recursive: true });
        const file = "resources/art.png";
        fs.writeFileSync(path.join(output, file), "converted");
        fs.writeFileSync(path.join(output, files.RESOURCE_MANIFEST), JSON.stringify({ schemaVersion: 1,
          resources: [{ file, target: "art.png", bundle: base }] }));
      }
      return { kind: "bundle", baselineFingerprint: "baseline", plans, written: output ? 1 : 0 };
    } };
  const result = await convert(mod, args);
  assert.equal(result.unmatched, 1);
  assert.equal(fs.readFileSync(result.original, "utf8"), "original");
  assert.equal(store.get(store.owner(mod), "metadata"), "author");
  assert.equal(files.assertLoadable(mod).identities[0].bundle, base);
  assert.equal(selection.available(mod).bundles[0].enabled, false);
  const raw = path.join(home, "DISABLED_B");
  fs.mkdirSync(raw);
  fs.writeFileSync(path.join(raw, "test.ab"), "keep");
  await assert.rejects(convert(raw, { ...args, runWorker: async () => ({ kind: "bundle", plans: [] }) }));
  assert.equal(fs.readFileSync(path.join(raw, "test.ab"), "utf8"), "keep");
});

test("physical split preserves the live subset, destinations, pictures and original documents on rollback", t => {
  const { dir, home, options } = fixture(t);
  const chosen = [base + "::illustration::char_249_mlyss"];
  selection.setSelection(dir, chosen);
  for (const item of files.storeBindings(dir)) fs.unlinkSync(path.join(dir,item.relative));
  const original = store.get(store.owner(dir), files.BINDING_FIELD);
  store.close();
  const plan = offline.prepare(options);
  assert.equal(plan.items, 2);
  assert.equal(plan.enabledItems, 1);
  assert.ok(fs.existsSync(dir));
  options.checksum = plan.checksum;
  offline.apply(options);
  const items = fs.readdirSync(home).map(p => path.join(home,p));
  assert.equal(items.length, 2);
  const illustration = items.find(p => !files.DISABLED.test(path.basename(p)));
  assert.equal(split.collectionName(illustration, base), path.basename(dir));
  assert.equal(split.collectionName(illustration, dynamic), "");
  assert.equal(files.assertLoadable(illustration).resources.length, 1);
  assert.deepEqual(selection.getSelection(illustration), chosen);
  assert.deepEqual(selection.available(illustration).bundles.map(b => b.kind), ["battle", "illustration"]);
  for (const item of items) {
    const { bindings,manifests } = files.readBindings(item, { capture: true });
    assert.equal(new Set([...bindings.values()].map(r => r.bundle)).size,1);
    for (const doc of manifests) assert.equal(Object.keys(JSON.parse(doc.content).bundleAssets).length,1);
    assert.equal(store.get(store.owner(item), "selection"), cover);
    assert.equal(fs.readFileSync(path.join(item,cover),"utf8"),"my custom cover");
    assert.equal(JSON.parse(store.get(store.owner(item),"metadata")).notes,"my note");
  }
  store.close();
  offline.rollback(options);
  assert.deepEqual(fs.readdirSync(home),[path.basename(dir)]);
  assert.equal(store.get(store.owner(dir), files.BINDING_FIELD),original);
  assert.deepEqual(selection.getSelection(dir),chosen);
});

test("a changed source blocks a staged migration and leaves the library intact", t => {
  const { dir, home, options } = fixture(t);
  store.close();
  options.checksum = offline.prepare(options).checksum;
  fs.appendFileSync(path.join(dir, cover),"new");
  assert.throws(() => offline.apply(options), /文件内容已变化/);
  assert.deepEqual(fs.readdirSync(home),[path.basename(dir)]);
});

test("automatic thumbnails can be regenerated after splitting, but rollback preserves a manual edit", t => {
  const { dir, home, options } = fixture(t);
  const old = store.owner(dir);
  store.set(old, "selection", ":custom");
  store.set(old, "image", Buffer.from("stale generated cover"));
  store.set(old, "arknightsPreview", 3);
  store.close();
  options.checksum = offline.prepare(options).checksum;
  offline.apply(options);
  const owner = store.owner(path.join(home, fs.readdirSync(home)[0]));
  assert.equal(store.get(owner, "image"), undefined);
  store.set(owner, "selection", ":custom");
  store.set(owner, "image", Buffer.from("updated"));
  store.close();
  assert.throws(() => offline.rollback(options), /拆分项资料已编辑/);
  assert.equal(fs.readdirSync(home).length, 2);
  store.set(owner, "arknightsPreview", 3);
  store.close();
  offline.rollback(options);
  assert.equal(Buffer.from(store.get(old, "image")).toString(), "stale generated cover");
});

test("import splits nested resources without overwriting an existing name, and raw bundles stay disabled", t => {
  const { dir,home } = fixture(t,true);
  const existing = path.join(home,"缪尔赛思 · 原皮 · 动态立绘");
  fs.mkdirSync(existing);
  const parts = split.splitImported(dir);
  assert.equal(parts.length,2);
  assert.ok(fs.existsSync(existing));
  assert.ok(parts.every(x => files.DISABLED.test(path.basename(x))));
  assert.deepEqual(parts.map(x => files.readBindings(x).bindings.size), [1,2]);
  assert.ok(parts[0].endsWith("(2)"));
  const raw = path.join(home,"DISABLED_raw");
  fs.mkdirSync(raw);
  for (const x of ["a.ab","b.ab"]) fs.writeFileSync(path.join(raw,x),"UnityFS");
  const originals = split.splitImported(raw);
  assert.equal(originals.length,2);
  for (const item of originals) {
    assert.equal(files.inspect(item).bundles.length,1);
    assert.ok(files.DISABLED.test(path.basename(item)));
  }
});
