const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const net = require('node:net');
const path = require('node:path');
const crypto = require('node:crypto');
const { createEffControl, spec } = require('../app/src/main/games/endfield/eff-control.cjs');
const { organizeEffControls } = require('../app/src/main/games/endfield/eff-control-list.cjs');
const { effTitle } = require('../app/src/main/overlay/mod-controls.cjs');

const results = path.resolve(__dirname, '../test-results');
fs.mkdirSync(results, { recursive: true });
const quick = { connect: 1000, reply: 150, reload: 600 };

// A stand-in for EFF's pipe in this process, so the real server check sees our own process id.
async function fakePipe(t, answer) {
  const name = `\\\\.\\pipe\\qaqr-eff-test-${crypto.randomUUID()}`;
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
      answer({ id, command: words[0], args: words.slice(1) }, socket);
    });
  });
  await new Promise(resolve => server.listen(name, resolve));
  t.after(() => new Promise(resolve => { for (const socket of sockets) socket.destroy(); server.close(resolve); }));
  return { name, requests };
}
const reply = (socket, value) => socket.write(JSON.stringify(value));
const control = (name, extra = {}) => createEffControl({ root: path.join(results, `eff-${crypto.randomUUID()}`), gameProcess: () => process.pid, name, timeouts: quick, ...extra });

test('EFF requests carry its prefix, hiding waits as long as a reload, and a refused reload says why', async t => {
  let hidden = false;
  const pipe = await fakePipe(t, ({ id, command, args }, socket) => {
    if (command === 'status') return reply(socket, { protocol: 1, id, ok: true, ready: true, generation: 3, hidden, menuOnly: false, reloading: false, mods: 2, failures: 0 });
    // Hiding is a reload in EFF: it answers later than an ordinary request may take.
    if (command === 'mods') return setTimeout(() => { hidden = args[0] === 'hide'; reply(socket, { protocol: 1, id, ok: true, hidden, changed: true, generation: 4 }); }, 300);
    if (command === 'list') return reply(socket, { protocol: 1, id, ok: true, generation: 4, mods: [] });
    if (command === 'reload') return reply(socket, { protocol: 1, id, ok: false, error: 'reload_failed', reason: 'prepare', message: 'eff.ini: 3: Unknown setting: x', generation: 3 });
    reply(socket, { protocol: 1, id, ok: false, error: 'stale' });
  });
  const eff = control(pipe.name);
  assert.equal((await eff.status()).mods, 2);
  assert.match(pipe.requests[0], /^eff\/1 [A-Za-z0-9._-]{1,64} status$/);
  assert.equal((await eff.toggleHidden()).hidden, true);
  await assert.rejects(eff.reload(), error => error.code === 'remote' && error.reason === 'prepare' && error.message.includes('Unknown setting: x'));
  const used = await eff.use(3, { kind: 'value', mod: 1, entry: 0, value: 0.5 });
  assert.equal(used.reply.error, 'stale');
  await eff.use(3, { kind: 'action', mod: 0, action: 2 });
  await eff.use(3, { kind: 'key', mod: 0, key: 1 });
  const sent = pipe.requests.map(line => line.split(' ').slice(2).join(' '));
  assert.ok(sent.includes('value 3 1 0 0.5') && sent.includes('action 3 0 2') && sent.includes('key 3 0 1'), sent.join('\n'));
  await assert.rejects(eff.use(3, { kind: 'button', menu: 0, control: 1 }), /Invalid EFF control action/);
});

