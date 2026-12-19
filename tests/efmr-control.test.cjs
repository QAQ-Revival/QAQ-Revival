const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const net = require('node:net');
const path = require('node:path');
const crypto = require('node:crypto');
const {
  ControlError, createReplyReader, withPipe, expectOk, createEfmrControl, preferChannel, olderThanPipe, gameProcessId, MAX_REPLY
} = require('../app/src/main/games/endfield/efmr-control.cjs');
const { organizeControls } = require('../app/src/main/games/endfield/efmr-control-list.cjs');

const results = path.resolve(__dirname, '../test-results');
fs.mkdirSync(results, { recursive: true });
const quick = { connect: 1000, reply: 300, reload: 300 };

// A stand-in for the runtime's pipe in this process, so the real server check sees our own process id.
// answer(request, socket) writes the reply, or nothing.
async function fakePipe(t, answer) {
  const name = `\\\\.\\pipe\\qaqr-efmr-test-${crypto.randomUUID()}`;
  const requests = [];
  const sockets = new Set();
  const server = net.createServer(socket => {
    sockets.add(socket);
    socket.on('close', () => sockets.delete(socket));
    socket.on('error', () => {});
    socket.on('data', chunk => {
      const line = chunk.toString('latin1');
      const [, id, ...words] = line.split(' ');
      requests.push(line);
      answer({ line, id, command: words[0], args: words.slice(1) }, socket);
    });
  });
  await new Promise(resolve => server.listen(name, resolve));
  t.after(() => new Promise(resolve => { for (const socket of sockets) socket.destroy(); server.close(resolve); }));
  return { name, requests };
}
const reply = (socket, value) => socket.write(JSON.stringify(value));
const open = (name, work, options = {}) => withPipe({ pid: process.pid, name, timeouts: quick, ...options }, work);

test('the reply reader joins split chunks and refuses trailing bytes, other values and oversized replies', () => {
  const reader = createReplyReader(64);
  assert.equal(reader.push(Buffer.from(' {"a":"}{\\"",')), null);
  assert.equal(reader.push(Buffer.from('"b":[{"c":1}]')), null);
  assert.deepEqual(JSON.parse(reader.push(Buffer.from('}'))), { a: '}{"', b: [{ c: 1 }] });
  assert.equal(JSON.parse(reader.push(Buffer.from('{"next":true}\r\n'))).next, true);
  assert.throws(() => createReplyReader().push(Buffer.from('{"a":1}{')), error => error.code === 'protocol');
  assert.throws(() => createReplyReader().push(Buffer.from('[1]')), error => error.code === 'protocol');
  assert.throws(() => createReplyReader(16).push(Buffer.from(`{"a":"${'x'.repeat(16)}"}`)), error => error.code === 'protocol');
});

test('requests go out in the documented form and replies come back checked, errors included', async t => {
  const pipe = await fakePipe(t, ({ id, command, args }, socket) => {
    if (command === 'status') reply(socket, { protocol: 1, id, ok: true, version: '1.1.0.250 abc', ready: true, generation: 4, hidden: false, unknown: [1] });
    else if (command === 'slider') reply(socket, { protocol: 1, id, ok: false, error: args[3] === '1.5' ? 'range' : 'stale' });
    else reply(socket, { protocol: 1, id, ok: false, error: 'unknown_command' });
  });
  const replies = await open(pipe.name, async request => [await request('status'), await request('slider', 5, 0, 2, 1.5), await request('slider', 4, 0, 2, 0.75)]);
  assert.match(pipe.requests[0], /^efmr\/1 [A-Za-z0-9._-]{1,64} status$/);
  assert.match(pipe.requests[1], / slider 5 0 2 1\.5$/);
  assert.deepEqual(replies.map(item => [item.ok, item.error]), [[true, undefined], [false, 'range'], [false, 'stale']]);
  assert.equal(replies[0].generation, 4);
  assert.throws(() => expectOk(replies[1]), error => error instanceof ControlError && error.code === 'remote' && error.remote === 'range' && error.message.length > 0);
  const failed = expectOk.bind(null, { protocol: 1, id: 'x', ok: false, error: 'reload_failed', reason: 'loading' });
  assert.throws(failed, error => error.remote === 'reload_failed' && error.reason === 'loading');
  // A request that does not fit the protocol never leaves the client.
  await assert.rejects(open(pipe.name, request => request('key', 'two words')), /Invalid EFMR control request/);
});

