const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { releaseNames } = require('../tools/package-release.cjs');

test('release names follow the application manifest and reject unsafe versions', () => {
  assert.deepEqual(releaseNames('1.0.0'), { version: '1.0.0', tag: 'v1.0.0', title: 'Mira v1.0.0', archive: 'Mira-1.0.0-win-x64-portable.rar', legacyArchive: 'QAQ-Revival-1.0.0-win-x64-portable.rar' });
  for (const version of ['../1.0.0', '1.0.0\nother', '01.0.0', '65536.0.0', 'v1.0.0']) assert.throws(() => releaseNames(version));
});
test('distributed game metadata contains remote image references, never bundled game art', () => {
  function visit(directory) {
    if (!fs.existsSync(directory)) return;
    for (const entry of fs.readdirSync(directory, { withFileTypes: true })) {
      const file = path.join(directory, entry.name);
      if (entry.isDirectory()) visit(file);
      else assert.doesNotMatch(entry.name, /\.(png|jpe?g|webp|gif|bmp|ico|svg)$/i, file);
    }
  }
  visit(path.join(__dirname, '../runtime-resources/games'));
  for (const game of fs.readdirSync(path.join(__dirname, '../runtime-resources/games'))) {
    const file = path.join(__dirname, '../runtime-resources/games', game, 'character-skins/catalog.json');
    if (!fs.existsSync(file)) continue;
    for (const character of JSON.parse(fs.readFileSync(file)).characters) for (const skin of character.skins) assert.match(skin.image, /^https:\/\//);
  }
});
