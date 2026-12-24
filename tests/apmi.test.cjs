const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const crypto = require('node:crypto');
const { bundledPackage, setIniValue } = require('../app/src/main/games/importer-launch.cjs');
const { createPromiliaPaths } = require('../app/src/main/games/promilia/paths.cjs');
const { createApmiService, gameArguments } = require('../app/src/main/games/promilia/service.cjs');
const { eligible } = require('../app/src/main/runtime/software-update/receipt.cjs');
const sha = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
const SOURCE = 'https://github.com/myparsleycat/APMI-Package';
const CONFIG = '[Loader]\n; Target process:\ntarget = AzurPromilia.exe\nmodule = d3d11.dll\n\n[Include]\ninclude = Core\\APMI\\main.ini\ninclude_recursive = Mods\n\n[Hunting]\nhunting = 1\n';

function temporary(t) {
  const parent = fs.realpathSync(os.tmpdir()), root = fs.mkdtempSync(path.join(parent, 'qaqr-apmi-'));
  t.after(() => { assert.equal(path.dirname(root), parent); fs.rmSync(root, { recursive: true, force: true }); });
  return root;
}
function write(file, text = '') {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text);
  return file;
}
// What `reg query` prints: keys: { key: { name: value } }.
const registry = keys => Object.entries(keys).map(([key, values]) => `\r\n${key}\r\n${Object.entries(values).map(([name, value]) => `    ${name}    REG_SZ    ${value}\r\n`).join('')}`).join('');

function fixture(t, { region = 'cn', answer = request => ({ request, state: 'loaded', pid: 42, error: 0 }) } = {}) {
  const root = temporary(t), app = path.join(root, 'app'), data = path.join(root, 'data/APMI');
  function pack(name, source, contents) {
    const directory = path.join(app, 'local-components', name);
    for (const [file, text] of Object.entries(contents)) write(path.join(directory, file), text);
    write(path.join(directory, 'component.json'), JSON.stringify({ source, sourceCommit: 'a'.repeat(40), version: '0.5.0', files: Object.fromEntries(Object.entries(contents).map(([file, text]) => [file, sha(text)])) }));
    return bundledPackage(() => [app], name, source);
  }
  const folder = { cn: 'AzurPromilia/AzurPromilia_Game', wegame: 'WeGameApps/rail_apps/AzurPromilia(1)', jp: 'YostarGames/AZUPRO_JP' }[region];
  const gamePath = write(path.join(root, folder, region === 'jp' ? 'AzurPromiliaJP.exe' : 'AzurPromilia.exe'), 'game');
  const launcher = write(path.join(root, 'AzurPromilia/1.0.1.1/launcher.exe'), 'launcher');
  const paths = createPromiliaPaths({ query: () => '', drives: [] });
  const state = { gamePath, modsPath: path.join(data, 'Mods'), running: [], started: [] };
  const service = createApmiService({
    root: data,
    runtimePackage: pack('xxmi-runtime', 'runtime', { 'd3d11.dll': 'runtime 1', 'source.zip': 'source' }),
    corePackage: pack('apmi-core', SOURCE, { 'Core/APMI/main.ini': 'global $version = 0.50\n', 'Core/APMI/API.ini': 'api', 'd3dx.ini': CONFIG, 'licenses/APMI-Package.txt': 'GPL' }),
    loaderPackage: pack('efmr', 'loader', { 'EFMRLoader.exe': 'loader' }),
    resolveGame: () => state,
    describeClient: paths.describeClient, officialLaunchers: paths.officialLaunchers,
    runningPrograms: names => state.running.filter(item => names.includes(item.name)),
    startLoader: async (executable, cwd, args) => {
      state.started.push({ executable, cwd, args });
      const reply = answer(args[args.indexOf('--request') + 1]);
      if (reply.start) return reply.start;
      write(path.join(data, 'loader-status.json'), JSON.stringify(reply));
      return { success: true };
    },
    launchTimeout: 40, pollInterval: 5
  });
  return { root, app, data, state, service, gamePath, launcher, pack, at: name => path.join(data, name), read: name => fs.readFileSync(path.join(data, name), 'utf8') };
}

