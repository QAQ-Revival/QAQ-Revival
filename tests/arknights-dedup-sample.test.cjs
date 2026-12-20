"use strict";

// Opt-in: the supplied audit is used only to locate a sample and read its
// sources. All writes, including the trial database, stay in a fresh fixture.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const os = require("node:os");
const { audit, apply, rollback } = require("../tools/arknights-dedup.cjs");
const { context, snapshot } = require("../tools/arknights-library.cjs");
const { child, fileDigest } = require("../tools/arknights-dedup-audit.cjs");
const labels = require("../app/src/main/mods/arknights-import-labels.cjs");
const files = require("../app/src/main/games/arknights/files.cjs");
const store = require("../app/src/main/mods/store.cjs");
const review = process.env.QAQR_DEDUP_SAMPLE;
const evidence = process.env.QAQR_DEDUP_LABEL_SAMPLE;

test(
  "isolated real-package sample: retained covers, mixed groups and full recovery",
  { skip: !review || !evidence },
  (t) => {
    const plan = JSON.parse(fs.readFileSync(review));
    const rules = new Map(JSON.parse(fs.readFileSync(evidence)).entries.map((item) => [item.owner, item.rule]));
    const ctx = context(plan);
    const base = fs.realpathSync(os.tmpdir()),
      root = fs.mkdtempSync(path.join(base, "ark-dedup-sample-"));
    const data = path.join(root, "data"),
      library = path.join(data, "Arknights/Mods"),
      profile = path.join(root, "profile");
    const options = { data, library, profile, plan: path.join(root, "sample.json"), backup: path.join(root, "stash") };
    const previous = [process.env.QAQR_DATA_DIR, process.env.QAQR_USER_DATA];
    assert(!files.inside(root, ctx.data) && !files.inside(root, ctx.library));
    assert(!store.connectedRoot());
    process.env.QAQR_DATA_DIR = data;
    process.env.QAQR_USER_DATA = path.join(root, "scratch");
    t.after(() => {
      store.close();
      for (const [i, k] of ["QAQR_DATA_DIR", "QAQR_USER_DATA"].entries()) {
        if (previous[i] === undefined) delete process.env[k];
        else process.env[k] = previous[i];
      }
      if (path.dirname(fs.realpathSync(root)) === base && path.basename(root).startsWith("ark-dedup-sample-"))
        fs.rmSync(root, { recursive: true, force: true });
    });
    fs.mkdirSync(profile);
    fs.writeFileSync(
      path.join(profile, "config.json"),
      JSON.stringify({ games: [{ id: "arknights", modFolderPath: library }] }),
    );
    const coverOwners = new Set(plan.involved.filter((m) => m.disabled && m.cover).map((m) => m.name));
    const composite = plan.changes.find((c) => c.type === "whole" && c.name.startsWith("Mon3tr/"));
    const chosen = plan.chosen.filter((g) => coverOwners.has(g.from) || g.from === composite?.name);
    const selected = new Set(chosen.flatMap((g) => [g.from, g.to]));
    const checked = plan.involved.filter((m) => selected.has(m.name));
    assert(checked.length > 0 && checked.length < 20);
    snapshot(ctx, (db) => {
      for (const m of checked) {
        const src = child(ctx.library, m.name),
          dest = child(library, m.name);
        files.assertNoLinks(src);
        assert.equal(store.owner(dest), m.owner);
        fs.mkdirSync(path.dirname(dest), { recursive: true });
        fs.cpSync(src, dest, {
          recursive: true,
          verbatimSymlinks: true,
          filter: (file) => {
            assert(!fs.lstatSync(file).isSymbolicLink());
            return true;
          },
        });
        store.transaction(() => {
          for (const { field, value } of db.prepare("SELECT field,value FROM preferences WHERE owner=?").all(m.owner)) {
            store.set(m.owner, field, value);
            if (field === "tagsSource") {
              const row = db.prepare("SELECT * FROM blobs WHERE hash=?").get(value);
              store.sql("INSERT OR IGNORE INTO blobs VALUES(?,?)").run(row.hash, row.bytes);
            }
          }
          if (rules.has(m.owner)) store.set(m.owner, labels.FIELD, JSON.stringify(rules.get(m.owner)));
        });
      }
    });
    function signatures() {
      const entries = fs.readdirSync(library, { recursive: true, withFileTypes: true });
      const folders = entries
        .filter((e) => e.isDirectory())
        .map((e) => path.relative(library, path.join(e.parentPath, e.name)))
        .sort();
      const hashes = entries
        .filter((e) => e.isFile())
        .map((e) => path.join(e.parentPath, e.name))
        .sort()
        .map((f) => [path.relative(library, f), fileDigest(f)]);
      const prefs = store
        .sql("SELECT owner,field,value FROM preferences ORDER BY owner,field")
        .all()
        .map((r) => [r.owner, r.field, ArrayBuffer.isView(r.value) ? store.digest(r.value) : r.value]);
      store.close();
      return { folders, hashes, prefs };
    }
    const before = signatures();
    const preview = audit(options);
    assert.equal(preview.summary.labelsPending, 0);
    assert.equal(preview.summary.protectedCoversRetained, coverOwners.size);
    assert.equal(preview.chosen.filter((g) => coverOwners.has(g.from)).length, 7);
    assert(preview.summary.actions.whole >= 1);
    fs.writeFileSync(options.plan, JSON.stringify(preview));
    const applied = apply(options);
    for (const m of checked.filter((m) => m.cover))
      assert.equal(fileDigest(path.join(child(library, m.name), "preview.png")), m.cover);
    for (const item of preview.chosen) {
      const report = files.assertLoadable(child(library, item.to), null, [item.keepKey]);
      assert.deepEqual(
        report.resources.map((r) => r.relative.split(path.sep).join("/")).sort(),
        item.retain.map((r) => r.file).sort(),
      );
    }
    store.close();
    const repeated = audit(options);
    assert.equal(repeated.summary.remove, 0);
    assert.equal(repeated.summary.fine.units, preview.summary.fine.units - preview.summary.remove);
    const reversed = rollback(options);
    assert.equal(reversed.moved, applied.moved);
    assert.deepEqual(signatures(), before);
    console.log(
      JSON.stringify({
        packages: checked.length,
        files: before.hashes.length,
        preferences: before.prefs.length,
        units: preview.summary.fine.units,
        removed: preview.summary.remove,
        actions: preview.summary.actions,
        remaining: repeated.summary.fine.units,
        restored: reversed.moved,
      }),
    );
  },
);
