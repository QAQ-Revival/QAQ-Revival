const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const shelves = require('../app/src/main/characters/shelves.cjs');
const { sortLibrary, planOf, STAGING } = require('../app/src/main/characters/shelf-migration.cjs');
const { moveItem } = require('../app/src/main/characters/item-moves.cjs');
const scripts = require('../app/src/main/characters/script-paths.cjs');
const { scopeOf } = require('../app/src/main/persist/relocate.cjs');
const store = require('../app/src/main/mods/store.cjs');

const WAVES = ['今汐', '千咲', 'NPC', 'UI', '武器', '大世界', '滑翔翼', '载具', '功能'];
function library(t, files) {
  const base = path.resolve(__dirname, '../test-results');
  fs.mkdirSync(base, { recursive: true });
  const work = fs.mkdtempSync(path.join(base, 'library-')), override = process.env.QAQR_DATA_DIR;
  process.env.QAQR_DATA_DIR = path.join(work, 'data');
  t.after(() => {
    store.close();
    if (override === undefined) delete process.env.QAQR_DATA_DIR; else process.env.QAQR_DATA_DIR = override;
    // A virus scanner may still look at a file just written.
    fs.rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
  });
  const root = path.join(work, 'data/XXMI/WWMI'), mods = path.join(root, 'Mods');
  for (const file of files) {
    fs.mkdirSync(path.dirname(path.join(mods, file)), { recursive: true });
    if (file.endsWith('/')) fs.mkdirSync(path.join(mods, file), { recursive: true });
    else fs.writeFileSync(path.join(mods, file), file);
  }
  return { root, mods };
}
const tree = (root, directory = '') => fs.readdirSync(path.join(root, directory), { withFileTypes: true }).flatMap(entry => {
  const relative = directory ? directory + '/' + entry.name : entry.name;
  if (!entry.isDirectory()) return [relative];
  const inside = tree(root, relative);
  return inside.length ? inside : [relative + '/'];
}).sort();

test('the folders on disk decide the tabs, their kinds and the items', t => {
  const { mods } = library(t, ['角色/今汐/A/mod.ini', '武器/千古洑流/B/mod.ini', '_场景与载具_/滑翔翼/云海之翼/C/mod.ini', '_场景与载具_/大世界/',
    '_宠物_/猫/橘猫/D/mod.ini', '收藏/今汐/E/mod.ini', '散落/mod.ini', 'DISABLED_loose-root-1/x/mod.ini', '说明.md', '.idea/x']);
  // Without the marker it is a flat library: every folder at the top is an item.
  assert.equal(shelves.rootOf(mods, '武器'), path.join(mods, '武器'));
  assert.equal(shelves.newRoot(mods, '新角色'), path.join(mods, '新角色'));
  assert.ok(shelves.looksSorted(mods));
  assert.deepEqual(shelves.items(mods, true).find(item => item.name === '橘猫').tab, '宠物');
  shelves.writeMarker(mods);
  assert.deepEqual(shelves.tabs(mods).map(({ name, kinds }) => [name, kinds?.map(kind => kind.name) ?? null]),
    [['角色', null], ['武器', null], ['场景与载具', ['大世界', '滑翔翼']], ['宠物', ['猫']], ['收藏', null]]);
  const items = Object.fromEntries(shelves.items(mods).map(({ name, tab, kind }) => [name, [tab, kind]]));
  assert.deepEqual(items, { 今汐: ['角色', null], 千古洑流: ['武器', null], 云海之翼: ['场景与载具', '滑翔翼'], 橘猫: ['宠物', '猫'], '今汐 (收藏)': ['收藏', null] });
  assert.equal(shelves.rootOf(mods, '今汐'), path.join(mods, '角色/今汐'));
  assert.equal(shelves.rootOf(mods, '今汐 (收藏)'), path.join(mods, '收藏/今汐'));
  assert.equal(shelves.rootOf(mods, '没有'), null);
  assert.deepEqual(shelves.strays(mods).map(entry => entry.name), ['散落']);
  // Where something new goes: by its name, or where it was asked for.
  assert.equal(shelves.newRoot(mods, '新角色'), path.join(mods, '角色/新角色'));
  assert.equal(shelves.newRoot(mods, '载具'), path.join(mods, '_场景与载具_/载具/载具'));
  assert.equal(shelves.newRoot(mods, '黑猫', { tab: '宠物', kind: '猫' }), path.join(mods, '_宠物_/猫/黑猫'));
  assert.deepEqual(shelves.identify(mods, path.join(mods, '_宠物_/猫/橘猫/D/mod.ini')), { name: '橘猫', root: path.join(mods, '_宠物_/猫/橘猫'), rest: ['D', 'mod.ini'] });
  assert.equal(shelves.identify(mods, path.join(mods, '..', 'x')), null);
  assert.deepEqual([['角色', '今汐', 'A'], ['_宠物_', '猫', '橘猫', 'D']].map(levels => shelves.modDepth(mods, levels)), [3, 4]);
});

