const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const { isOfficialLauncherPath, resolveOfficialLauncherPath, resolveEndfieldLaunchParent, buildEndfieldGamePathCandidates } = require('../app/src/main/games/official-launcher.cjs');

function fixture(t) {
  const directory = path.resolve(__dirname, '../test-results');
  fs.mkdirSync(directory, { recursive: true });
  const root = fs.mkdtempSync(path.join(directory, 'official-launcher-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const write = relative => {
    const file = path.join(root, relative);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, 'Synthetic executable, never executed');
    return file;
  };
  return { root, write };
}

test('official launcher detection uses the game installation and preserves explicit selections', t => {
  const { root, write } = fixture(t);
  const nearby = write('miHoYo Launcher/launcher.exe');
  const selected = write('custom/launcher.exe');
  const game = { id: 'genshin-impact', gamePath: write('miHoYo Launcher/games/Genshin Impact Game/YuanShen.exe') };
  assert.equal(resolveOfficialLauncherPath(game, { roots: [root] }), nearby);
  game.officialLauncherPath = selected;
  assert.equal(resolveOfficialLauncherPath(game, { roots: [root] }), selected);
  fs.unlinkSync(selected);
  assert.equal(resolveOfficialLauncherPath(game, { roots: [root] }), '', 'a removed selection must not open another installation');
  assert.equal(isOfficialLauncherPath(game, game.gamePath), false, 'the game client is not the official launcher');
  assert.equal(isOfficialLauncherPath(game, write('XXMI Launcher.exe')), false);
  game.modLoaderPath = nearby;
  assert.equal(isOfficialLauncherPath(game, nearby), false, 'never open the configured Mod loader');
});

test('official detection handles a separate launcher and the nested NTE client', t => {
  const { root, write } = fixture(t);
  const shared = write('HoYoPlay/launcher.exe');
  for (const id of ['genshin-impact', 'zzz', 'honkai-star-rail']) {
    assert.equal(resolveOfficialLauncherPath({ id }, { roots: [root] }), shared);
  }
  fs.unlinkSync(shared);
  const hoyoplay = write('HoYoPlay/HoYoPlay.exe');
  assert.equal(resolveOfficialLauncherPath({ id: 'genshin-impact' }, { roots: [root] }), hoyoplay);
  assert.equal(isOfficialLauncherPath({ id: 'endfield' }, hoyoplay), false);
  const launcher = write('Neverness To Everness/NTELauncher/NTELauncher.exe');
  const game = { id: 'neverness-to-everness', gamePath: write('Neverness To Everness/Client/WindowsNoEditor/HT/Binaries/Win64/HTGame.exe') };
  assert.equal(resolveOfficialLauncherPath(game, { roots: [root] }), launcher);
  assert.equal(isOfficialLauncherPath(game, shared), false);
});

test('OFFICIAL opens only the official launcher without arguments or any Mod preparation', async t => {
  const { write } = fixture(t);
  const launcher = write('official/launcher.exe');
  const nteLauncher = write('official/NTELauncher.exe');
  let activeGame;
  let launchResult = { success: true };
  const requests = [];
  let cancelledEffWatchers = 0;
  const restored = [];
  let handler;
  const unexpected = () => assert.fail('Official launch must not prepare or start a Mod component');
  const dependencies = {
    electron: { ipcMain: { handle: (channel, callback) => { assert.equal(channel, 'launch-game'); handler = callback; } } },
    '../../shared/i18n/core.cjs': { t: key => key },
    '../runtime/random-executable.cjs': { launchRandomExecutable: unexpected, getRandomLaunchSettings: unexpected },
    '../system/launch.cjs': { getDirectLaunchMode: unexpected },
    '../core/logger.cjs': { logger: { error() {}, warn() {}, info() {} } },
    './official-launcher.cjs': { resolveOfficialLauncherPath },
    './settings.cjs': { getActiveGame: () => activeGame, getResolvedActiveGamePaths: () => ({ gamePath: activeGame?.gamePath }) },
    './endfield/service.cjs': {},
    './pak/index.cjs': { isPakGame: id => ['neverness-to-everness', 'silver-palace'].includes(id), service: id => ({ restore: async () => { restored.push(id); }, launch: unexpected }) },
    '../mods/loaders.cjs': { cancelLaunch: id => { if (id === 'endfield') cancelledEffWatchers++; }, prepareLaunch: unexpected, primaryEnabled: unexpected },
    '../system/windows.cjs': { windowsLauncher: { launch: async (file, cwd, args, options) => { requests.push({ file, cwd, args: Array.from(args), options }); return launchResult; } } }
  };
  const module = { exports: {} };
  vm.runInNewContext(fs.readFileSync(path.resolve(__dirname, '../app/src/main/games/launch.cjs'), 'utf8'), {
    module, require: name => name === 'path' || name === 'fs' ? require(name) : dependencies[name] || new Proxy({}, { get: unexpected })
  });
  module.exports.registerIpc();
  for (const id of ['genshin-impact', 'endfield', 'zzz', 'wuthering-waves', 'honkai-star-rail', 'silver-palace', 'neverness-to-everness']) {
    activeGame = { id, officialLauncherPath: id === 'neverness-to-everness' ? nteLauncher : launcher,
      launchArgs: '--mod-only -dx11', wuwaDx12Enabled: true, genshinPreflightEnabled: true };
    assert.equal((await handler({}, { launchMode: 'OFFICIAL', gameId: id })).success, true);
    const request = requests.at(-1);
    assert.equal(request.file, activeGame.officialLauncherPath);
    assert.equal(request.cwd, path.dirname(request.file));
    assert.deepEqual(request.args, []);
    assert.equal(request.options.requireElevation, false);
  }
  const count = requests.length;
  assert.deepEqual(restored, ['silver-palace', 'neverness-to-everness'], 'an official launch runs without Pak Mods');
  assert.equal(cancelledEffWatchers, 1, 'an official Endfield launch cancels a pending external EFF watcher');
  assert.equal((await handler({}, { launchMode: 'OFFICIAL', gameId: 'endfield' })).success, false, 'reject stale game requests');
  assert.equal(requests.length, count);
  activeGame.officialLauncherPath = launcher;
  assert.equal((await handler({}, { launchMode: 'OFFICIAL' })).success, false, 'NTE must not use another game launcher');
  assert.equal(requests.length, count);
  activeGame = { id: 'endfield', officialLauncherPath: launcher };
  launchResult = { success: false, error: 'Launch rejected by the OS' };
  assert.equal((await handler({}, { launchMode: 'OFFICIAL' })).error, launchResult.error);
  launchResult = { success: true };
  assert.equal((await handler({}, { launchMode: 'OFFICIAL' })).success, true, 'release the launch lock after failure');
});

