const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { createRequire } = require('node:module');
module.exports = async ({ evaluate, waitFor, captureUI, window, root, setSelection, passed }) => {
  await evaluate(`localStorage.setItem('batch-import-guide-dismissed', 'true')`);
  async function dropArchive(importPath) {
    const position = await evaluate(`(() => { const r = document.querySelector('.character-toolbar-subtitle').getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
    const alreadyAttached = window.webContents.debugger.isAttached();
    if (!alreadyAttached) window.webContents.debugger.attach('1.3');
    try {
      for (const type of ['dragEnter', 'dragOver', 'drop']) {
        await window.webContents.debugger.sendCommand('Input.dispatchDragEvent', {
          type, ...position, data: { items: [], files: [importPath].flat(), dragOperationsMask: 1 }
        });
      }
    } finally {
      if (!alreadyAttached) window.webContents.debugger.detach();
    }
  }
  async function importFixture(name, target, confirm = false, archive = false, cached = false) {
    const source = path.join(root, 'manual-group-import', name);
    const bytes = '[TextureOverrideImportFixture]\nhash = deadbeef\n';
    fs.mkdirSync(source, { recursive: true });
    fs.writeFileSync(path.join(source, 'mod.ini'), bytes);
    let importPath = source;
    if (archive) {
      const runtimeRequire = createRequire(path.join(process.resourcesPath, 'app/package.json'));
      importPath = source + (archive === 'rar' ? '.RAR' : '.7z');
      if (archive === 'rar') fs.copyFileSync(path.join(__dirname, 'fixtures/import-mod.rar'), importPath);
      else execFileSync(runtimeRequire('7zip-bin').path7za, ['a', importPath, name], {
        cwd: path.dirname(source), windowsHide: true, stdio: 'pipe'
      });
      if (cached) {
        const archiveBytes = fs.readFileSync(importPath);
        importPath = await runtimeRequire('./out/main/market/downloads.cjs').downloadMarketFile(
          { sender: { send() {} } }, 'import-name-fixture',
          { fileName: path.basename(importPath), url: 'https://fixture.invalid/' + encodeURIComponent(name) },
          null, async () => new Response(archiveBytes)
        );
        assert.match(path.basename(importPath), /^[a-f0-9]{16}-/);
      }
      await dropArchive(importPath);
    } else {
      setSelection({ canceled: false, filePaths: [importPath] });
      await evaluate(`document.querySelector('.batch-import-trigger-btn').click()`);
    }
    await waitFor(`!!document.querySelector('.batch-import-overlay')`, 'import preview');
    assert.equal(await evaluate(`document.querySelector('.batch-import-item-primary').textContent.trim()`), name);
    await evaluate(`[...document.querySelectorAll('.batch-import-overlay button')].find(button => button.textContent.includes('开始分析')).click()`);
    await waitFor(`!!document.querySelector('[aria-label="导入目标分组"]')`, 'classification');
    const previous = await evaluate(`document.querySelector('[aria-label="导入目标分组"]').value`);
    if (!name.startsWith('安可')) assert.equal(previous, '');
    else assert.equal(previous, '安可');
    await evaluate(`(() => { const input = document.querySelector('[aria-label="导入目标分组"]'); input.focus(); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, ${JSON.stringify(target)}); input.dispatchEvent(new Event('input', { bubbles: true })); })()`);
    if (confirm) await evaluate(`document.querySelector('[aria-label="导入目标分组"]').dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))`);
    if (target === '测试') await captureUI('import-custom-group.png');
    await evaluate(`[...document.querySelectorAll('.batch-import-overlay button')].find(button => button.textContent.includes('开始安装')).click()`);
    await waitFor(`!!document.querySelector('.batch-import-done-summary')`, 'import completes');
    assert.match(await evaluate(`document.querySelector('.batch-import-done-summary').textContent`), /1 个成功，0 个失败/);
    const expected = target.trim() || '其他';
    assert.equal(await evaluate(`document.querySelector('.batch-import-result-char').textContent`), expected);
    assert.equal(fs.readFileSync(path.join(root, 'WWMI/Mods', expected, name, 'mod.ini'), 'utf8'), bytes);
    if (cached) assert.equal(fs.existsSync(importPath), true, 'import keeps the cached download');
    if (expected !== '其他') assert.equal(fs.existsSync(path.join(root, 'WWMI/Mods', '其他', name)), false);
    await evaluate(`[...document.querySelectorAll('.batch-import-overlay button')].find(button => button.textContent.trim() === '完成').click()`);
    await waitFor(`!document.querySelector('.batch-import-overlay')`, 'import dismissed');
  }
  await importFixture('UnmappedImportAlpha', '测试'); // No Enter/option selection: typing alone must be sufficient.
  await importFixture('安可_ImportBeta', ' 新分组 ', true); // Editing an automatic match overrides it.
  await importFixture('UnmappedImportGamma', ''); // Intentionally blank still uses the fallback.
  passed('Real import: unknown grouping honors a typed new name without Enter, edited automatic matches honor trimmed names, and only blank input falls back to 其他');
  await importFixture('安可_NormalArchive', '安可', false, true);
  passed('Ordinary 7z Mod passes analysis and installs intact without being treated as a disguised archive');
  await importFixture('安可_Normal RAR', '安可', false, 'rar');
  passed('RAR5 Mod with a Chinese name, spaces and uppercase extension passes analysis and installs intact using bundled UnRAR');
  await importFixture('安可_Cached Mod v1.2', '安可', false, true, true);
  passed('Downloaded archive keeps its original Mod name through preview, analysis and installation without the cache hash');
  const brokenArchive = path.join(root, 'invalid.rar');
  fs.writeFileSync(brokenArchive, 'This is not an archive');
  await dropArchive(brokenArchive);
  await waitFor(`!!document.querySelector('.batch-import-overlay')`, 'invalid RAR preview');
  await evaluate(`[...document.querySelectorAll('.batch-import-overlay button')].find(button => button.textContent.includes('开始分析')).click()`);
  await waitFor(`!!document.querySelector('.batch-import-summary')`, 'invalid RAR analysis result');
  const failureText = await evaluate(`document.querySelector('.batch-import-overlay').textContent`);
  assert.match(failureText, /分析失败:.*UnRAR 解压失败/s);
  assert.doesNotMatch(failureText, /解密失败/);
  await evaluate(`[...document.querySelectorAll('.batch-import-overlay button')].find(button => button.textContent.trim() === '取消').click()`);
  await waitFor(`!document.querySelector('.batch-import-overlay')`, 'invalid RAR dismissed');
  passed('An invalid RAR reports the extraction failure without labeling it a decryption failure');
  const runtimeRequire = createRequire(path.join(process.resourcesPath, 'app/package.json'));
  const files = ['open.zip', 'one.zip', 'two.7z', 'three.zip'].map((name, index) => {
    const archive = path.join(root, name);
    execFileSync(runtimeRequire('7zip-bin').path7za, [
      'a', ...(index ? ['-pfixture' + index] : []), archive, 'UnmappedImportAlpha',
    ], { cwd: path.join(root, 'manual-group-import'), windowsHide: true, stdio: 'pipe' });
    return archive;
  });
  await dropArchive(files);
  await waitFor("document.querySelectorAll('.batch-import-item-primary').length === 4", 'four selected archives');
  await evaluate(`[...document.querySelectorAll('.batch-import-overlay button')].find(b => b.textContent.includes('开始分析')).click()`);
  await waitFor("document.querySelectorAll('.archive-passwords input').length === 3", 'deferred archive passwords');
  await evaluate(`(() => {
    const set = (name, value) => {
      const input = [...document.querySelectorAll('.archive-passwords label')].find(el => el.textContent.includes(name)).querySelector('input');
      input.value = value;
      input.dispatchEvent(new Event('input', { bubbles: true }));
    };
    set('one', 'fixture1');
    set('two', 'wrong');
  })()`);
  await waitFor("document.querySelector('.archive-passwords [type=submit]')?.disabled === false", 'password submission');
  await evaluate("document.querySelector('.archive-passwords [type=submit]').click()");
  await waitFor("document.querySelectorAll('.archive-passwords input').length === 1 && document.querySelector('.archive-passwords label').textContent.includes('two')", 'only incorrect password remains');
  await evaluate("document.querySelector('.archive-passwords footer button').click()");
  await waitFor("document.querySelectorAll('[aria-label=导入目标分组]').length === 2", 'unlocked and ordinary archives kept');
  await evaluate(`[...document.querySelectorAll('.batch-import-overlay button')].find(b => b.textContent.trim() === '取消').click()`);
  await waitFor("!document.querySelector('.batch-import-overlay')", 'archive password review dismissed');
  passed('Deferred passwords keep successful archives, allow blanks and retry only the wrong password');
  if (process.env.QAQR_SMOKE_SCOPE === 'imports') {
    await evaluate(`window.dispatchEvent(new CustomEvent('qaqm-navigate', { detail: { tab: 'settings' } }))`);
    await waitFor("!!document.querySelector('.settings-category[data-category=logs]')", 'manager log navigation');
    await evaluate("document.querySelector('.settings-category[data-category=logs]').click()");
    await waitFor("!!document.querySelector('.journal-entry')", 'log history');
    await evaluate("document.querySelector('.journal-tabs button:nth-child(3)').click()");
    await waitFor("Array.from(document.querySelectorAll('.journal-area')).some(el => el.textContent === '导入')", 'import log filter');
    await captureUI('operation-logs.png');
    const rows = await evaluate("window.api.managerLogs({ area: 'import', query: 'one.zip' })");
    assert.ok(rows.success && rows.rows.some(entry => entry.detail.includes('fixture1')));
    await evaluate("document.querySelector('.operation-logs .settings-page-actions button:last-child').click()");
    await waitFor("document.body.innerText.includes('清空全部操作日志')", 'clear confirmation');
    assert.ok(await evaluate("window.api.managerLogs({}).then(response => response.rows.length > 0)"));
    passed('The desktop log page filters imports, preserves archive details and requires confirmation to clear');
  }
};