test('a reply split across writes is read whole, and one past the size limit closes the connection', async t => {
  const pipe = await fakePipe(t, ({ id, command }, socket) => {
    if (command === 'list') {
      const text = JSON.stringify({ protocol: 1, id, ok: true, generation: 1, keys: [], menus: [] });
      socket.write(text.slice(0, 7));
      setTimeout(() => socket.write(text.slice(7, 30)), 20);
      setTimeout(() => socket.write(text.slice(30)), 40);
    } else socket.write(`{"protocol":1,"id":"${id}","ok":true,"pad":"${'x'.repeat(MAX_REPLY)}"}`);
  });
  const list = await open(pipe.name, request => request('list'));
  assert.deepEqual([list.ok, list.generation], [true, 1]);
  await assert.rejects(open(pipe.name, request => request('status')), error => error.code === 'protocol');
});

test('replies with the wrong identifier, no reply in time and a closed pipe are told apart', async t => {
  const pipe = await fakePipe(t, ({ id, command }, socket) => {
    if (command === 'status') reply(socket, { protocol: 1, id: id + 'x', ok: true });
    else if (command === 'list') socket.destroy();
    else if (command === 'mods') reply(socket, { protocol: 2, id, ok: true });
    // reload: never answered
  });
  await assert.rejects(open(pipe.name, request => request('status')), error => error.code === 'protocol');
  await assert.rejects(open(pipe.name, request => request('mods', 'hide')), error => error.code === 'protocol');
  await assert.rejects(open(pipe.name, request => request('reload')), error => error.code === 'timeout');
  await assert.rejects(open(pipe.name, request => request('list')), error => error.code === 'disconnected');
  // An unreadable request is answered without an identifier.
  const blank = await fakePipe(t, (_, socket) => reply(socket, { protocol: 1, id: '', ok: false, error: 'malformed' }));
  assert.equal((await open(blank.name, request => request('status'))).error, 'malformed');
});

test('the pipe must be served by the game process; a missing pipe, a busy one and access denied give their own reasons', async t => {
  const pipe = await fakePipe(t, ({ id }, socket) => reply(socket, { protocol: 1, id, ok: true }));
  await assert.rejects(withPipe({ pid: process.pid + 1, name: pipe.name, timeouts: quick }, request => request('status')), error => error.code === 'foreign');
  assert.equal(pipe.requests.length, 0);
  const missing = `\\\\.\\pipe\\qaqr-efmr-test-${crypto.randomUUID()}`;
  await assert.rejects(open(missing, request => request('status')), error => error.code === 'missing');
  let probes = 0;
  await assert.rejects(open(pipe.name, request => request('status'), { verifyServer: () => (probes++, { error: 231 }), timeouts: { ...quick, connect: 120 } }),
    error => error.code === 'busy');
  assert.ok(probes > 1);
  await assert.rejects(open(pipe.name, request => request('status'), { verifyServer: () => ({ error: 5 }) }), error => error.code === 'notElevated');
});

