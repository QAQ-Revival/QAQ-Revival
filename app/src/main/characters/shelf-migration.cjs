"use strict";

// Sorts a library of the older flat layout, Mods/<Item>/<Mod>, into tabs on disk (shelves.cjs). It runs by itself when
// the manager starts or first opens such a library, while its game is closed: a runtime that is running still knows
// every script by its old path and would write the options back under that.
//
// Folders are only renamed within the library, never copied. They gather in a staging folder first, because an item
// can have the name of its tab (武器/武器), and the staging folder holds a journal: an interrupted run goes on where it
// stopped, and one that fails puts everything back, so the flat library goes on working until the next start.
const crypto = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");
const shelves = require("./shelves.cjs");
const itemMoves = require("./item-moves.cjs");
const scripts = require("./script-paths.cjs");
const { writeAtomic } = require("../install/mi-forks.cjs");
const STAGING = shelves.SORTING, JOURNAL = "journal.json", REMOVED = ".removed", ORIGINALS = ".originals";
// What the cleanup of loose files sets aside. It is no item and stays where it is.
const SET_ASIDE = /^DISABLED_loose-/i;
const COVER = /\.(?:png|jpe?g|webp|gif|bmp)$|^(?:desktop\.ini|thumbs\.db)$/i;

// isItem(name) says whether the game's catalogue knows a name. Of the others, a folder with a Mod's files at its top
// is a Mod someone dropped in: it stays, for the cleanup to file.
function planOf(modsPath, { roster = [], isItem = () => false } = {}) {
  const items = [], removed = [];
  for (const { name } of shelves.folders(shelves.read(modsPath))) {
    if (SET_ASIDE.test(name)) continue;
    const directory = path.join(modsPath, name), entries = shelves.read(directory), place = shelves.placeOfName(name);
    // 武器, 大世界 ... with nothing but a cover image only stood for what is a tab now.
    if (place && entries.every(entry => entry.isFile() && COVER.test(entry.name))) removed.push(name);
    else if (place || isItem(name) || !shelves.isMod(entries) || shelves.folders(entries).some(entry => shelves.isMod(shelves.read(path.join(directory, entry.name))))) {
      items.push({ name, place: place || shelves.defaultPlace(name) });
    }
  }
  const layout = shelves.arrange(roster, items.map(item => item.place));
  return { items: items.map(({ name, place }) => ({ name, to: `${layout.folderOf(place)}/${name}` })), removed, folders: layout.folders };
}
// options.found is what script-paths.scan() saw, when that was done beforehand; it is the slow part.
function sortLibrary(modsPath, options) {
  const { carryAlong = itemMoves.carryAlong, gameId } = options;
  const staging = path.join(modsPath, STAGING), file = path.join(staging, JOURNAL);
  const inLibrary = relative => path.join(modsPath, relative), staged = relative => path.join(staging, relative);
  const clear = () => {
    itemMoves.forget(gameId, modsPath);
    fs.rmSync(staging, { recursive: true, force: true });
  };
  // The library was done, only its staging folder was not cleared away.
  if (shelves.isShelved(modsPath)) {
    if (fs.existsSync(staging)) clear();
    return { sorted: false };
  }
  let journal = null;
  try {
    journal = JSON.parse(fs.readFileSync(file, "utf8"));
  } catch (error) {
    if (error.code !== "ENOENT") throw error;
  }
  const save = step => writeAtomic(file, JSON.stringify(Object.assign(journal, step)));
  if (!journal) {
    journal = { id: crypto.randomUUID(), ...planOf(modsPath, options), found: options.found || scripts.scan(modsPath) };
    fs.mkdirSync(staging, { recursive: true });
    save();
  }
  const rename = (from, to) => {
    if (!fs.existsSync(from)) return;
    fs.mkdirSync(path.dirname(to), { recursive: true });
    fs.renameSync(from, to);
  };
  const steps = [...journal.items.map(({ name, to }) => [name, to]), ...journal.removed.map(name => [name, `${REMOVED}/${name}`])];
  const tabs = [...new Set(journal.items.map(({ to }) => to.split("/")[0]))];
  try {
    if (!journal.staged) {
      for (const [name, to] of steps) rename(inLibrary(name), staged(to));
      save({ staged: true });
    }
    for (const tab of tabs) rename(staged(tab), inLibrary(tab));
    if (!journal.carried) {
      carryAlong(gameId, modsPath, journal.items.map(({ name, to }) => ({ from: inLibrary(name), to: inLibrary(to) })), journal.found,
        // A journal of the first version has no id.
        journal.id ? { id: journal.id, originals: path.join(staging, ORIGINALS) } : {});
      save({ carried: true });
    }
    for (const folder of journal.folders) fs.mkdirSync(inLibrary(folder), { recursive: true });
    shelves.writeMarker(modsPath, Object.fromEntries(journal.items.map(({ name, to }) => [name, to])));
  } catch (error) {
    // Once the options have followed, the next start only finishes the rest.
    if (!journal.carried) {
      if (journal.staged) for (const tab of tabs) if (!fs.existsSync(staged(tab))) rename(inLibrary(tab), staged(tab));
      for (const [name, to] of steps) rename(staged(to), inLibrary(name));
      fs.rmSync(staging, { recursive: true, force: true });
    }
    throw error;
  }
  clear();
  return { sorted: true, items: journal.items.length, removed: journal.removed };
}
module.exports = { STAGING, planOf, sortLibrary };
