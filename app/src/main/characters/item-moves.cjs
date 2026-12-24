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

// moves: [{ from, to }], folders below modsPath that have been renamed on disk already. `found` is what
// script-paths.scan() saw before. All of it or, with an error, nothing.
function carryAlong(gameId, modsPath, moves, found) {
  const relocate = scripts.relocator(moves.map(({ from, to }) => ({ from: path.relative(modsPath, from), to: path.relative(modsPath, to) })));
  const { owned } = found, written = [];
  const change = (file, before, after) => {
    const original = fs.readFileSync(file), content = original.toString("latin1");
    const next = scripts.rewrite(content, { relocate, owned, before, after });
    if (next === content) return;
    written.push([file, original]);
    writeAtomic(file, Buffer.from(next, "latin1"));
  };
  try {
    store.transaction(() => {
      for (const { from, to } of moves) store.move(from, to);
      renameNamespaces(scopeOf(gameId, modsPath), name => {
        const moved = scripts.isOwned(name, owned) ? null : relocate(name.split("\\").slice(1));
        return moved && ["mods", ...moved.levels].join("\\").toLowerCase();
      });
      for (const script of found.scripts) {
        const before = scripts.levelsOf(script), after = relocate(before)?.levels || before;
        change(path.join(modsPath, ...after), before.slice(0, -1), after.slice(0, -1));
      }
      for (const file of USER_FILES.map(name => path.join(path.dirname(modsPath), name))) if (fs.existsSync(file)) change(file, [], []);
    });
  } catch (error) {
    for (const [file, original] of written) writeAtomic(file, original);
    throw error;
  }
}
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
module.exports = { moveItem, carryAlong };