test('an older library is sorted into tabs, and what is kept by path comes along', t => {
  const { root, mods } = library(t, ['今汐/_cover.png', '今汐/A/mod.ini', '今汐/DISABLED_B/mod.ini', '千咲/', '武器/_cover.png', 'NPC/', '功能/desktop.ini',
    'UI/_cover.webp', 'UI/小地图/ui.ini', '滑翔翼/云海/glider.ini', 'ModularFollow/ModularFollow/m.ini', '自建/X/mod.ini', '散落的 Mod/mod.ini', '说明.md', '.mcp.json']);
  const user = '; AUTOMATICALLY GENERATED\r\n$\\mods\\今汐\\a\\mod.ini\\swap = 2\r\n$\\mods\\UI\\小地图\\ui.ini\\on = 1\r\n$\\pack\\hair = 4\r\n$\\mods\\散落的 mod\\mod.ini\\x = 3\r\n';
  fs.writeFileSync(path.join(root, 'd3dx_user.ini'), user);
  const scope = scopeOf('wuthering-waves', mods), owner = store.owner(path.join(mods, '今汐/A'));
  store.set(owner, 'selection', 'one.png');
  store.sql('INSERT INTO states(scope,id,kind,name,ns,defaults,modified,removed) VALUES(?,?,?,?,?,?,?,0)').run(scope, 'local:mods\\今汐\\a\\mod.ini', 'local', '今汐\\a\\mod.ini', 'mods\\今汐\\a\\mod.ini', '{"swap":"0"}', 1);
  store.sql('INSERT INTO bindings VALUES(?,?,?,?)').run(scope, owner, 'local:mods\\今汐\\a\\mod.ini', '今汐/A/mod.ini');
  store.sql('INSERT INTO layers VALUES(?,?,?,?,?)').run(scope, 'shared', 'mods\\今汐\\a\\mod.ini', '{"swap":"2"}', 1);

  const result = sortLibrary(mods, { gameId: 'wuthering-waves', roster: WAVES, isItem: name => name === '今汐' });
  assert.deepEqual([result.sorted, result.removed.sort()], [true, ['NPC', '功能', '武器'].sort()]);
  assert.deepEqual(tree(mods), ['.mcp.json', shelves.MARKER, 'NPC/', '_场景与载具_/大世界/', '_场景与载具_/滑翔翼/滑翔翼/云海/glider.ini', '_场景与载具_/载具/', '公用/ModularFollow/ModularFollow/m.ini',
    '其他/', '功能/', '散落的 Mod/mod.ini', '武器/', '界面/UI/_cover.webp', '界面/UI/小地图/ui.ini', '角色/今汐/A/mod.ini', '角色/今汐/DISABLED_B/mod.ini', '角色/今汐/_cover.png', '角色/千咲/', '角色/自建/X/mod.ini', '说明.md'].sort());
  assert.equal(fs.readFileSync(path.join(root, 'd3dx_user.ini'), 'utf8'),
    user.replace('mods\\今汐', 'mods\\角色\\今汐').replace('mods\\UI', 'mods\\界面\\UI'));
  const moved = store.owner(path.join(mods, '角色/今汐/A'));
  assert.equal(store.get(moved, 'selection'), 'one.png');
  assert.deepEqual({ ...store.sql('SELECT id,name,ns FROM states WHERE scope=?').get(scope) },
    { id: 'local:mods\\角色\\今汐\\a\\mod.ini', name: '角色\\今汐\\a\\mod.ini', ns: 'mods\\角色\\今汐\\a\\mod.ini' });
  assert.deepEqual({ ...store.sql('SELECT owner,id,source FROM bindings WHERE scope=?').get(scope) }, { owner: moved, id: 'local:mods\\角色\\今汐\\a\\mod.ini', source: '角色/今汐/A/mod.ini' });
  assert.equal(store.sql('SELECT ns FROM layers WHERE scope=?').get(scope).ns, 'mods\\角色\\今汐\\a\\mod.ini');
  assert.equal(JSON.parse(fs.readFileSync(path.join(mods, shelves.MARKER), 'utf8')).moved.UI, '界面/UI');
  // A second start has nothing to do, also after the player rearranged it.
  fs.renameSync(path.join(mods, '武器'), path.join(mods, '兵器'));
  assert.deepEqual(sortLibrary(mods, { gameId: 'wuthering-waves', roster: WAVES }), { sorted: false });
  assert.ok(!fs.existsSync(path.join(mods, '武器')));
  // Later moves of one folder take the same things along.
  moveItem('wuthering-waves', mods, path.join(mods, '角色/今汐'), path.join(mods, '兵器/今汐'));
  assert.match(fs.readFileSync(path.join(root, 'd3dx_user.ini'), 'utf8'), /^\$\\mods\\兵器\\今汐\\a\\mod\.ini\\swap = 2\r$/m);
  assert.throws(() => moveItem('wuthering-waves', mods, path.join(mods, '角色/千咲'), path.join(mods, '兵器/今汐')), { code: 'EEXIST' });
});

