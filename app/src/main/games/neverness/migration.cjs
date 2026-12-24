"use strict";

// Before Pak became a loader of its own, its enabled Mods lived in the game (Paks\MOD\<character>\<Mod>) and the
// disabled ones in a folder beside NEMI. Both move into the library, where enabled is a matter of the name.
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const { hasPackages } = require("../pak/files.cjs");
const PREFIX = "DISABLED_";
const folders = directory => {
  try {
    return fs.readdirSync(directory, { withFileTypes: true }).filter(entry => entry.isDirectory()).map(entry => entry.name);
  } catch {
    return [];
  }
};
async function moveFolder(from, to) {
  await fs.promises.mkdir(path.dirname(to), { recursive: true });
  try {
    await fs.promises.rename(from, to);
  } catch (error) {
    if (error.code !== "EXDEV") throw error;
    // The game is often on another drive. The original goes only once the copy is complete.
    const partial = path.join(path.dirname(to), "." + path.basename(to) + ".moving");
    await fs.promises.rm(partial, { recursive: true, force: true });
    await fs.promises.cp(from, partial, { recursive: true });
    await fs.promises.rename(partial, to);
    await fs.promises.rm(from, { recursive: true, force: true });
  }
}
// sources: [{ folder, enabled }]; characterName turns a folder's name into the character's current one. Returns how
// many Mods moved. Anything that is not one of QAQR's Mods stays put.
async function migratePakMods({ sources, target, characterName = name => name, folderOf = name => path.join(target, name), moved = () => {} }) {
  let count = 0;
  for (const { folder, enabled } of sources) {
    for (const character of folders(folder)) {
      // A folder with packages of its own is a Mod the player put there by hand, not a character.
      const own = path.join(folder, character);
      if (fs.readdirSync(own).some(name => /\.(?:pak|utoc|ucas)$/i.test(name))) continue;
      for (const name of folders(own)) {
        const from = path.join(own, name), clean = name.replace(/^DISABLED_/i, "");
        if (!clean || !hasPackages(from)) continue;
        const parent = folderOf(characterName(character)), on = enabled && name === clean;
        const taken = candidate => fs.existsSync(path.join(parent, candidate)) || fs.existsSync(path.join(parent, PREFIX + candidate));
        let free = clean;
        for (let index = 2; taken(free); index++) free = `${clean} (${index})`;
        const to = path.join(parent, (on ? "" : PREFIX) + free);
        await moveFolder(from, to);
        moved(from, to);
        count += 1;
      }
      await fs.promises.rmdir(own).catch(() => {});
    }
  }
  return count;
}
// Where earlier versions kept them: enabled ones in the game, disabled ones in the folder the user picked, beside
// NEMI, or at the root of the game's drive.
function legacyFolders(game, client, nemiRoot) {
  const drive = game.gamePath ? path.parse(game.gamePath).root : "";
  return [
    client.found && { folder: path.join(client.paks, "MOD"), enabled: true },
    ...[game.nevernessDx12DisabledModsDir, path.join(nemiRoot, "Disabled-Pak-Mods"), ...(drive ? ["QAQR_Neverness_Disabled_Pak_Mods", "QAQManager_Neverness_Disabled_Pak_Mods"].map(name => path.join(drive, name)) : [])]
      .filter(Boolean).map(folder => ({ folder, enabled: false }))
  ].filter(source => source && fs.existsSync(source.folder));
}
// The plugin earlier versions left beside the client. Only that very file is removed.
const PLUGIN_SHA256 = "1374ac9e894e45e802f983958599b7c396b11d2cf8fac9b4556bac73d453798b";
function removeLegacyPlugin(win64) {
  const file = path.join(win64, "plugins", "UniversalSigBypasser.asi");
  try {
    if (crypto.createHash("sha256").update(fs.readFileSync(file)).digest("hex") !== PLUGIN_SHA256) return false;
    fs.rmSync(file);
    fs.rmdirSync(path.dirname(file));
  } catch { /* Not there, or its folder holds other plugins. */ }
  return !fs.existsSync(file);
}
module.exports = { migratePakMods, legacyFolders, removeLegacyPlugin };
