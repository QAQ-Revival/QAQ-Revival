'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const files = require('../app/src/main/games/pak/files.cjs');
const { createPakDeployment } = require('../app/src/main/games/pak/deployment.cjs');
const { createSession } = require('../app/src/main/games/pak/session.cjs');
const { createPakService } = require('../app/src/main/games/pak/service.cjs');
const aurora = require('../app/src/main/games/pak/aurora.cjs');
const { fileHash } = require('../app/src/main/games/pak/hash.cjs');
const neverness = require('../app/src/main/games/neverness/paths.cjs');
const silverPalace = require('../app/src/main/games/silver-palace/paths.cjs');
const { migratePakMods, legacyFolders } = require('../app/src/main/games/neverness/migration.cjs');

function workspace(t) {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'qaqr-pak-')));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const write = (name, content = name) => {
    const file = path.join(root, name);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, content);
    return file;
  };
  return { root, write, at: name => path.join(root, name), list: name => fs.existsSync(path.join(root, name)) ? fs.readdirSync(path.join(root, name), { recursive: true }).map(item => item.replaceAll('\\', '/')).sort() : null };
}
// A table with the given asset ids, after a container header entry of the kind every table has.
function toc(ids) {
  const header = Buffer.alloc(144);
  header.write('-==--==--==--==-', 'latin1');
  header[16] = 7;
  header.writeUInt32LE(144, 20);
  header.writeUInt32LE(ids.length + 1, 24);
  const entry = (id, type) => { const bytes = Buffer.alloc(12); bytes.writeBigUInt64LE(BigInt(id)); bytes[11] = type; return bytes; };
  return Buffer.concat([header, entry(99, 6), ...ids.map(id => entry(id, 1))]);
}

test('packages are grouped with their companions, and a lone .pak is complete', t => {
  const { write, at } = workspace(t);
  write('mod/Paks/A_P.pak'); write('mod/Paks/A_P.utoc', toc([1, 2])); write('mod/Paks/A_P.ucas');
  write('mod/B_P.pak.disabled'); write('mod/C_P.pak'); write('mod/C_P.utoc', toc([3])); write('mod/readme.txt');
  assert.deepEqual(files.packages(at('mod')).map(item => [item.name, item.complete]).sort(), [['A_P', true], ['B_P', true], ['C_P', false]]);
  assert.equal(files.assets(at('mod')).length, 2);
  write('text/only.txt');
  assert.equal(files.hasPackages(at('text')), false);
});

test('Mods go into one folder of the game for a run and leave nothing behind', async t => {
  const { write, at, list } = workspace(t);
  write('game/Paks/base.pak'); write('game/Paks/MOD/mine.pak');
  const plugin = write('loader/bypass.asi', 'plugin');
  write('lib/Mint/Dress/x_P.pak', 'one'); write('lib/Mint/Dress/sub/y_P.pak.disabled', 'two'); write('lib/Mint/Dress/preview.png');
  write('lib/Mint/Broken/z_P.pak'); write('lib/Mint/Broken/z_P.ucas');
  const deployment = createPakDeployment({ stateRoot: at('state'), folder: ['MOD', 'QAQR'] });
  const extra = { source: plugin, file: at('game/Win64/plugins/bypass.asi'), sha256: fileHash(plugin) };
  const mods = ['Dress', 'Broken'].map(name => ({ character: 'Mint', name, path: at('lib/Mint/' + name) }));
  const result = await deployment.deploy({ paks: at('game/Paks'), mods, extras: [extra] });
  assert.deepEqual(list('game/Paks/MOD/QAQR'), ['Mint - Dress', 'Mint - Dress/sub', 'Mint - Dress/sub/y_P.pak', 'Mint - Dress/x_P.pak']);
  assert.deepEqual([result.files, result.skipped.map(item => item.name)], [2, ['Broken']]);
  assert.ok(fs.existsSync(extra.file));
  // A new instance is what a restarted manager has: only the record tells it what to take out.
  await createPakDeployment({ stateRoot: at('state'), folder: ['MOD', 'QAQR'] }).clear();
  assert.deepEqual(list('game'), ['Paks', 'Paks/MOD', 'Paks/MOD/mine.pak', 'Paks/base.pak', 'Win64']);
  assert.equal(fs.readFileSync(at('lib/Mint/Dress/x_P.pak'), 'utf8'), 'one');
});

test('a plugin that is not the one QAQR put there is neither replaced nor removed', async t => {
  const { write, at } = workspace(t);
  const plugin = write('loader/bypass.asi', 'ours'), theirs = write('game/Win64/plugins/bypass.asi', 'theirs');
  fs.mkdirSync(at('game/Paks'), { recursive: true });
  const deployment = createPakDeployment({ stateRoot: at('state'), folder: ['MOD', 'QAQR'] });
  await deployment.deploy({ paks: at('game/Paks'), mods: [], extras: [{ source: plugin, file: theirs, sha256: fileHash(plugin) }] });
  await deployment.clear();
  assert.equal(fs.readFileSync(theirs, 'utf8'), 'theirs');
});

