const test = require('node:test');
const assert = require('node:assert/strict');
const { createJobRegistry } = require('../app/src/main/core/jobs.cjs');

function registry(options = {}) {
  let clock = 1000;
  const changes = [], logs = [];
  const jobs = createJobRegistry({ now: () => clock, throttleMs: 0, onChange: list => changes.push(list), onLog: (id, lines, end) => logs.push({ id, lines, end }), ...options });
  return { jobs, changes, logs, advance: ms => { clock += ms; } };
}

test('a job runs, reports progress and log lines, and ends completed with its duration', () => {
  const { jobs, changes, logs, advance } = registry();
  const job = jobs.start({ kind: 'arknights-build', title: 'downloads.jobs.kinds.arknightsBuild', values: { name: 'x' } });
  assert.equal(jobs.running(), 1);
  assert.deepEqual(changes.at(-1).map(item => item.status), ['running']);
  job.progress({ phase: 'downloads.jobs.phases.build', done: 3, total: 10 });
  job.log('first\r\nsecond\n\n');
  assert.deepEqual(jobs.list()[0].progress, { phase: 'downloads.jobs.phases.build', done: 3, total: 10 });
  assert.deepEqual(logs.at(-1), { id: job.id, lines: ['first', 'second'], end: 2 });
  assert.deepEqual(jobs.log(job.id), { lines: ['first', 'second'], end: 2 });
  advance(2500);
  job.succeed();
  const [ended] = jobs.list();
  assert.equal(ended.status, 'completed');
  assert.equal(ended.endedAt - ended.startedAt, 2500);
  assert.equal(ended.cancelable, false);
  assert.equal(jobs.running(), 0);
  // An ended job takes no more progress, lines or outcomes.
  job.progress({ done: 9 });
  job.log('late');
  job.fail(Error('late'));
  assert.equal(jobs.list()[0].status, 'completed');
  assert.equal(jobs.log(job.id).lines.length, 2);
});

test('a failure keeps its reason; track passes results and errors through', async () => {
  const { jobs, advance } = registry();
  await assert.rejects(jobs.track({ kind: 'component-update', title: 't' }, async () => { throw Error('checksum mismatch'); }), /checksum mismatch/);
  assert.deepEqual([jobs.list()[0].status, jobs.list()[0].error], ['error', 'checksum mismatch']);
  advance(1);
  assert.equal(await jobs.track({ kind: 'component-update', title: 't' }, async job => { job.progress({ done: 1, total: 1 }); return 42; }), 42);
  assert.equal(jobs.list()[0].status, 'completed');
  advance(1);
  await assert.rejects(jobs.track({ kind: 'texture-convert', title: 't' }, async () => { throw Object.assign(Error('stopped'), { canceled: true }); }));
  assert.deepEqual([jobs.list()[0].status, jobs.list()[0].error], ['canceled', '']);
});

test('cancel reaches only running jobs with a handler, once, and the failure it causes ends as canceled', () => {
  const { jobs } = registry();
  const plain = jobs.start({ kind: 'xxmi-install', title: 't' });
  assert.equal(jobs.list()[0].cancelable, false);
  assert.equal(jobs.cancel(plain.id), false, 'No handler: not stoppable');
  let calls = 0;
  const job = jobs.start({ kind: 'arknights-build', title: 't' });
  // A handler attached once the work has started makes the job stoppable from then on.
  job.onCancel(() => { calls++; job.fail(Error('worker exited')); });
  assert.equal(jobs.list().find(item => item.id === job.id).cancelable, true);
  assert.equal(jobs.cancel(job.id), true);
  assert.equal(jobs.cancel(job.id), false, 'A second request does nothing');
  assert.equal(calls, 1);
  const ended = jobs.list().find(item => item.id === job.id);
  assert.deepEqual([ended.status, ended.error, ended.cancelable], ['canceled', '', false]);
  assert.equal(jobs.cancel('missing'), false);
  plain.succeed();
  assert.equal(jobs.cancel(plain.id), false, 'An ended job cannot be canceled');
});

test('only ended jobs are removed or cleared, the oldest ended ones beyond the limit drop off, and logs are capped', () => {
  const { jobs, advance } = registry({ limit: 2, logLimit: 3 });
  const running = jobs.start({ kind: 'a', title: 't' });
  const ended = [];
  for (let index = 0; index < 3; index++) {
    advance(10);
    const job = jobs.start({ kind: 'b', title: 't' });
    job.succeed();
    ended.push(job.id);
  }
  assert.deepEqual(jobs.list().map(job => job.id).sort(), [running.id, ended[1], ended[2]].sort());
  assert.equal(jobs.remove(running.id), false);
  assert.equal(jobs.remove(ended[2]), true);
  running.log('1\n2\n3\n4\n5');
  assert.deepEqual(jobs.log(running.id), { lines: ['3', '4', '5'], end: 5 });
  assert.equal(jobs.clear(), 1);
  assert.deepEqual(jobs.list().map(job => job.id), [running.id]);
});

test('progress and log lines are sent in batches; a change of status goes out at once', async () => {
  const { jobs, changes, logs } = registry({ throttleMs: 20 });
  const job = jobs.start({ kind: 'a', title: 't' });
  assert.equal(changes.length, 1);
  job.progress({ done: 1, total: 4 });
  job.progress({ done: 2, total: 4 });
  job.log('one');
  job.log('two');
  assert.equal(changes.length, 1);
  await new Promise(resolve => setTimeout(resolve, 40));
  assert.equal(changes.length, 2);
  assert.deepEqual(changes[1][0].progress, { done: 2, total: 4 });
  assert.deepEqual(logs, [{ id: job.id, lines: ['one', 'two'], end: 2 }]);
  job.succeed();
  assert.equal(changes.at(-1)[0].status, 'completed');
});
