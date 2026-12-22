"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");
const store = require("../app/src/main/mods/store.cjs");
const files = require("../app/src/main/games/arknights/files.cjs");
const selection = require("../app/src/main/games/arknights/bundle-selection.cjs");
const { audit, apply, rollback, sources } = require("../tools/arknights-dedup.cjs");

const ab = "chararts/char_001_demo.ab";
const battle = ab + "::battle::char_001_demo";
const front = ["front_char_001_demo.png", "front_char_001_demo.atlas", "front_char_001_demo.skel"];
const illustration = "illust_char_001_demo_1.png";
const picture = (target, content = target, bundle = ab) => ({ target, content, bundle });
const fighter = () => front.map((name) => picture(name));
function fixture(t) {
  const base = fs.realpathSync(os.tmpdir()),
    root = fs.mkdtempSync(path.join(base, "QAQR-dedup-"));
  const data = path.join(root, "data"),
    library = path.join(data, "Arknights/Mods"),
    profile = path.join(root, "profile");
  const options = { data, library, profile, backup: path.join(root, "recovery"), plan: path.join(root, "plan.json") };
  const old = [process.env.QAQR_DATA_DIR, process.env.QAQR_USER_DATA];
  process.env.QAQR_DATA_DIR = data;
  process.env.QAQR_USER_DATA = path.join(root, "private");
  const write = (file, bytes) => {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, bytes);
    return file;
  };
  const config = write(
    path.join(profile, "config.json"),
    JSON.stringify({ games: [{ id: "arknights", modFolderPath: library }] }),
  );
  const pathOf = (name) => path.join(library, "Demo", name);
  function mod(name, items, extra = {}, nested = false) {
    const dir = pathOf(name),
      owner = store.owner(dir);
    const prefix = nested ? "sub/" : "";
    const resources = items.map(({ target, bundle, content, appearanceAliases }, i) => {
      const file = "files/" + i + path.extname(target);
      write(path.join(dir, prefix, file), content);
      return { file, target, bundle, ...(appearanceAliases ? { appearanceAliases } : {}) };
    });
    const manifest = {
      schemaVersion: 1,
      resources,
      bundleAssets: Object.fromEntries(items.map((r) => [r.bundle, ["asset"]])),
    };
    const raw = JSON.stringify(
      nested
        ? {
            schemaVersion: 2,
            documents: [
              { relative: "sub/.qaqr-resources.json", content: JSON.stringify(manifest), mtimeMs: 123, ctimeMs: 456 },
            ],
          }
        : manifest,
    );
    store.set(owner, files.BINDING_FIELD, raw);
    for (const [field, value] of Object.entries(extra)) store.set(owner, field, value);
    return { dir, owner, raw };
  }
  function plan() {
    store.database();
    store.close();
    const result = audit(options);
    write(options.plan, JSON.stringify(result));
    return result;
  }
  t.after(() => {
    store.close();
    for (const [i, key] of ["QAQR_DATA_DIR", "QAQR_USER_DATA"].entries()) {
      if (old[i] === undefined) delete process.env[key];
      else process.env[key] = old[i];
    }
    assert.equal(path.dirname(fs.realpathSync(root)), base);
    fs.rmSync(root, { recursive: true, force: true });
  });
  return { mod, plan, write, pathOf, options, config };
}
function footprint(dir) {
  return fs
    .readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile())
    .map((e) => {
      const file = path.join(e.parentPath, e.name);
      return [path.relative(dir, file), store.digest(fs.readFileSync(file))];
    })
    .sort();
}

test("an exact independent battle group is removed without losing the different outfit, selected cover or unrelated binding", (t) => {
  const f = fixture(t);
  const keeper = f.mod("Live", [...fighter(), picture(illustration, "version A")]);
  const donor = f.mod(
    "DISABLED_Copy",
    [...fighter(), picture(illustration, "version B")],
    { selection: "preview.png", previewPicked: 1 },
    true,
  );
  f.write(path.join(donor.dir, "preview.png"), "manual picture");
  const before = footprint(f.options.library);
  const plan = f.plan();
  assert.equal(plan.summary.remove, 1);
  assert.equal(plan.summary.ab.excess, 0);
  assert.equal(plan.summary.protectedCoversRetained, 1);
  assert.deepEqual(plan.changes[0].retainedKeys, [ab + "::illustration::char_001_demo_1"]);
  assert.equal(sources(plan, "Demo/Live", battle).transfers[0].source, "Demo/DISABLED_Copy");
  assert.deepEqual(footprint(f.options.library), before);
  assert.equal(apply(f.options).moved, 3);
  assert.equal(store.get(keeper.owner, files.BINDING_FIELD), keeper.raw);
  assert.equal(store.get(donor.owner, "selection"), "preview.png");
  assert.equal(fs.readFileSync(path.join(donor.dir, "preview.png"), "utf8"), "manual picture");
  assert.equal(files.readBindings(donor.dir).bindings.size, 1);
  assert.equal(selection.available(keeper.dir).bundles.find((b) => b.key === battle).targets.length, 3);
  assert.equal(selection.available(donor.dir).bundles.length, 1);
  store.close();
  assert.equal(rollback(f.options).moved, 3);
  assert.deepEqual(footprint(f.options.library), before);
  assert.equal(store.get(donor.owner, files.BINDING_FIELD), donor.raw);
});