test('sorting that fails puts everything back, and one that was cut off goes on', t => {
  const files = ['今汐/A/mod.ini', '武器/剑/mod.ini', 'NPC/_cover.png', '大世界/山/mod.ini'];
  const { mods } = library(t, files), before = tree(mods), options = { gameId: 'wuthering-waves', roster: WAVES };
  assert.throws(() => sortLibrary(mods, { ...options, carryAlong: () => { throw Error('locked'); } }), /locked/);
  assert.deepEqual(tree(mods), before);
  // Cut off at every rename in turn; the next start finishes from there.
  const rename = fs.renameSync, sorted = () => tree(mods).filter(file => file !== shelves.MARKER);
  const after = ['NPC/', '_场景与载具_/大世界/大世界/山/mod.ini', '_场景与载具_/滑翔翼/', '_场景与载具_/载具/', '其他/', '功能/', '武器/武器/剑/mod.ini', '界面/', '角色/今汐/A/mod.ini'].sort();
  for (let stop = 1; stop <= 9; stop++) {
    for (const entry of fs.readdirSync(mods)) fs.rmSync(path.join(mods, entry), { recursive: true });
    for (const file of files) { fs.mkdirSync(path.dirname(path.join(mods, file)), { recursive: true }); fs.writeFileSync(path.join(mods, file), file); }
    let count = 0;
    // A cut leaves no time to put things back.
    fs.renameSync = (from, to) => { if (++count >= stop) throw Error('cut off'); return rename(from, to); };
    try { sortLibrary(mods, options); } catch (error) { assert.equal(error.message, 'cut off'); } finally { fs.renameSync = rename; }
    sortLibrary(mods, options);
    assert.deepEqual(sorted(), after, `after ${stop - 1} renames`);
    assert.ok(!fs.existsSync(path.join(mods, STAGING)));
  }
});