test('clients are found from the launchers\' registry records and usual folders, and told apart', t => {
  const drive = temporary(t);
  const at = (...parts) => path.join(drive, ...parts);
  const cn = write(at('Own/Azur/AzurPromilia_Game/AzurPromilia.exe')), bilibili = write(at('B/AzurPromilia_Game/AzurPromilia.exe'));
  const jp = write(at('Yo/AZUPRO_JP/AzurPromiliaJP.exe')), jpLauncher = write(at('Yo/AZUPRO_JP_Gamelauncher/AZUPRO_JP_Gamelauncher.exe'));
  const tw = write(at('Program Files/AzurPromilia_TC/AzurPromilia_TC_game/AzurPromilia.exe'));
  const wegame = write(at('WeGameApps/rail_apps/AzurPromilia(2001)/AzurPromilia.exe')), nexon = write(at('Nexon/Azur/AzurPromilia.exe'));
  for (const version of ['1.0.0.9', '1.0.0.30', '1.0.0.30/old']) write(at('Own/Azur', version, 'launcher.exe'));
  const asked = [];
  const paths = createPromiliaPaths({ drives: [drive], query: args => {
    asked.push(args[0]);
    if (/AzurPromilia$/.test(args[0])) return registry({
      'HKEY_CURRENT_USER\\Software\\AzurPromilia\\35_C000': { Exe: 'AzurPromilia.exe', Path: path.dirname(cn), Version: '1.0.0.30' },
      'HKEY_CURRENT_USER\\Software\\AzurPromilia\\35_C001': { Exe: 'AzurPromilia.exe', Path: path.dirname(bilibili) },
      'HKEY_CURRENT_USER\\Software\\AzurPromilia\\Game_35_C000_SC000': { uuid: 'x' }
    });
    return /^HKLM\\SOFTWARE\\Microsoft/.test(args[0]) ? registry({
      'HKEY_LOCAL_MACHINE\\Uninstall\\Other': { DisplayIcon: 'C:\\Other\\launcher.exe' },
      'HKEY_LOCAL_MACHINE\\Uninstall\\{F00}': { DisplayIcon: `"${jpLauncher}",0` }
    }) : '';
  } });
  const candidates = paths.buildGamePathCandidates();
  assert.deepEqual(candidates.slice(0, 2), [cn, bilibili]);
  assert.equal(asked.length, 4, 'one query for the game and one for each list of installed programs');
  assert.deepEqual(candidates.filter(file => fs.existsSync(file)), [cn, bilibili, jp, tw, wegame]);
  const described = file => { const { region, direct } = paths.describeClient(file); return [region, direct]; };
  assert.deepEqual([cn, bilibili, tw, jp, wegame, nexon].map(described), [['cn', true], ['bilibili', true], ['tw', true], ['jp', true], ['wegame', false], ['kr', false]]);
  assert.deepEqual(paths.describeClient(at('nothing/here.exe')), { root: '', executable: '', region: '', direct: false });
  assert.equal(paths.resolveOfficialLauncher(cn), at('Own/Azur/1.0.0.30/launcher.exe'));
  assert.equal(paths.resolveOfficialLauncher(jp), jpLauncher);
  assert.equal(paths.resolveOfficialLauncher(nexon), '');
  // Whichever file the user picks leads to the game.
  assert.equal(paths.resolveGamePath(at('Own/Azur/1.0.0.9/launcher.exe')), cn);
  assert.equal(paths.resolveGamePath(jpLauncher), jp);
});

test('naming the game changes the target of the first [Loader] section and not another byte', () => {
  const text = '\xEF\xBB\xBF; \xC0\xB6\xC9\xAB\r\n[Include]\r\ntarget = no\r\n[ loader ] ; note\r\n;target = old.exe\r\n  Target=\tAzurPromilia.exe  \r\n\r\nlaunch =\r\n[Loader]\ntarget = second.exe';
  assert.equal(setIniValue(text, 'Loader', 'target', 'AzurPromiliaJP.exe'), text.replace('AzurPromilia.exe  \r\n', 'AzurPromiliaJP.exe\r\n'));
  assert.equal(setIniValue(text, 'Loader', 'target', 'azurpromilia.EXE'), text, 'the runtime compares names without case');
  assert.equal(setIniValue('[Loader]\nmodule = d3d11.dll\n[Hunting]\ntarget = x\n', 'Loader', 'target', 'a.exe'), '[Loader]\ntarget = a.exe\nmodule = d3d11.dll\n[Hunting]\ntarget = x\n');
  assert.equal(setIniValue('[Loader]', 'Loader', 'target', 'a.exe'), '[Loader]\r\ntarget = a.exe\r\n');
  assert.equal(setIniValue('[Hunting]\nhunting = 1', 'Loader', 'target', 'a.exe'), '[Hunting]\nhunting = 1\n[Loader]\ntarget = a.exe\n');
});