test('the game control names a missing pipe after the runtime version, and needs a running game', async t => {
  const root = fs.mkdtempSync(path.join(results, 'efmr-control-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const missing = `\\\\.\\pipe\\qaqr-efmr-test-${crypto.randomUUID()}`;
  const control = version => createEfmrControl({ root, gameProcess: () => process.pid, version: () => version, name: missing, timeouts: quick });
  await assert.rejects(control('1.1.0.247').status(), error => error.code === 'tooOld' && error.message.length > 0);
  await assert.rejects(control('1.1.0.248').status(), error => error.code === 'unavailable');
  await assert.rejects(control(null).status(), error => error.code === 'unavailable');
  await assert.rejects(createEfmrControl({ root, gameProcess: () => null }).status(), error => error.code === 'notRunning');
  assert.deepEqual(['1.0.9.999', '1.1.0.247', '1.1.0.248', '1.2.0.1', 'x'].map(olderThanPipe), [true, true, false, false, false]);
  assert.equal(gameProcessId(root), null);
  fs.writeFileSync(path.join(root, 'loader-status.json'), JSON.stringify({ state: 'loaded', pid: process.pid }));
  assert.equal(gameProcessId(root), process.pid);
});

test('toggling and using controls work in one connection and list again afterwards', async t => {
  let hidden = false;
  const pipe = await fakePipe(t, ({ id, command, args }, socket) => {
    if (command === 'status') return reply(socket, { protocol: 1, id, ok: true, ready: true, generation: 7, hidden });
    if (command === 'mods') {
      hidden = args[0] === 'hide';
      return reply(socket, { protocol: 1, id, ok: true, hidden, changed: true });
    }
    if (command === 'list') return reply(socket, { protocol: 1, id, ok: true, generation: 7, keys: [], menus: [] });
    if (command === 'reload') return reply(socket, { protocol: 1, id, ok: false, error: 'reload_failed', reason: 'save', generation: 7 });
    reply(socket, { protocol: 1, id, ok: false, error: 'stale' });
  });
  const control = createEfmrControl({ root: results, gameProcess: () => process.pid, name: pipe.name, timeouts: quick });
  assert.equal((await control.toggleHidden()).hidden, true);
  assert.equal((await control.toggleHidden()).hidden, false);
  await assert.rejects(control.reload(), error => error.remote === 'reload_failed' && error.reason === 'save');
  const used = await control.use(6, { kind: 'button', menu: 0, control: 3, secondary: true });
  assert.deepEqual([used.reply.error, used.list.generation], ['stale', 7]);
  assert.match(pipe.requests.at(-3), / button 6 0 3 secondary$/);
  await control.use(7, { kind: 'key', key: 2, back: true }).catch(() => {});
  assert.match(pipe.requests.find(line => / key /.test(line)), / key 7 2 back$/);
  await assert.rejects(control.use(7, { kind: 'slider', menu: 0, control: 1, value: Infinity }), /slider value/);
  await assert.rejects(control.use(-1, { kind: 'key', key: 0 }), /target/);
});

test('sessions of this process take turns, and reloads still waiting for theirs are one reload', async t => {
  let arrived, release, reloads = 0;
  const sent = new Promise(resolve => { arrived = resolve; });
  const held = new Promise(resolve => { release = resolve; });
  const pipe = await fakePipe(t, async ({ id, command }, socket) => {
    if (command === 'reload' && ++reloads === 1) {
      arrived();
      await held;
    }
    reply(socket, { protocol: 1, id, ok: true, hidden: false, scripts: reloads });
  });
  const control = () => createEfmrControl({ root: results, gameProcess: () => process.pid, name: pipe.name, timeouts: quick });
  const first = control().reload();
  assert.equal(control().reload(), first);
  await sent;
  // The first reload is with the game now, so what follows waits behind it: a status, then one reload for both asks.
  const status = control().status();
  const second = control().reload();
  assert.notEqual(second, first);
  assert.equal(control().reload(), second);
  release();
  assert.equal((await first).scripts, 1);
  assert.equal((await status).hidden, false);
  assert.equal((await second).scripts, 2);
  assert.deepEqual(pipe.requests.map(line => line.split(' ')[2]), ['reload', 'status', 'reload']);
});

test('the channel is used first and keys only when the pipe cannot be reached', async () => {
  const keys = reason => ({ route: 'keys', reason: reason.code });
  assert.deepEqual(await preferChannel(async () => ({ route: 'channel' }), keys), { route: 'channel' });
  for (const code of ['notRunning', 'tooOld', 'unavailable', 'notElevated', 'foreign']) {
    assert.deepEqual(await preferChannel(async () => { throw new ControlError(code); }, keys), { route: 'keys', reason: code });
  }
  // Once a request may have reached the game, its outcome is reported instead of pressing keys as well.
  for (const error of [new ControlError('busy'), new ControlError('timeout'), new ControlError('disconnected'), new ControlError('remote', { remote: 'not_ready' }), Error('bug')]) {
    await assert.rejects(preferChannel(async () => { throw error; }, keys), error);
  }
});

test('the control list keeps what a player can recognise and use, grouped by Mod', () => {
  const action = (writes, extra = {}) => ({ writes, page: null, close: false, run: false, ...extra });
  const list = {
    generation: 9,
    keys: [
      { index: 0, scope: 'mods\\perlica\\coat\\coat.ini', section: 'keycoat', type: 'cycle', keys: ['f8'], back: ['f6'], steps: 3, current: 1, on: true, variables: [] },
      { index: 1, scope: 'mods\\perlica\\coat\\coat.ini', section: 'keyhold', type: 'hold', keys: ['f9'], back: [], steps: 1, current: null, on: false, variables: [] },
      { index: 2, scope: 'mods\\perlica\\coat\\coat.ini', section: 'keyhidden', type: 'toggle', keys: [], back: [], steps: 2, current: null, on: false, variables: [] },
      { index: 3, scope: 'core\\efmi\\library.ini', section: 'keylib', type: 'toggle', keys: ['f5'], back: [], steps: 2, current: null, on: false, variables: [] },
      { index: 4, scope: 'mods\\perlica\\hair\\sub\\hair.ini', section: 'keyhair', type: 'toggle', keys: ['ctrl f8'], back: [], steps: 2, current: 1, on: true, variables: [] }
    ],
    menus: [{
      index: 0, scope: 'panel', section: 'nativemenuwardrobe', active: true, open: false, page: 1,
      controls: [
        { id: 1, kind: 'button', page: 1, image: 'resource\\panel\\outfit', enabled: true, primary: action([{ variable: '$\\panel\\outfit', kind: 'set', operand: 2, value: 2 }]), secondary: null },
        { id: 2, kind: 'button', page: 1, image: null, enabled: true, primary: action([{ variable: '$\\panel\\tint', kind: 'set', operand: 0, value: 1 }]), secondary: action([], { run: true }) },
        { id: 3, kind: 'button', page: 1, image: 'resource\\panel\\next', enabled: true, primary: action([], { page: 2 }), secondary: null },
        { id: 4, kind: 'button', page: 1, image: null, enabled: true, primary: action([], { run: true }), secondary: null },
        { id: 5, kind: 'slider', page: null, image: null, enabled: false, variable: '$\\panel\\tint', value: 0.5, min: 0, max: 1 },
        { id: 6, kind: 'pad', page: 1, image: null, enabled: true }
      ]
    }, {
      index: 1, scope: 'mods\\perlica\\coat\\menu.ini', section: 'nativemenuextra', active: false, open: false, page: 1,
      controls: [{ id: 1, kind: 'button', page: null, image: 'resourcebig', enabled: true, primary: action([{ variable: '$\\x\\big', kind: 'cycle', operand: 3, value: 0 }]), secondary: null }]
    }]
  };
  const shown = organizeControls(list, { title: group => group.path ? group.path.join(' / ') : group.id });
  assert.equal(shown.generation, 9);
  assert.deepEqual(shown.groups.map(group => [group.title, group.items.map(item => item.label)]), [
    ['perlica / coat', ['coat', 'big']],
    ['perlica / hair', ['hair']],
    ['panel', ['outfit', 'tint', 'tint']]
  ]);
  const [coat, big] = shown.groups[0].items;
  assert.deepEqual([coat.kind, coat.back, coat.current, coat.chords], ['key', true, 1, ['f8']]);
  assert.deepEqual([big.kind, big.enabled, big.menuName], ['button', false, 'extra']);
  const [outfit, tint, slider] = shown.groups[2].items;
  assert.deepEqual([outfit.selected, outfit.enabled, outfit.secondary], [true, true, false]);
  assert.deepEqual([tint.selected, tint.detail, tint.secondary], [false, '= 0', true]);
  assert.deepEqual([slider.kind, slider.enabled, slider.min, slider.max], ['slider', false, 0, 1]);
  // Hidden Mods take no input, so everything is greyed out.
  assert.ok(organizeControls(list, { hidden: true }).groups.every(group => group.items.every(item => !item.enabled)));
  assert.deepEqual(organizeControls({}).groups, []);
});

test('EFMR hotkeys is independent of the overlay list, including when an older runtime cannot fit list', async t => {
  const { efmrHotkeys } = require('../app/src/main/games/endfield/efmr-keys.cjs');
  const root = fs.mkdtempSync(path.join(results, 'efmr-hotkeys-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  let old = false;
  const pipe = await fakePipe(t, ({ id, command }, socket) => {
    const header = { protocol: 1, id, ok: true };
    if (command === 'hotkeys' && !old) return reply(socket, { ...header, generation: 9, hidden: false, menu: true, menuOnly: false,
      outline: false, keys: [], files: ['Mods\\A\\B\\menu.efvk'], menus: [{ index: 0, file: 0, section: 'nativemenutest',
        active: true, open: false, page: 1, bindings: [{ event: 'toggle', chords: ['f8'], enabled: true }] }], shortcuts: [] });
    if (command === 'status') return reply(socket, { ...header, generation: 9, hidden: false });
    return reply(socket, { ...header, ok: false, error: command === 'list' ? 'too_large' : 'unknown_command' });
  });
  const control = createEfmrControl({ root, gameProcess: () => process.pid, name: pipe.name, timeouts: quick });
  const game = await efmrHotkeys(root, '1.1.0.258', { control });
  assert.deepEqual([game.source, game.generation, game.rows[0].file], ['game', 9, 'Mods\\A\\B\\menu.efvk']);
  assert.deepEqual(pipe.requests.map(line => line.split(' ')[2]), ['hotkeys']);
  old = true;
  const legacy = await efmrHotkeys(root, '1.1.0.257', { control });
  assert.deepEqual([legacy.source, legacy.generation, legacy.tooLarge], ['disk', null, true]);
  assert.deepEqual(pipe.requests.slice(1).map(line => line.split(' ')[2]), ['hotkeys', 'status', 'list']);
});

test('loaded scripts follow the opaque cursor in one connection and preserve the first spelling of each path', async t => {
  const first = Array.from({ length: 512 }, (_, i) => 'Mods\\佩丽卡\\Coat\\' + i + '.ini');
  const pages = new Map([
    ['0', { files: first, next: 512 }],
    ['512', { files: ['mods/佩丽卡/coat/10.ini', 'Mods\\佩丽卡\\Coat\\menu.efvk'], next: 719 }],
    ['719', { files: ['Mods\\佩丽卡\\Coat\\pieces\\keys.efpart', 'Core\\EFMI\\main.vkini'], next: null }]
  ]);
  const sockets = new Set();
  const pipe = await fakePipe(t, ({ id, args }, socket) => {
    sockets.add(socket);
    reply(socket, { protocol: 1, id, ok: true, generation: 42, ...pages.get(args[1]) });
  });
  const control = createEfmrControl({ root: results, gameProcess: () => process.pid, name: pipe.name, timeouts: quick });
  for (const value of [undefined, -1, 1.5, 2 ** 32, '42', '42 0']) await assert.rejects(control.files(value), /target/);
  const result = await control.files(42);
  assert.deepEqual(pipe.requests.map(line => line.split(' ').slice(2)), [['files', '42', '0'], ['files', '42', '512'], ['files', '42', '719']]);
  assert.equal(sockets.size, 1);
  assert.deepEqual(result, { generation: 42, files: [...first, 'Mods\\佩丽卡\\Coat\\menu.efvk', ...pages.get('719').files] });
});

test('loaded scripts discard partial pages on reload, protocol errors or old runtimes, and accept a complete empty list', async t => {
  const { createEfmrService } = require('../app/src/main/games/endfield/efmr.cjs');
  let last;
  const pipe = await fakePipe(t, ({ id, args }, socket) => {
    const page = args[1] === '0' ? { files: ['Mods\\before.ini'], next: 7 } : last;
    reply(socket, { protocol: 1, id, ok: true, generation: 4, files: [], next: null, ...page });
  });
  const control = createEfmrControl({ root: results, gameProcess: () => process.pid, name: pipe.name, timeouts: quick });
  t.mock.method(require('../app/src/main/games/endfield/efmr-control.cjs'), 'createEfmrControl', () => control);
  const service = createEfmrService({ root: results });
  for (const invalid of [{ next: 7 }, { next: 1 }, { next: '8' }, { files: [42] }, { files: ['..\\outside.ini'] }]) {
    last = invalid;
    await assert.rejects(service.loadedScripts(4), error => error.code === 'protocol');
  }
  for (const stale of [{ generation: 5 }, { ok: false, error: 'stale' }]) {
    last = stale;
    await assert.rejects(service.loadedScripts(4), /刷新按键页/);
  }
  last = { ok: false, error: 'unknown_command' };
  await assert.rejects(service.loadedScripts(4), /更新 EFMR/);
  last = { ok: false, error: 'timeout' };
  await assert.rejects(service.loadedScripts(4), error => error.remote === 'timeout');
  const empty = await fakePipe(t, ({ id }, socket) => reply(socket, { protocol: 1, id, ok: true, generation: 0, files: [], next: null }));
  const next = createEfmrControl({ root: results, gameProcess: () => process.pid, name: empty.name, timeouts: quick });
  assert.deepEqual(await next.files(0), { generation: 0, files: [] });
  await assert.rejects(createEfmrControl({ root: results, gameProcess: () => null }).files(4), error => error.code === 'notRunning');
});

test('the overlay keeps original partial-list targets and uses the post-action list exactly once', async () => {
  const { listControls, useControl } = require('../app/src/main/overlay/mod-controls.cjs');
  const partial = generation => ({
    status: { hidden: false }, list: {
      generation, truncated: true, totalKeys: 0, totalMenus: 26, totalControls: 12452, keys: [],
      menus: [{ index: 21, scope: 'wardrobe', section: 'nativemenudress', active: true, controls: [
        { id: 780, kind: 'button', image: 'resourcecoat', enabled: true, primary: { writes: [], run: true } }
      ] }]
    }
  });
  let efmrLists = 0, effLists = 0;
  const active = [
    { id: 'efmr', control: { root: results, spec: require('../app/src/main/games/endfield/efmr-control.cjs').spec,
      list: async () => (++efmrLists, partial(9)),
      use: async (generation, action) => {
        assert.deepEqual([generation, action.menu, action.control], [9, 21, 780]);
        return { reply: { ok: false, error: 'stale' }, ...partial(10) };
      } } },
    { id: 'eff', control: { root: results, list: async () => (++effLists, { status: {}, list: { mods: [] } }) } }
  ];
  const { controls } = await listControls(active);
  assert.match(controls.notes[0], /EFMR.*部分控件/);
  const used = await useControl(controls.groups[0].items[0].target, active);
  assert.equal(used.success, false);
  assert.equal(used.controls.groups[0].items[0].target.generation, 10);
  assert.deepEqual(used.controls.notes, controls.notes);
  assert.deepEqual([efmrLists, effLists], [1, 2]);
  const empty = partial(11);
  empty.list.menus = [];
  const unavailable = [{ id: 'efmr', control: { root: results, list: async () => empty, use: async () => ({ reply: { ok: true }, ...empty }) } }];
  assert.equal((await listControls(unavailable)).code, 'incomplete');
  const changed = await useControl(controls.groups[0].items[0].target, unavailable);
  assert.equal(changed.applied, true);
  assert.match(changed.error, /已应用.*EFMR.*没有可显示/);
});