test('a process that ends anywhere while sorting leaves nothing undone and nothing done twice', async t => {
  const { spawn } = require('node:child_process');
  // The item is called like its tab, so that its new path begins with its old one.
  const script = 'filename = ..\\..\\..\\Shared\\Lib\\s.dds\r\nrun = CommandList\\Mods\\武器\\剑\\body.ini\\Draw\r\n';
  const user = '$\\mods\\武器\\剑\\body.ini\\on = 1\r\n$\\mods\\shared\\lib\\lib.ini\\on = 2\r\n';
  const sorter = `const fs = require('node:fs'), rename = fs.renameSync, [, mods, stop, when] = process.argv; let count = 0;
    fs.renameSync = (from, to) => { const last = ++count === Number(stop); if (last && when === 'before') process.exit(7); rename(from, to); if (last) process.exit(7); };
    require('./app/src/main/characters/shelf-migration.cjs').sortLibrary(mods, { gameId: 'wuthering-waves', roster: ['武器'] });
    require('./app/src/main/mods/store.cjs').close(); fs.writeSync(1, String(count));`;
  const { root } = library(t, []), base = path.join(root, '../../..');
  function prepare(name) {
    const data = path.join(base, name, 'data'), importer = path.join(data, 'XXMI/WWMI'), mods = path.join(importer, 'Mods');
    for (const [file, text] of [['武器/剑/NPC/mod.ini', script], ['武器/剑/body.ini', '[X]\r\n'], ['Shared/Lib/lib.ini', '[Y]\r\n'], ['NPC/_cover.png', 'x']]) {
      fs.mkdirSync(path.dirname(path.join(mods, file)), { recursive: true });
      fs.writeFileSync(path.join(mods, file), text);
    }
    fs.writeFileSync(path.join(importer, 'd3dx_user.ini'), user);
    process.env.QAQR_DATA_DIR = data;
    const scope = scopeOf('wuthering-waves', mods), owner = store.owner(path.join(mods, '武器/剑'));
    store.set(owner, 'selection', 'one.png');
    store.sql('INSERT INTO states(scope,id,kind,name,ns,defaults,modified,removed) VALUES(?,?,?,?,?,?,?,0)').run(scope, 'local:mods\\武器\\剑\\body.ini', 'local', '武器\\剑\\body.ini', 'mods\\武器\\剑\\body.ini', '{}', 1);
    store.sql('INSERT INTO bindings VALUES(?,?,?,?)').run(scope, owner, 'local:mods\\武器\\剑\\body.ini', '武器/剑/body.ini');
    store.close();
    return { data, importer, mods };
  }
  const run = ({ data, mods }, stop, when) => new Promise(resolve => {
    const child = spawn(process.execPath, ['-e', sorter, mods, String(stop), when], { cwd: path.resolve(__dirname, '..'), env: { ...process.env, ELECTRON_RUN_AS_NODE: '1', QAQR_DATA_DIR: data }, windowsHide: true });
    let output = '';
    child.stdout.on('data', bytes => { output += bytes; });
    child.once('exit', code => resolve({ code, count: Number(output) }));
  });
  function result({ data, importer, mods }) {
    process.env.QAQR_DATA_DIR = data;
    const rows = table => store.sql(`SELECT * FROM ${table}`).all().map(row => JSON.stringify(row)).sort();
    const seen = { tree: tree(mods), script: fs.readFileSync(path.join(mods, '武器/武器/剑/NPC/mod.ini'), 'utf8'), user: fs.readFileSync(path.join(importer, 'd3dx_user.ini'), 'utf8'),
      rows: ['preferences', 'states', 'bindings'].flatMap(rows) };
    store.close();
    return seen;
  }
  const whole = prepare('whole'), { code, count } = await run(whole, 0, 'before'), expected = result(whole);
  assert.equal(code, 0);
  assert.equal(expected.script, 'filename = ..\\..\\..\\..\\公用\\Shared\\Lib\\s.dds\r\nrun = CommandList\\Mods\\武器\\武器\\剑\\body.ini\\Draw\r\n');
  assert.equal(expected.user, '$\\mods\\武器\\武器\\剑\\body.ini\\on = 1\r\n$\\mods\\公用\\shared\\lib\\lib.ini\\on = 2\r\n');
  assert.ok(!expected.rows.some(row => row.includes('library-sorting')));
  const results = [], cuts = Array.from({ length: count }, (_, i) => ['before', 'after'].map(when => ({ stop: i + 1, when }))).flat();
  for (let i = 0; i < cuts.length; i += 6) await Promise.all(cuts.slice(i, i + 6).map(cut => ({ ...cut, at: prepare(`${cut.when}-${cut.stop}`) })).map(async ({ stop, when, at }) => {
    assert.equal((await run(at, stop, when)).code, 7);
    assert.equal((await run(at, 0, when)).code, 0);
    results.push([`${when} rename ${stop} of ${count}`, at]);
  }));
  for (const [name, at] of results) assert.deepEqual(result(at), expected, name);
});