test('a record naming another folder never has it deleted', async t => {
  const { write, at } = workspace(t);
  write('elsewhere/keep.pak');
  write('state/deployment.json', JSON.stringify({ target: at('elsewhere'), files: 1, extras: [] }));
  await createPakDeployment({ stateRoot: at('state'), folder: ['MOD', 'QAQR'] }).clear();
  assert.ok(fs.existsSync(at('elsewhere/keep.pak')));
});

test('a run ends once the game is gone, not while it restarts or its launcher is still open', async () => {
  let clock = 0, names = new Set(), poll, finished = 0;
  const session = createSession({
    processes: async () => { if (!names) throw Error('no list'); return names; },
    gameProcess: 'Game.exe', launcherProcesses: ['Launcher.exe'], loaderProcess: () => 'Loader.exe',
    finish: async () => { finished += 1; }, now: () => clock, schedule: action => { poll = action; return {}; }, cancel: () => { poll = null; }
  });
  const step = async (seconds, running) => { names = running && new Set(running); clock += seconds * 1000; await poll(); };
  session.follow();
  await step(300, ['launcher.exe']); await step(3, []);
  assert.equal(finished, 0);
  await step(3, ['game.exe']);
  assert.equal(session.running(), true);
  await step(20, []); await step(5, ['game.exe']); await step(20, []); await step(600, null); await step(20, []);
  assert.equal(finished, 0);
  await step(15, []);
  assert.deepEqual([finished, session.active()], [1, false]);
});

function serviceFor(t, { running = new Set(), start = async () => ({ success: true }), loader: extra = {}, sleep } = {}) {
  const space = workspace(t);
  const { write, at } = space;
  write('game/Paks/base.pak');
  const loader = write('loader/Loader.exe');
  write('lib/甲/开着/a_P.pak'); write('lib/甲/DISABLED_关着/b_P.pak'); write('lib/隐藏/c/c_P.pak');
  const game = { gamePath: at('game/Start.exe') };
  const service = createPakService({
    profile: {
      gameId: 'neverness-to-everness', engine: 'bundled', folder: ['MOD', 'QAQR'], process: 'Game.exe', launcherProcesses: ['Launcher.exe'],
      describe: () => ({ found: true, root: at('game'), region: 'cn', version: '1', paks: at('game/Paks') }),
      loader: { defaultName: 'Loader.exe', find: () => loader, prepare: ({ file }) => ({ file, args: ['x'], extras: [] }), ...extra }
    },
    stateRoot: at('state'), modsRoot: () => at('lib'), game: () => game, saveGame: updates => Object.assign(game, updates),
    processes: async names => new Set(names.map(name => name.toLowerCase()).filter(name => running.has(name))), startLoader: start, ...(sleep ? { sleep } : {}), isHidden: name => name === '隐藏',
    sessionOptions: { schedule: () => ({}), cancel: () => {} }
  });
  return { ...space, service, game };
}

test('a launch puts in the enabled Mods of visible characters only', async t => {
  const calls = [];
  const { service, list } = serviceFor(t, { start: async (...args) => { calls.push(args); return { success: true }; } });
  assert.equal((await service.launch()).success, true);
  assert.deepEqual(list('game/Paks/MOD/QAQR'), ['甲 - 开着', '甲 - 开着/a_P.pak']);
  assert.deepEqual(calls[0][2], ['x']);
  const status = await service.status();
  assert.deepEqual([status.mods.total, status.mods.enabled, status.session.deployed], [3, 2, 1]);
  assert.equal((await service.restore()).session.deployed, 0);
  assert.equal(list('game/Paks/MOD'), null);
});

test('a silent loader that ends without the official launcher is reported and leaves nothing in the game', async t => {
  const running = new Set(['loader.exe']);
  const { service, list } = serviceFor(t, { running, loader: { silent: true }, sleep: async () => running.clear() });
  await assert.rejects(service.launch(), /Loader\.exe/);
  assert.equal(list('game/Paks/MOD'), null);
  running.add('launcher.exe');
  assert.equal((await service.launch()).success, true);
});

test('Aurora is given the game without losing any other setting', t => {
  const { write, at } = workspace(t);
  const file = write('Aurora/UserData/config.json', JSON.stringify({ theme: 'light', selected_game: 'nte', games: { nte: { game_path: 'N' }, sp: { engine_method: 2 } } }));
  aurora.selectGame('sp', 'D:/SP', at('.'));
  assert.deepEqual(JSON.parse(fs.readFileSync(file)), { theme: 'light', selected_game: 'sp', games: { nte: { game_path: 'N' }, sp: { engine_method: 2, game_path: 'D:/SP' } } });
  aurora.selectGame('sp', 'D:/SP', at('new'));
  assert.equal(JSON.parse(fs.readFileSync(at('new/Aurora/UserData/config.json'))).selected_game, 'sp');
  fs.writeFileSync(file, '{broken');
  assert.throws(() => aurora.selectGame('sp', 'D:/SP', at('.')));
  assert.equal(fs.readFileSync(file, 'utf8'), '{broken');
});

