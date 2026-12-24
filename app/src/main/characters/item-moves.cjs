"use strict";

// Moves folders of items within a library, with everything that is kept by their path: the preferences and saved states
// in the manager's database, the values the game's own files keep per script, and the scripts that name others by where
// they lie. 3DMigoto calls the variables of a script without a namespace after its path: $\mods\<item>\<Mod>\mod.ini\x.
const fs = require("node:fs");
const path = require("node:path");
const store = require("../mods/store.cjs");
const scripts = require("./script-paths.cjs");
const { scopeOf, renameNamespaces } = require("../persist/relocate.cjs");
const { writeAtomic } = require("../install/mi-forks.cjs");
const USER_FILES = ["d3dx_user.ini", "efmr-user.ini"];

// What writeAtomic() leaves beside a file when the process ends in the middle of it.
function clearUnfinished(file) {
  const folder = path.dirname(file), start = path.basename(file) + ".qaqr-update-";
  for (const name of fs.readdirSync(folder)) if (name.startsWith(start)) fs.rmSync(path.join(folder, name), { force: true });
}
// The database notes here which sorting of a library it has followed, by the id in the journal (shelf-migration.cjs).
const FOLLOWED = "library-sorting";

// moves: [{ from, to }], folders below modsPath that have been renamed on disk already. `found` is what
// script-paths.scan() saw before. All of it or, with an error, nothing.
//
// A sorting can be cut off anywhere and is carried out again from its journal, but nothing here may be done twice: a
// path that was changed would be changed once more. `id` tells whether the database, which is written last, has followed
// already. `originals` is a folder that gets each file as it was before its change, by its place in found.scripts or its
// name: a file that differs from its original has been changed. The Rust version of the manager goes by the same names.
function carryAlong(gameId, modsPath, moves, found, { id, originals } = {}) {
  const scope = scopeOf(gameId, modsPath);
  if (id && store.get(scope, FOLLOWED) === id) return;
  const relocate = scripts.relocator(moves.map(({ from, to }) => ({ from: path.relative(modsPath, from), to: path.relative(modsPath, to) })));
  const files = [...found.scripts.map((script, index) => {
    const before = scripts.levelsOf(script), after = relocate(before)?.levels || before;
    return { name: String(index), file: path.join(modsPath, ...after), before: before.slice(0, -1), after: after.slice(0, -1) };
  }), ...USER_FILES.map(name => ({ name, file: path.join(path.dirname(modsPath), name), before: [], after: [] }))];
  const kept = new Map(), read = file => fs.existsSync(file) ? fs.readFileSync(file) : null;
  const original = name => kept.get(name) || originals && read(path.join(originals, name)) || null;
  const keep = (name, bytes) => { if (originals) writeAtomic(path.join(originals, name), bytes); else kept.set(name, bytes); };
  try {
    store.transaction(() => {
      for (const { from, to } of moves) store.move(from, to);
      renameNamespaces(scope, name => {
        const moved = scripts.isOwned(name, found.owned) ? null : relocate(name.split("\\").slice(1));
        return moved && ["mods", ...moved.levels].join("\\").toLowerCase();
      });
      for (const { name, file, before, after } of files) {
        const bytes = read(file), first = original(name);
        if (first) clearUnfinished(file);
        if (!bytes || first && !first.equals(bytes)) continue;
        const content = bytes.toString("latin1"), next = scripts.rewrite(content, { relocate, owned: found.owned, before, after });
        if (next === content) continue;
        if (!first) keep(name, bytes);
        writeAtomic(file, Buffer.from(next, "latin1"));
      }
      if (id) store.set(scope, FOLLOWED, id);
    });
  } catch (error) {
    // Also what an earlier run that was cut off had changed.
    for (const { name, file } of files) {
      const first = original(name);
      if (first && read(file)?.equals(first) === false) writeAtomic(file, first);
    }
    throw error;
  }
}
// Once the journal is no longer needed, neither is the note.
const forget = (gameId, modsPath) => store.set(scopeOf(gameId, modsPath), FOLLOWED, null);
function moveItem(gameId, modsPath, from, to) {
  if (fs.existsSync(to) && from.toLowerCase() !== to.toLowerCase()) throw Object.assign(Error("exists"), { code: "EEXIST" });
  const found = scripts.scan(modsPath, from);
  fs.mkdirSync(path.dirname(to), { recursive: true });
  fs.renameSync(from, to);
  try {
    carryAlong(gameId, modsPath, [{ from, to }], found);
  } catch (error) {
    fs.renameSync(to, from);
    throw error;
  }
}
module.exports = { moveItem, carryAlong, forget };