test('a missing EFF pipe is told apart by eff.dll version, three-part releases included', async () => {
  const missing = `\\\\.\\pipe\\qaqr-eff-test-${crypto.randomUUID()}`;
  const eff = version => control(missing, { version: () => version });
  await assert.rejects(eff('2.0.35.13').status(), error => error.code === 'tooOld' && /EFF/.test(error.message));
  await assert.rejects(eff('2.0.35.14').status(), error => error.code === 'unavailable' && /eff_log\.txt/.test(error.message));
  const release = Buffer.alloc(64);
  release.writeUInt32LE(0xfeef04bd, 0);
  release.writeUInt32LE(0x20000, 16);
  release.writeUInt32LE(35 << 16, 20);
  assert.equal(spec.readVersion(release), '2.0.35.0');
  await assert.rejects(control(missing, { gameProcess: () => null }).status(), error => error.code === 'notRunning');
});

test('the EFF control list names Mods by folder and keeps keys, actions and values a player can use', () => {
  const list = {
    generation: 5,
    mods: [
      { index: 0, id: 'lizhiyan_outfit', root: 'D:\\Data\\EFF\\Mods\\黎之言\\Outfit', enabled: true, keysEnabled: true,
        keys: [
          { index: 0, id: '衣装切换', type: 'cycle', key: 'NUMPAD1', variable: '$switch', value: 1 },
          { index: 1, id: 'increase', type: 'hold', key: 'UP', variable: '$shape', value: 0 },
          { index: 2, id: '', type: 'toggle', key: 'F5', variable: '$glow', value: 0 },
          { index: 3, id: '', type: 'press', key: 'F6', variable: '', value: 0 }
        ],
        actions: [{ index: 0, id: 'ActionToggle' }, { index: 1, id: '' }],
        values: [
          { index: 0, variable: '$shape', value: 0.5, min: 0, max: 1, integer: false },
          { index: 1, variable: '$count', value: 3, min: null, max: null, integer: true }
        ] },
      { index: 1, id: 'off', root: 'D:\\Data\\EFF\\Mods\\x', enabled: false, keysEnabled: true, keys: [], actions: [], values: [{ index: 0, variable: '$a', value: 1, min: 0, max: 2, integer: true }] },
      { index: 2, id: 'quiet', root: 'D:\\Data\\EFF\\Mods\\y', enabled: true, keysEnabled: false, keys: [{ index: 0, id: 'k', type: 'press', key: 'F7', variable: '$k', value: 0 }], actions: [], values: [] },
      { index: 3, id: 'empty', root: 'D:\\Data\\EFF\\Mods\\z', enabled: true, keysEnabled: true, keys: [], actions: [], values: [] }
    ]
  };
  const shown = organizeEffControls(list, { title: effTitle('D:\\Data\\EFF\\Mods') });
  assert.deepEqual(shown.groups.map(group => [group.title, group.items.map(item => `${item.kind}:${item.label}`)]), [
    ['黎之言 / Outfit', ['key:衣装切换', 'key:glow', 'button:ActionToggle', 'slider:shape', 'number:count']],
    ['x', ['slider:a']],
    ['y', ['key:k']]
  ]);
  const [cycle, , action, slider, number] = shown.groups[0].items;
  assert.deepEqual(cycle.target, { source: 'eff', generation: 5, mod: 0, kind: 'key', key: 0 });
  assert.deepEqual([cycle.chords, cycle.back, cycle.on], [['NUMPAD1'], false, null]);
  assert.deepEqual(action.target, { source: 'eff', generation: 5, mod: 0, kind: 'action', action: 0 });
  assert.deepEqual([slider.min, slider.max, slider.step, slider.target.entry], [0, 1, null, 0]);
  assert.deepEqual([number.min, number.max, number.step], [null, null, 1]);
  // An inactive Mod refuses everything, one with its keys off still takes values.
  assert.equal(shown.groups[1].items[0].enabled, false);
  assert.equal(shown.groups[2].items[0].enabled, false);
  assert.equal(effTitle('D:\\Data\\EFF\\Mods')({ id: 'elsewhere', root: 'E:\\Other\\Mod' }), 'elsewhere');
  assert.ok(organizeEffControls(list, { hidden: true }).groups.every(group => group.items.every(item => !item.enabled)));
});
