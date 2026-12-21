const test = require('node:test');
const assert = require('node:assert/strict');

test('batch review keeps prepared paths and asks only for unresolved archives after the last input', async () => {
  const { prepareImportBatch } = await import('../app/src/renderer/lib/prepareImportBatch.js');
  const items = Array.from({ length: 130 }, (_, index) => ({ name: 'mod.zip', path: String(index) }));
  const attempts = [], questions = [];
  let progress, review = {};
  const api = {
    onBatchDecryptProgress(fn) { progress = fn; return () => { progress = null; }; },
    async batchDecryptAll({ items, passwords }) {
      attempts.push(items.length);
      return { results: items.map(({ path }, idx) => {
        const needsPassword = ['98', '99', '100'].includes(path) && passwords?.[idx] !== 'sample-' + path;
        progress({ idx, status: needsPassword ? 'error' : 'done' });
        return { originalPath: path, success: !needsPassword, needsPassword, tempPath: needsPassword ? null : 'staged-' + path };
      }) };
    },
  };
  const result = await prepareImportBatch(items, update => {
    review = update(review);
    const prompt = review.passwordPrompt;
    if (!prompt) return;
    assert.equal(progress, null);
    assert.equal(review.decryptProgress[129].status, 'done');
    questions.push(prompt.entries.map(entry => entry.index));
    if (questions.length === 1) {
      assert.equal(prompt.ready, 127);
      prompt.submit({ 98: 'sample-98', 99: 'incorrect', 100: '' });
    } else {
      assert.equal(prompt.ready, 128);
      assert.equal(prompt.entries[0].wrong, true);
      prompt.submit({});
    }
  }, api);
  assert.deepEqual(attempts, [130, 2]);
  assert.deepEqual(questions, [[98, 99, 100], [99]]);
  assert.equal(result.results.filter(item => item.success).length, 128);
  assert.equal(result.results[98].tempPath, 'staged-98');
  assert.equal(result.results[129].tempPath, 'staged-129');
  assert.ok(!JSON.stringify({ items, result, review }).includes('sample-98'));
});