test('Endfield starts under the newest Games.exe of its official launcher; the Steam build needs none', t => {
  const { root, write } = fixture(t);
  write('Hypergryph Launcher/Launcher.exe');
  write('Hypergryph Launcher/1.9.0/Games.exe');
  const newest = write('Hypergryph Launcher/1.10.0/Games.exe');
  write('Hypergryph Launcher/Cache/readme.txt');
  const game = { id: 'endfield', gamePath: write('Hypergryph Launcher/games/Arknights Endfield/Endfield.exe') };
  assert.equal(resolveEndfieldLaunchParent(game, { roots: [root] }), newest);
  assert.equal(resolveEndfieldLaunchParent({ ...game, gamePath: write('steamapps/common/Endfield/Endfield.exe') }, { roots: [root] }), '');
  assert.equal(resolveEndfieldLaunchParent({ id: 'arknights', gamePath: game.gamePath }, { roots: [root] }), '');
});

test('a client outside its launcher finds the GRYPHLINK folder or the launcher recorded in the registry', t => {
  const { root, write } = fixture(t);
  const game = { id: 'endfield', gamePath: write('Games/EndField Game/Endfield.exe') };
  write('GRYPHLINK/Launcher.exe');
  const global = write('GRYPHLINK/1.2.0/Games.exe');
  assert.equal(resolveEndfieldLaunchParent(game, { roots: [root], installPaths: [] }), global);
  write('Custom/Hypergryph Launcher/Launcher.exe');
  const recorded = write('Custom/Hypergryph Launcher/1.7.4/Games.exe');
  assert.equal(resolveEndfieldLaunchParent(game, { roots: [root], installPaths: [path.join(root, 'Custom/Hypergryph Launcher')] }), recorded,
    'a launcher recorded in the registry comes before a folder search');
});

test('Endfield game detection covers both launchers, their registry records and Steam libraries', t => {
  const { root, write } = fixture(t);
  const candidates = buildEndfieldGamePathCandidates({ installPaths: [path.join(root, 'Elsewhere')], roots: [root], steamPath: path.join(root, 'Steam') });
  for (const file of ['Elsewhere/games/Arknights Endfield/Endfield.exe', 'Hypergryph Launcher/games/Arknights Endfield/Endfield.exe', 'GRYPHLINK/games/EndField Game/Endfield.exe'])
    assert.ok(candidates.includes(path.join(root, file)), file);
  assert.ok(candidates.indexOf(path.join(root, 'Elsewhere/games/Arknights Endfield/Endfield.exe')) < candidates.indexOf(path.join(root, 'Hypergryph Launcher/games/Arknights Endfield/Endfield.exe')));

  const library = path.join(root, 'Library A');
  fs.mkdirSync(path.join(root, 'Steam/steamapps'), { recursive: true });
  fs.writeFileSync(path.join(root, 'Steam/steamapps/libraryfolders.vdf'),
    `"libraryfolders"\n{\n\t"0"\n\t{\n\t\t"path"\t\t"${path.join(root, 'Steam').replace(/\\/g, '\\\\')}"\n\t}\n\t"1"\n\t{\n\t\t"path"\t\t"${library.replace(/\\/g, '\\\\')}"\n\t}\n}\n`);
  fs.mkdirSync(path.join(library, 'steamapps'), { recursive: true });
  fs.writeFileSync(path.join(library, 'steamapps/appmanifest_4732690.acf'), '"AppState"\n{\n\t"appid"\t\t"4732690"\n\t"installdir"\t\t"Arknights Endfield"\n}\n');
  const steamGame = write(path.relative(root, path.join(library, 'steamapps/common/Arknights Endfield/Endfield.exe')));
  assert.deepEqual(buildEndfieldGamePathCandidates({ installPaths: [], roots: [], steamPath: path.join(root, 'Steam') }), [], 'no client data, no candidate');
  fs.mkdirSync(path.join(path.dirname(steamGame), 'Endfield_Data'));
  assert.deepEqual(buildEndfieldGamePathCandidates({ installPaths: [], roots: [], steamPath: path.join(root, 'Steam') }), [steamGame]);
  // A Steam bridge folder holds only a starter copy of the client.
  fs.writeFileSync(path.join(root, 'Steam/steamapps/appmanifest_4732690.acf'), '"AppState"\n{\n\t"installdir"\t\t"Endfield Steam CN Bridge"\n}\n');
  write('Steam/steamapps/common/Endfield Steam CN Bridge/Endfield.exe');
  assert.deepEqual(buildEndfieldGamePathCandidates({ installPaths: [], roots: [], steamPath: path.join(root, 'Steam') }), [steamGame]);
});