test('installing and repairing write the packages\' files and leave the user\'s alone', async t => {
  const f = fixture(t, { region: 'jp' });
  assert.deepEqual((await f.service.status()).checks.map(check => check.ok), [true, false, true]);
  const state = await f.service.install();
  assert.equal(state.installed && !state.outdated && state.checks.every(check => check.ok), true);
  assert.deepEqual([state.version, state.core, state.runtime.build], ['0.5.0', { version: '0.5.0', build: 'a'.repeat(12) }, 'a'.repeat(12)]);
  assert.deepEqual(state.paths, { root: f.data, mods: f.at('Mods'), game: f.gamePath });
  assert.equal(f.read('d3dx.ini'), CONFIG.replace('hunting = 1', 'hunting = 0'));
  assert.equal(fs.existsSync(f.at('source.zip')), false, 'of the runtime package only the DLL');
  const edited = '; mine\r\n[Loader]\r\ntarget = AzurPromilia.exe\r\n[Include]\r\ninclude = qaqm\\qaqm_includer.ini\r\n[Hunting]\r\nhunting = 1\r\n';
  write(f.at('d3dx.ini'), edited);
  const kept = { 'Mods/Tia/DISABLED_Dress/mod.ini': 'mod', 'd3dx_user.ini': '$x = 1', 'qaqm/qaqm_includer.ini': 'bridge' };
  for (const [name, text] of Object.entries(kept)) write(f.at(name), text);
  write(f.at('Core/APMI/API.ini'), 'damaged');
  const runtime = fs.statSync(f.at('d3d11.dll'));
  const damaged = await f.service.status();
  assert.deepEqual([damaged.outdated, damaged.core.build, damaged.runtime.build], [true, null, 'a'.repeat(12)]);
  f.state.running = [{ name: 'AzurPromiliaJP.exe', file: '' }];
  await assert.rejects(f.service.install(), /正在运行/);
  assert.equal(f.read('Core/APMI/API.ini'), 'damaged');
  f.state.running = [];
  assert.equal((await f.service.install()).outdated, false);
  assert.equal(f.read('Core/APMI/API.ini'), 'api');
  assert.equal(f.read('d3dx.ini'), edited);
  for (const [name, text] of Object.entries(kept)) assert.equal(f.read(name), text, name);
  assert.equal(fs.statSync(f.at('d3d11.dll')).ino, runtime.ino, 'an intact file is not written again');
  await f.service.prepareLaunch();
  assert.equal(f.read('d3dx.ini'), edited.replace('AzurPromilia.exe', 'AzurPromiliaJP.exe'));
  // A package that fails its own digests is as good as missing, and what is installed stays.
  write(path.join(f.app, 'local-components/apmi-core/Core/APMI/API.ini'), 'tampered');
  await assert.rejects(f.service.install(), /组件包/);
  assert.equal(f.read('Core/APMI/API.ini'), 'api');
});

test('the game gets its two words first, and none that picks another renderer or launcher', async t => {
  assert.deepEqual(gameArguments(['-dx12', '-DX11', '-force-d3d12', '-force-vulkan', '-start=other', '-popupwindow', '-screen-width', '1920', 'dx11']),
    ['-dx11', '-start=azurpromilia_launcher', '-popupwindow', '-screen-width', '1920', 'dx11']);
  const f = fixture(t, { answer: request => ({ request, state: 'loaded', pid: 7, error: 126 }) });
  await f.service.prepareLaunch();
  assert.deepEqual(await f.service.launch({ args: ['-x y'], libraries: ['D:\\tool.dll'] }), { success: true, pid: 7, skipped: 126 });
  const [{ executable, cwd, args }] = f.state.started;
  assert.equal(executable, path.join(f.app, 'local-components/efmr/EFMRLoader.exe'));
  assert.equal(cwd, f.data);
  assert.deepEqual(args, ['--game', f.gamePath, '--dll', f.at('d3d11.dll'), '--request', args[5], '--with', 'D:\\tool.dll',
    '--arg', '-dx11', '--arg', '-start=azurpromilia_launcher', '--arg', '-x y']);
});

test('nothing is written or started while the game or its launcher runs, or for a client that cannot start directly', async t => {
  const refused = async (f, message) => {
    await assert.rejects(f.service.prepareLaunch(), message);
    await assert.rejects(f.service.launch(), message);
    assert.deepEqual([f.state.started, fs.existsSync(f.data)], [[], false]);
  };
  const f = fixture(t);
  f.state.running = [{ name: 'AzurPromilia.exe', file: '' }];
  await refused(f, /正在运行/);
  f.state.running = [{ name: 'launcher.exe', file: f.launcher.toUpperCase() }];
  await refused(f, /官方启动器/);
  f.state.running = [];
  f.state.modsPath = path.join(f.root, 'elsewhere/Mods');
  await refused(f, /Mod 文件夹/);
  f.state.gamePath = '';
  await refused(f, /AzurPromilia\.exe/);
  await refused(fixture(t, { region: 'wegame' }), /WeGame/);
  // Every other launcher.exe is somebody else's.
  const free = fixture(t);
  free.state.running = [{ name: 'launcher.exe', file: 'C:\\Other\\launcher.exe' }, { name: 'launcher.exe', file: '' }];
  await free.service.prepareLaunch();
  assert.equal((await free.service.launch()).pid, 42);
});

test('a loader that fails, lacks rights or never answers fails the launch', async t => {
  for (const [answer, message] of [
    [request => ({ request, state: 'error', pid: 0, error: 740 }), /管理员/],
    [request => ({ request, state: 'error', pid: 3, error: 1114 }), /1114/],
    [() => ({ request: 'other', state: 'loaded', pid: 1, error: 0 }), /timeout/],
    [() => ({ start: { success: false, error: 'cancelled' } }), /cancelled/]
  ]) {
    const f = fixture(t, { answer });
    await f.service.prepareLaunch();
    await assert.rejects(f.service.launch(), message);
  }
});

test('a deployed APMI package counts as a component of the installation', () => {
  assert.equal(eligible('local-components/apmi-core/Core/APMI/main.ini', new Map()), true);
});