test("a whole duplicate moves with its original metadata and comes back without overwriting another user's changes", (t) => {
  const f = fixture(t);
  f.mod("Active", fighter());
  const other = f.mod("DISABLED_Other", fighter(), { "arknights-source": '{"sourceArchives":["original.zip"]}' });
  f.write(path.join(other.dir, "LICENSE"), "author");
  const old = footprint(f.options.library);
  const plan = f.plan();
  assert.equal(plan.summary.fine.identicalPackages, 1);
  assert.equal(plan.summary.actions.whole, 1);
  assert.deepEqual(plan.involved.find((item) => item.owner === other.owner).provenance.archives, ["original.zip"]);
  apply(f.options);
  assert(!fs.existsSync(other.dir));
  assert.equal(store.get(other.owner, files.BINDING_FIELD), undefined);
  store.close();
  fs.mkdirSync(other.dir);
  assert.throws(() => rollback(f.options), /占用/);
  fs.rmdirSync(other.dir);
  rollback(f.options);
  assert.deepEqual(footprint(f.options.library), old);
  assert.equal(store.get(other.owner, files.BINDING_FIELD), other.raw);
});

test("same AB and skeleton do not make an incomplete model, alternate texture or different skin equivalent", (t) => {
  const f = fixture(t);
  const first = fighter(),
    second = fighter();
  second[0].content = "X".repeat(first[0].content.length);
  const cached = JSON.stringify({
    plans: first.map((row, i) => ({
      target: "files/" + i + path.extname(row.target),
      sha256: store.digest(row.content),
    })),
  });
  f.mod("Active", first, { conversion: cached });
  f.mod("DISABLED_Changed", second, { conversion: cached });
  f.mod("DISABLED_Part", fighter().slice(1));
  f.mod("DISABLED_Unknown", [...fighter(), picture("shared.png")]);
  f.mod("DISABLED_Different", [picture("illust_char_001_demo_skin#1.png", "pixels", "skinpack/char_001_demo.ab")]);
  f.mod("DISABLED_Skin", [picture("illust_char_001_demo_skin#2.png", "pixels", "skinpack/char_001_demo.ab")]);
  const plan = f.plan();
  assert.equal(plan.summary.remove, 0);
  assert.equal(plan.summary.staleDigests, 1);
});

test("presets, explicit bundle selections, manual notes and two enabled variants remain protected", (t) => {
  const f = fixture(t);
  f.mod("Live", fighter());
  f.mod("AlsoLive", fighter());
  f.mod("DISABLED_Preset", fighter());
  f.mod("DISABLED_MyNote", fighter(), { metadata: '{"notes":"keep"}' });
  f.mod("DISABLED_Selection", fighter(), { "arknights-bundles": JSON.stringify([battle]) });
  f.write(
    path.join(f.options.profile, "presets.json"),
    JSON.stringify({
      presetsByGame: { arknights: { presets: [{ mods: [{ character: "Demo", mod: "Preset", enabled: false }] }] } },
    }),
  );
  const plan = f.plan();
  assert.equal(plan.summary.presets, 1);
  assert.equal(plan.summary.protected.preset, 1);
  assert.equal(plan.summary.remove, 0);
  assert.equal(plan.protectedDuplicates[0].length, 5);
});

test("raw ABs require matching logical origin as well as complete content", (t) => {
  const f = fixture(t);
  for (const [dir, file] of [
    ["A", "avg/imgs/demo.abcdef.ab"],
    ["DISABLED_B", "avg/imgs/demo.ab"],
    ["DISABLED_C", "avg/imgs/other.ab"],
    ["DISABLED_D", "demo.ab"],
  ])
    f.write(path.join(f.pathOf(dir), file), "full bytes");
  const plan = f.plan();
  assert.equal(plan.summary.rawFiles, 4);
  assert.equal(plan.summary.remove, 1);
  assert.equal(plan.summary.noKey, 1);
  assert.equal(plan.chosen[0].key, "avg/imgs/demo.ab");
  assert.equal(plan.chosen[0].from, "Demo/DISABLED_B");
  apply(f.options);
  assert(fs.existsSync(f.pathOf("DISABLED_C")));
  rollback(f.options);
  assert(fs.existsSync(f.pathOf("DISABLED_B")));
});

test("a failed transfer restores earlier moves and a changed selection blocks a stale plan", (t) => {
  const f = fixture(t);
  f.mod("Live", fighter());
  f.mod("DISABLED_Trim", [...fighter(), picture(illustration)]);
  const baseline = footprint(f.options.library);
  f.plan();
  const rename = fs.renameSync;
  let transfers = 0;
  fs.renameSync = (from, to) => {
    if (to.startsWith(f.options.backup + path.sep) && ++transfers === 2) throw Error("fixture lock");
    rename(from, to);
  };
  try {
    assert.throws(() => apply(f.options), /fixture lock/);
  } finally {
    fs.renameSync = rename;
  }
  assert.deepEqual(footprint(f.options.library), baseline);
  assert.equal(rollback(f.options).moved, 0);
  f.options.backup += "-next";
  store.set(store.owner(f.pathOf("DISABLED_Trim")), "arknights-bundles", JSON.stringify([battle]));
  store.close();
  assert.throws(() => apply(f.options), /预检|审核/);
  assert(!fs.existsSync(f.options.backup));
});

test("a dynamic package with another material and an ambiguous shared atlas stay intact", (t) => {
  const f = fixture(t);
  const dyn = "arts/dynchars/char_001_demo.ab";
  f.mod("A", [picture("dyn.skel", "x", dyn), picture("material.png", "a", dyn)]);
  f.mod("DISABLED_B", [picture("dyn.skel", "x", dyn), picture("material.png", "b", dyn)]);
  f.mod("DISABLED_C", [...fighter(), picture("unidentified.png", "a")]);
  f.mod("DISABLED_D", [...fighter(), picture("unidentified.png", "b")]);
  f.mod("DISABLED_E", fighter());
  const plan = f.plan();
  assert.equal(plan.summary.remove, 0);
});