test('every game starts with the same tabs, and only the kinds of scenery it has', () => {
  const { RESOURCE_DIRS } = require('../app/src/main/characters/catalog-source.cjs');
  for (const [game, directory] of Object.entries(RESOURCE_DIRS)) {
    if (game === 'arknights') continue;
    const { defaultCharacters: roster } = require(`../runtime-resources/games/${directory}/character-config.json`);
    const { sorted, tabs, placeOf } = shelves.overview(path.join(__dirname, 'none'), roster, roster);
    assert.deepEqual([sorted, ...tabs.map(tab => tab.name)], [false, '角色', 'NPC', '武器', '场景与载具', '界面', '功能', '其他'], game);
    const kinds = tabs.find(tab => tab.name === '场景与载具').kinds;
    assert.deepEqual(kinds, { 'wuthering-waves': ['大世界', '滑翔翼', '载具'], 'genshin-impact': ['大世界', '滑翔翼'], 'neverness-to-everness': ['大世界', '载具'] }[game] ?? null, game);
    assert.deepEqual(placeOf('大世界'), { tab: '场景与载具', kind: kinds && '大世界' });
    assert.deepEqual(placeOf('UI-chan'), { tab: '角色', kind: null });
  }
  // A folder of a kind the roster does not name still gets its place.
  assert.deepEqual(shelves.arrange(['大世界'], [{ tab: '场景与载具', kind: '载具' }]).folders.slice(3, 5), ['_场景与载具_/大世界', '_场景与载具_/载具']);
});

test('the window shows the tabs of the list and keeps what was filed by hand before', async () => {
  const { ALL, libraryLayout, formerPlaces, nameKey, placeOf } = await import('../app/src/renderer/features/characters/model/libraryCategories.js');
  const rows = [{ name: '今汐', tab: '角色', kind: null }, { name: '云海', tab: '场景与载具', kind: '滑翔翼' }, { name: '橘猫', tab: '宠物', kind: null }];
  const tabs = [{ name: '角色', kinds: null }, { name: '武器', kinds: null }, { name: '场景与载具', kinds: ['大世界', '滑翔翼'] }, { name: '宠物', kinds: null }];
  const view = libraryLayout(rows, { tabs, sorted: true });
  assert.deepEqual(view.tabs, [ALL, '角色', '武器', '场景与载具', '宠物']);
  assert.deepEqual(view.sections.map(([tab, own]) => [tab, own.map(row => row.name)]), [['角色', ['今汐']], ['场景与载具', ['云海']], ['宠物', ['橘猫']]]);
  assert.deepEqual([view.kinds('场景与载具'), view.kinds('武器')], [['场景与载具/大世界', '场景与载具/滑翔翼'], []]);
  assert.deepEqual(view.places, ['角色', '武器', '场景与载具/大世界', '场景与载具/滑翔翼', '宠物']);
  assert.deepEqual(libraryLayout(rows, { tabs, sorted: false }).places, []);
  assert.deepEqual(libraryLayout(rows, null).tabs, [ALL]);
  assert.deepEqual([nameKey('武器'), nameKey(placeOf(rows[1])), nameKey('宠物')], ['characters.categories.weapons', 'characters.kinds.gliders', null]);
  assert.deepEqual(formerPlaces({ 云海: 'world.gliders', 剑: 'weapons', 旧: 'world', 无效: 'constructor', 自动: 'auto' }), [
    { name: '云海', place: { tab: '场景与载具', kind: '滑翔翼' } }, { name: '剑', place: { tab: '武器', kind: null } }, { name: '旧', place: { tab: '场景与载具', kind: null } }]);
});