test('a loader that does not start leaves the game as it was', async t => {
  const { service, list } = serviceFor(t, { start: async () => ({ success: false, error: 'denied' }) });
  await assert.rejects(service.launch(), /denied/);
  assert.deepEqual(list('game/Paks'), ['base.pak']);
});

test('nothing is touched while the game runs, and an interrupted run is taken up again', async t => {
  const running = new Set();
  const { service, list } = serviceFor(t, { running });
  await service.launch();
  running.add('game.exe');
  await assert.rejects(service.launch());
  await assert.rejects(service.restore());
  service.stop();
  await service.recover();
  assert.ok(list('game/Paks/MOD/QAQR'));
  running.clear();
  service.stop();
  await service.recover();
  assert.equal(list('game/Paks/MOD'), null);
});

test('Neverness to Everness: every region, texture pack and picked file leads to the same installation', t => {
  const { write, at } = workspace(t);
  const launcher = write('NTE/NTEGlobalLauncher.exe');
  const old = write('NTE/Client/WindowsNoEditor/HT/Binaries/Win64/HTGame.exe');
  const exe = write('NTE/fhd/Client/WindowsNoEditor/HT/Binaries/Win64/HTGame.exe');
  write('NTE/NTEGlobal/UserData/Patcher/PatcherSDK/config.xml', '<a><ResVersion>1.6.6</ResVersion></a>');
  fs.utimesSync(old, 1000, 1000);
  for (const file of [launcher, exe, at('NTE')]) assert.equal(neverness.resolveGamePath(file), launcher);
  const found = neverness.describe(launcher);
  assert.deepEqual([found.region, found.version, found.win64], ['global', '1.6.6', path.dirname(exe)]);
  // The Chinese launcher may sit in a folder of its own.
  const nested = write('CN/NTELauncher/NTELauncher.exe');
  write('CN/Client/WindowsNoEditor/HT/Content/Paks/a.pak');
  assert.equal(neverness.describe(nested).root, at('CN'));
  assert.equal(neverness.resolveGamePath(at('missing/HTGame.exe')), '');
});

test('Silver Palace: the launcher, the client and the folder all name the game', t => {
  const { write, at } = workspace(t);
  const launcher = write('SilverPalaceLauncherCN/Launcher.exe'), game = write('SilverPalaceLauncherCN/Silver Palace/SilverPalaceClient.exe');
  const client = write('SilverPalaceLauncherCN/Silver Palace/SilverPalace/Binaries/Win64/SilverPalaceClient-Win64-Shipping.exe');
  write('SilverPalaceLauncherCN/Silver Palace/SilverPalace/Content/Paks/version.txt', 'version: 1.0.0.0');
  write('SilverPalaceLauncherCN/Silver Palace/SilverPalace/Saved/Env/LaunchEnv.ini', '[Env]\nLaunchRegion=cn_release');
  for (const file of [launcher, client, game]) assert.equal(silverPalace.resolveGamePath(file), game);
  assert.deepEqual([silverPalace.describe(game).region, silverPalace.describe(game).version], ['cn', '1.0.0.0']);
  assert.ok(silverPalace.buildGamePathCandidates(name => name === 'SilverPalaceLauncherCN' ? at(name) : '').includes(game));
});

test('Pak Mods of earlier versions move out of the game with their state, and foreign files stay', async t => {
  const { write, at, list } = workspace(t);
  write('game/Paks/MOD/薄荷/裙子/a_P.pak'); write('game/Paks/MOD/薄荷/DISABLED_旧/b_P.pak'); write('game/Paks/MOD/手动/own_P.pak'); write('game/Paks/MOD/黑鸟/旧名/d_P.pak');
  write('data/NEMI/Disabled-Pak-Mods/薄荷/裙子/c_P.pak'); fs.mkdirSync(at('game/Paks/MOD/空'), { recursive: true });
  const sources = legacyFolders({ gamePath: at('game/NTELauncher.exe') }, { found: true, paks: at('game/Paks') }, at('data/NEMI'));
  const moves = [];
  assert.equal(await migratePakMods({ sources, target: at('data/NTE/Mods'), characterName: name => name === '黑鸟' ? '黑羽' : name, moved: (from, to) => moves.push(path.basename(to)) }), 4);
  assert.deepEqual(list('data/NTE/Mods').filter(name => name.endsWith('.pak')), ['薄荷/DISABLED_旧/b_P.pak', '薄荷/DISABLED_裙子 (2)/c_P.pak', '薄荷/裙子/a_P.pak', '黑羽/旧名/d_P.pak'].sort());
  assert.deepEqual(list('game/Paks/MOD'), ['手动', '手动/own_P.pak']);
  assert.equal(moves.length, 4);
});
