const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const Module = require('node:module');
const test = require('node:test');

// The tidying of a library only offers what cannot be a Mod. It once took every folder without a Chinese name for a
// leftover, and set aside whole libraries of working Mods.
test('a Mod is never offered as a leftover for what it is called, in a sorted and in an older library', t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'qaqr-cleanup-')), load = Module._load;
  const data = process.env.QAQR_DATA_DIR;
  process.env.QAQR_DATA_DIR = path.join(root, 'data');
  t.after(() => {
    Module._load = load;
    if (data === undefined) delete process.env.QAQR_DATA_DIR; else process.env.QAQR_DATA_DIR = data;
    fs.rmSync(root, { recursive: true, force: true });
  });
  Module._load = function (name, ...rest) {
    return name === 'electron' ? { app: { getPath: () => root, getAppPath: () => root, isPackaged: false, on() {}, once() {} }, ipcMain: { handle() {}, on() {} }, BrowserWindow: { getAllWindows: () => [] } } : load.call(this, name, ...rest);
  };
  require('../app/src/main/config/store.cjs').currentConfig = { games: [{ id: 'endfield', modFolderPath: path.join(root, 'none/Mods') }], activeGameId: 'endfield' };
  const { scanLooseRootModFolders } = require('../app/src/main/characters/cleanup.cjs');
  const shelves = require('../app/src/main/characters/shelves.cjs');
  const files = ['艾维文娜/Avywenna_Modular/mod.ini', '艾维文娜/DISABLED_Encore Dress/mod.ini', '艾维文娜/泳装/mod.ini', '艾维文娜/Textures/a.dds', '艾维文娜/left.ini', '艾维文娜/_cover.png'];
  for (const [name, top] of [['flat', ''], ['sorted', '角色/']]) {
    const mods = path.join(root, name, 'Mods');
    for (const file of [...files.map(file => top + file), ...(top ? ['公用/ModularFollow/ModularFollow/mod.ini'] : [])]) {
      fs.mkdirSync(path.dirname(path.join(mods, file)), { recursive: true });
      fs.writeFileSync(path.join(mods, file), 'x');
    }
    if (top) shelves.writeMarker(mods);
    const { characterGroups, rootFolders, rootFiles } = scanLooseRootModFolders(mods, 'endfield');
    assert.deepEqual(characterGroups.map(group => [group.characterName, group.items.map(item => [item.name, item.reason]).sort()]),
      [['艾维文娜', [['Textures', 'resource-directory'], ['left.ini', 'loose-file']]]], name);
    assert.deepEqual([rootFolders, rootFiles], [[], []], name);
  }
});