test('scripts that name others by where they lie are changed along, and declared names stay', t => {
  const { root, mods } = library(t, ['露帕/Lupa/_cover.png', 'Shared/Lib/']);
  const write = (file, lines) => { const target = path.join(mods, file); fs.mkdirSync(path.dirname(target), { recursive: true }); fs.writeFileSync(target, lines.join('\r\n')); return target; };
  write('露帕/Lupa/mod.ini', ['[CommandListDraw]', 'run = CommandList\\NPC\\Draw', 'filename = ..\\Other\\a.dds']);
  write('露帕/Lupa/NPC/mod.ini', ['; from E:\\WWMI\\Mods\\露帕\\x.ini and CommandList\\Mods\\露帕\\Lupa\\mod.ini\\Old', 'run = CommandList\\Mods\\露帕\\Lupa\\mod.ini\\Draw',
    'if $\\mods\\露帕\\lupa\\a.ini\\on == $\\Mods\\Shared\\Lib\\lib.ini\\on', 'filename = E:\\WWMI\\Mods\\露帕\\x.dds', 'filename = ..\\..\\..\\Shared\\Lib\\s.dds', 'filename = ../../../../ShaderFixes/x.hlsl',
    'filename = ..\\a.dds', 'run = CommandList\\Mods\\露帕\\Named\\n.ini\\Draw']);
  write('露帕/Named/n.ini', ['namespace = Mods\\露帕\\Named\\n.ini ; kept', 'filename = res\\a.dds']);
  fs.writeFileSync(path.join(root, 'd3dx_user.ini'), '$\\mods\\露帕\\named\\n.ini\\on = 1\n$\\mods\\露帕\\lupa\\mod.ini\\on = 2\n$\\mods\\露帕2\\x.ini\\on = 3\n');
  assert.deepEqual(scripts.scan(mods), { owned: ['mods\\露帕\\named\\n.ini'], scripts: [path.join('露帕', 'Lupa', 'NPC', 'mod.ini')] });
  const untouched = fs.statSync(path.join(mods, '露帕/Lupa/mod.ini')).mtimeMs;
  sortLibrary(mods, { gameId: 'wuthering-waves', roster: WAVES });
  assert.deepEqual(fs.readFileSync(path.join(mods, '角色/露帕/Lupa/NPC/mod.ini'), 'utf8').split('\r\n'), ['; from E:\\WWMI\\Mods\\露帕\\x.ini and CommandList\\Mods\\露帕\\Lupa\\mod.ini\\Old',
    'run = CommandList\\Mods\\角色\\露帕\\Lupa\\mod.ini\\Draw', 'if $\\mods\\角色\\露帕\\lupa\\a.ini\\on == $\\Mods\\公用\\Shared\\Lib\\lib.ini\\on', 'filename = E:\\WWMI\\Mods\\露帕\\x.dds',
    'filename = ..\\..\\..\\..\\公用\\Shared\\Lib\\s.dds', 'filename = ../../../../../ShaderFixes/x.hlsl', 'filename = ..\\a.dds', 'run = CommandList\\Mods\\露帕\\Named\\n.ini\\Draw']);
  assert.equal(fs.statSync(path.join(mods, '角色/露帕/Lupa/mod.ini')).mtimeMs, untouched);
  assert.equal(fs.readFileSync(path.join(root, 'd3dx_user.ini'), 'utf8'), '$\\mods\\露帕\\named\\n.ini\\on = 1\n$\\mods\\角色\\露帕\\lupa\\mod.ini\\on = 2\n$\\mods\\露帕2\\x.ini\\on = 3\n');
  // A folder with the same depth keeps the way to what is above it.
  moveItem('wuthering-waves', mods, path.join(mods, '角色/露帕'), path.join(mods, '武器/露帕'));
  const after = fs.readFileSync(path.join(mods, '武器/露帕/Lupa/NPC/mod.ini'), 'utf8');
  assert.match(after, /run = CommandList\\Mods\\武器\\露帕\\Lupa\\mod\.ini\\Draw\r\nif \$\\mods\\武器\\露帕\\lupa\\a\.ini\\on == \$\\Mods\\公用\\Shared/);
  assert.match(after, /filename = \.\.\\\.\.\\\.\.\\\.\.\\公用\\Shared\\Lib\\s\.dds\r\nfilename = \.\.\/\.\.\/\.\.\/\.\.\/\.\.\/ShaderFixes/);
});

