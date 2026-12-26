"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");
const { DatabaseSync } = require("node:sqlite");
const test = require("node:test");
const files = require("../tools/lib/games/arknights/files.cjs");
const store = require("../tools/lib/mods/store.cjs");
const { audit, apply, rollback } = require("../tools/arknights-library.cjs");

function fixture(t) {
  const temp = fs.realpathSync(os.tmpdir());
  const root = fs.mkdtempSync(path.join(temp, "ark-evacuate-"));
  const data = path.join(root, "data"), library = path.join(data, "Arknights/Mods");
  const previous = { QAQR_USER_DATA: process.env.QAQR_USER_DATA, QAQR_DATA_DIR: process.env.QAQR_DATA_DIR };
  process.env.QAQR_USER_DATA = path.join(root, "profile");
  process.env.QAQR_DATA_DIR = data;
  t.after(() => {
    store.close();
    for (const [key, value] of Object.entries(previous)) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
    assert.equal(path.dirname(fs.realpathSync(root)), temp);
    fs.rmSync(root, { recursive: true, force: true });
  });
  const dir = path.join(library, "角色/一号");
  const write = (rel, bytes) => {
    const file = path.join(dir, rel);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, bytes);
    return file;
  };
  const manifest = (file, bundle = "skinpack/example.ab") => JSON.stringify({
    schemaVersion: 1, bundleAssets: { [bundle]: ["char/test"] },
    resources: [{ file, target: path.basename(file), bundle, appearanceAliases: ["A"] }]
  });
  write("images/a.png", "pixels");
  write(files.RESOURCE_MANIFEST, manifest("images/a.png"));
  const opts = { data, library, plan: path.join(root, "plan.json"), backup: path.join(root, "backup.sqlite") };
  const plan = () => {
    const result = audit(opts);
    fs.writeFileSync(opts.plan, JSON.stringify(result));
    return result;
  };
  return { data, root, dir, write, manifest, opts, plan, key: store.owner(dir) };
}
const snapshot = dir => Object.fromEntries(fs.readdirSync(dir, { recursive: true, withFileTypes: true })
  .filter(e => e.isFile()).map(e => {
    const file = path.join(e.parentPath, e.name);
    return [path.relative(dir, file), store.digest(fs.readFileSync(file))];
  }));

test("a stable WAL snapshot sees user choices without opening the source database for writes", t => {
  const f = fixture(t);
  f.write("preview.png", "pixels");
  f.write("readme.md", "credits");
  store.set(f.key, "selection", "preview.png");
  store.set(f.key, "previewPicked", 1);
  const filesBefore = snapshot(store.directory());
  const result = f.plan();
  assert.deepEqual(snapshot(store.directory()), filesBefore);
  assert.equal(result.summary.kept.referenced, 1);
  assert.throws(() => apply(f.opts), /连接/);
  store.close();
  f.write("preview.png", "user version");
  assert.equal(audit(f.opts).summary.kept.referenced, 1);
  assert(!fs.existsSync(f.opts.backup));
});

test("a physical override is local to its directory, conflicting migration never replaces it", t => {
  const f = fixture(t);
  const root = path.join(f.dir, files.RESOURCE_MANIFEST);
  f.write("sub/b.png", "second");
  const nested = f.write("sub/" + files.RESOURCE_MANIFEST, f.manifest("b.png", "nested.ab"));
  const originals = files.storeBindings(f.dir);
  assert.equal(originals.length, 2);
  assert(fs.existsSync(root));
  fs.unlinkSync(nested);
  f.write(files.RESOURCE_MANIFEST, f.manifest("images/a.png", "override.ab"));
  assert.deepEqual([...files.readBindings(f.dir).bindings.values()].map(b => b.bundle), ["override.ab","nested.ab"]);
  assert.throws(() => files.storeBindings(f.dir), /conflict/);
  store.close();
  assert.equal(f.plan().conflicts.length, 1);
  assert.throws(() => apply(f.opts), /冲突/);
  assert(fs.readFileSync(root,"utf8").includes("override.ab"));
});

test("preflight protects ambiguous ownership, user pictures, licences, and references", t => {
  const f = fixture(t);
  f.write("preview.png", "unique");
  f.write("readme.md", "Copyright");
  f.write("readme.txt", "instructions");
  f.write("main.ini", "guide = readme.txt");
  const result = f.plan();
  assert.equal(result.summary.kept["unique-preview"], 1);
  assert.equal(result.summary.kept.rights, 1);
  assert.equal(result.summary.kept.referenced, 1);
  f.write("../DISABLED_一号/b.png", "conflict");
  assert.equal(audit(f.opts).conflicts.length, 2);
  assert.throws(() => apply(f.opts), /包数量/);
});

test("DB values and backup bytes are checked before rollback, without losing a newer edit", t => {
  const f = fixture(t);
  f.write("tags.json", '{"tags":["a"]}');
  f.plan();
  apply(f.opts);
  const next = f.write("tags.json", "new edit");
  assert.throws(() => rollback(f.opts), /变化/);
  assert.equal(fs.readFileSync(next,"utf8"), "new edit");
  assert(!fs.existsSync(path.join(f.dir, files.RESOURCE_MANIFEST)));
  fs.unlinkSync(next);
  const db = new DatabaseSync(f.opts.backup);
  db.exec("UPDATE objects SET content=x'00'");
  db.close();
  assert.throws(() => rollback(f.opts), /校验失败/);
  assert(!fs.existsSync(next));
});

test("a legacy database root and a newly imported nested document coexist after a cold reopen", t => {
  const f = fixture(t);
  const file = path.join(f.dir, files.RESOURCE_MANIFEST);
  store.set(f.key, files.BINDING_FIELD, fs.readFileSync(file, "utf8"));
  fs.unlinkSync(file);
  f.write("nested/b.png", "next");
  const nested = f.write("nested/" + files.RESOURCE_MANIFEST, f.manifest("b.png", "another.ab"));
  const before = files.bindingDocuments(f.dir);
  assert.equal(files.storeBindings(f.dir).length, 1);
  fs.unlinkSync(nested);
  store.close();
  const listing = new Map();
  files.walk(f.dir, { directoryEntries: listing, includeStats: false });
  const original = { readFileSync: fs.readFileSync, readdirSync: fs.readdirSync, lstatSync: fs.lstatSync };
  try {
    for (const method of Object.keys(original)) fs[method] = (target, ...args) => {
      if (String(target).startsWith(f.dir)) assert.fail("redundant library I/O: " + method);
      return original[method](target, ...args);
    };
    assert.deepEqual(files.bindingDocuments(f.dir, { directoryEntries: listing }), before);
  } finally { Object.assign(fs, original); }
});

test("an interrupted evacuation rolls back every file and preference and leaves the recovery copy available", t => {
  const f = fixture(t);
  f.write("tags.json", '{"tags":["author"]}');
  const before = snapshot(f.dir);
  f.plan();
  const unlink = fs.unlinkSync;
  fs.unlinkSync = (name, ...args) => {
    if (name === path.join(f.dir, "tags.json")) throw Error("simulated lock");
    return unlink(name, ...args);
  };
  try { assert.throws(() => apply(f.opts), /simulated lock/); }
  finally { fs.unlinkSync = unlink; }
  assert.deepEqual(snapshot(f.dir), before);
  assert.equal(store.get(f.key, "tagsSource"), undefined);
  assert.equal(store.get(f.key, files.BINDING_FIELD), undefined);
  assert(fs.existsSync(f.opts.backup));
});
