"use strict";

// Scripts that name something by where it lies in the library, and how they read after folders moved:
// - a script without a namespace is called after its path, and others use that name:
//     run = CommandList\Mods\<Item>\<Mod>\body.ini\Draw
// - a file of another item is named relative to the script: filename = ..\..\<Item>\shared.dds
// A script can also declare such a path as its namespace. That is a name like any other: it stays, and so does all that
// uses it. Texts are read as latin1, which keeps every byte that is not part of a renamed path.
const fs = require("node:fs");
const path = require("node:path");
const SCRIPT = /\.(?:ini|vkini|efvk|efpart)$/i;
const DECLARED = /^[ \t]*namespace[ \t]*=[ \t]*(mods\\[^;\r\n]*)/gim;
const NAMED = /(?:^|[^\\\w.:])(?:\$|[a-z]+)\\mods\\/gi;
const RELATIVE = /^([ \t]*[^=;\r\n]+=[ \t]*)((?:\.\.[\\/])+)([^\r\n]*)/;
const text = bytes => Buffer.from(bytes, "latin1").toString("utf8");
const bytes = value => Buffer.from(value, "utf8").toString("latin1");
const levelsOf = relative => relative.split(/[\\/]/).filter(level => level && level !== ".");
const isComment = line => /^[ \t]*;/.test(line);

// { owned: the declared names that are paths, scripts: those that may have to change }, below one folder of a library.
function scan(modsPath, folder = modsPath) {
  const owned = new Set(), scripts = [];
  const walk = (directory, levels) => {
    for (const entry of fs.readdirSync(directory, { withFileTypes: true })) {
      const file = path.join(directory, entry.name);
      if (entry.isDirectory()) walk(file, levels + 1);
      else if (entry.isFile() && SCRIPT.test(entry.name)) {
        const content = fs.readFileSync(file, "latin1");
        if (/mods\\/i.test(content)) for (const [, name] of content.matchAll(DECLARED)) owned.add(text(name.trim()).toLowerCase());
        if (/[$a-z]\\mods\\/i.test(content) || [...content.matchAll(/=[ \t]*((?:\.\.[\\/])+)/g)].some(match => match[1].length / 3 >= levels)) {
          scripts.push(path.relative(modsPath, file));
        }
      }
    }
  };
  walk(folder, levelsOf(path.relative(modsPath, folder)).length);
  return { owned: [...owned], scripts };
}
const isOwned = (name, owned) => owned.some(own => name === own || name.startsWith(own + "\\"));
// moves: [{ from, to }] relative to the library. Finds the new place of a path in it, with the depth of the folder that
// moved, or null when none of its folders has.
function relocator(moves) {
  const places = new Map(moves.map(({ from, to }) => [levelsOf(from).join("\\").toLowerCase(), levelsOf(to)]));
  return levels => {
    for (let depth = Math.min(3, levels.length); depth; depth--) {
      const to = places.get(levels.slice(0, depth).join("\\").toLowerCase()), name = levels[depth - 1];
      if (!to) continue;
      // Only the folder's place is new; its name keeps the case it was written in.
      const last = to.at(-1).toLowerCase() === name.toLowerCase() ? name : to.at(-1);
      return { depth, levels: [...to.slice(0, -1), last, ...levels.slice(depth)] };
    }
    return null;
  };
}
function renameNamed(line, { relocate, owned }) {
  // From the last on, so that the places of the others stay right.
  for (const match of [...line.matchAll(NAMED)].reverse()) {
    const start = match.index + match[0].length, levels = text(line.slice(start)).split("\\");
    if (levels.length < 2 || isOwned(("mods\\" + levels.join("\\")).toLowerCase(), owned)) continue;
    const moved = relocate(levels);
    if (moved) line = line.slice(0, start) + bytes(moved.levels.join("\\"));
  }
  return line;
}
function renameRelative([line, head, up, rest], { relocate, before, after }) {
  const separator = up[2], count = up.length / 3, left = before.length - count;
  const climb = levels => `..${separator}`.repeat(levels);
  if (left < 0) return head + climb(after.length - left) + rest;
  const own = relocate(before);
  // What lies in the folder that moved as a whole is where it was, seen from the script.
  if (own && left >= own.depth) return line;
  const target = [...before.slice(0, left), ...text(rest).split(/[\\/]/)], moved = relocate(target);
  return own || moved ? head + climb(after.length) + bytes((moved?.levels || target).join(separator)) : line;
}
// The content of a script that lay in the folder `before` and lies in `after` now, both as levels below the library.
function rewrite(content, places) {
  return content.replace(/[^\r\n]+/g, line => {
    if (isComment(line)) return line;
    const relative = RELATIVE.exec(line);
    return relative ? renameRelative(relative, places) : renameNamed(line, places);
  });
}
module.exports = { scan, relocator, rewrite, isOwned, levelsOf };