test('bytes that are no renamed path stay as they are', () => {
  const places = { relocate: scripts.relocator([{ from: 'a', to: '角色/a' }]), owned: [], before: ['a', 'm'], after: ['角色', 'a', 'm'] };
  const content = Buffer.from([0xef, 0xbb, 0xbf, 0x24, 0x5c, 0xff, 0xfe, 0x0a, 0x0d, 0x0a, 0x20]).toString('latin1') + '$\\mods\\ab\\m\\x.ini\\v = 1\n';
  assert.equal(scripts.rewrite(content, places), content);
});

test('Arknights is the one library whose folders do not decide its tabs, and it stays behind the same questions', t => {
  const { libraryOf } = require('../app/src/main/characters/library.cjs');
  const { RESOURCE_DIRS } = require('../app/src/main/characters/catalog-source.cjs');
  const exceptions = Object.keys(RESOURCE_DIRS).filter(game => !libraryOf(game).foldersDecide);
  assert.deepEqual(exceptions, ['arknights']);
  const common = libraryOf('zzz'), own = libraryOf('arknights');
  assert.ok(Object.keys(RESOURCE_DIRS).every(game => game === 'arknights' || libraryOf(game) === common));
  // Whatever every library is asked has an answer in both. Only the common one has tabs to show.
  assert.deepEqual(Object.keys(common).filter(name => !Object.hasOwn(own, name)), ['overview']);
  // The code around the libraries never asks which game it is: what differs is answered here.
  const folder = path.resolve(__dirname, '../app/src/main/characters');
  for (const file of ['directories', 'libraries', 'organization', 'cleanup', 'shelves', 'shelf-migration', 'item-moves']) {
    assert.doesNotMatch(fs.readFileSync(path.join(folder, file + '.cjs'), 'utf8'), /["']arknights["']/, file);
  }
  // Its folders keep their own form: an operator's parts, and categories at the top, with nothing sorted or renamed.
  const { mods } = library(t, ['干员/阿米娅/原皮 · 立绘 · 默认/A版/x.png', '干员/阿米娅/原皮 · 立绘 · 默认/DISABLED_B版/x.png', '剧情图集/图集 40/CG 01/本地导入/x.png']);
  assert.deepEqual(own.mods(own.finder(mods)('阿米娅')).map(mod => [mod.modName, mod.enabled]), [['原皮 · 立绘 · 默认›A版', true], ['原皮 · 立绘 · 默认›B版', false]]);
  assert.equal(own.findMod(own.finder(mods)('剧情图集'), '图集 40›CG 01›本地导入').modPath, path.join(mods, '剧情图集/图集 40/CG 01/本地导入'));
  assert.equal(own.findMod(own.finder(mods)('阿米娅'), '没有›这个'), null);
});
