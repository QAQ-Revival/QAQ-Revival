const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { createGameBananaService, normalize, richText, scanStatus, characterKeys } = require('../app/src/main/market/sites/gamebanana.cjs');

// Trimmed apiv13 responses recorded from the live site (2026-12-20).
const fixture = name => require(path.join(__dirname, 'fixtures', 'gamebanana', name + '.json'));
const json = data => new Response(JSON.stringify(data), { headers: { 'Content-Type': 'application/json' } });
function service(route, options = {}) {
  const requests = [];
  const value = createGameBananaService({ spacing: 0, ...options, fetch: async url => {
    const parsed = new URL(url);
    requests.push(parsed);
    return json(route(parsed));
  } });
  return { value, requests };
}
const record = (id, adult) => ({ _idRow: id, _sModelName: 'Mod', _sName: 'Mod ' + id, _aGame: { _idRow: 21842 }, _bHasContentRatings: adult,
  _sInitialVisibility: adult ? 'warn' : 'show', _aSubmitter: { _idRow: 1, _sName: 'Author' } });

test('apiv13 list and profile records keep previews, adult flags, categories and file scan results', () => {
  const [shown, hidden, warned] = fixture('index-v13')._aRecords.map(normalize);
  assert.deepEqual([shown.adult, hidden.adult, warned.adult], [false, true, true]);
  assert.match(hidden.thumbnail, /^https:\/\/images\.gamebanana\.com\/img\/ss\/mods\/.+_530\.webp$/);
  assert.match(hidden.safeThumbnail, /_220_sfw\.webp$/);
  assert.ok(hidden.categoryIds.includes(35464), 'root category from its profile URL');
  const post = normalize(fixture('profile-v13'));
  assert.equal(post.adult, true);
  assert.deepEqual(post.ratings, ['Skimpy Attire', 'Partial Nudity', 'Full Nudity']);
  assert.equal(post.images.length, 2);
  assert.equal(post.images[1].url, 'https://images.gamebanana.com/img/ss/mods/6b266d8e8721d.jpg');
  assert.deepEqual(post.categoryIds, [51898]);
  assert.deepEqual(post.attachments[0].scan, { status: 'clean', result: 'clean', detail: 'File passed preliminary analysis' });
  // Older responses and records missing optional fields still normalize.
  const legacy = normalize({ _idRow: 7, _aPreviewMedia: { _aImages: [{ _sBaseUrl: 'https://images.gamebanana.com/img/ss/mods', _sFile: 'a.jpg' }] } });
  assert.equal(legacy.thumbnail, 'https://images.gamebanana.com/img/ss/mods/a.jpg');
  assert.equal(legacy.adult, false);
  assert.deepEqual(legacy.attachments, []);
  assert.equal(normalize({ _idRow: 8, _aPreviewContent: { screenshot: { _sBaseUrl: 'https://evil.test', _sFile: 'x.jpg' } } }).thumbnail, '');
});

test('scan status reports pending and other results verbatim, and nothing when the site gives none', () => {
  assert.equal(scanStatus({}), null);
  assert.equal(scanStatus({ _sAvState: 'queued' }).status, 'pending');
  assert.deepEqual(scanStatus({ _sAvState: 'done', _sAvResult: 'infected' }), { status: 'flagged', result: 'infected', detail: '' });
});

test('hiding adult content tops a page up from following site pages and resumes from the returned cursor', async () => {
  const pages = { 1: [record(1, true), record(2, false), record(3, true)], 2: [record(4, true), record(5, false)], 3: [record(6, false), record(7, false)], 4: [record(8, false)] };
  const { value, requests } = service(url => {
    const page = Number(url.searchParams.get('_nPage'));
    return { _aMetadata: { _nRecordCount: 8, _nPerpage: 3, _bIsComplete: page >= 4 }, _aRecords: pages[page] || [] };
  });
  const first = await value.list({ gameId: 'endfield', adult: 'hide' });
  assert.deepEqual(first.items.map(item => item.id), ['2', '5', '6', '7']);
  assert.equal(first.hidden, 3);
  assert.equal(first.total, null);
  assert.equal(first.nextUrl, '4');
  assert.equal(requests.length, 3);
  assert.equal(requests[0].pathname, '/apiv13/Mod/Index');
  const rest = await value.list({ gameId: 'endfield', adult: 'hide', page: 2, cursor: first.nextUrl });
  assert.deepEqual(rest.items.map(item => item.id), ['8']);
  assert.equal(rest.hasMore, false);
  // Blur and show modes make one request and keep every record, flagged.
  const all = await value.list({ gameId: 'endfield', adult: 'blur', sort: 'Generic_MostLiked' });
  assert.deepEqual(all.items.map(item => [item.id, item.adult]), [['1', true], ['2', false], ['3', true]]);
  assert.equal(requests.at(-1).searchParams.get('_sSort'), 'Generic_MostLiked');
  // An unknown mode falls back to hiding; an unknown sort is not sent.
  await value.list({ gameId: 'endfield', adult: 'everything', sort: 'bogus', page: 9 });
  assert.equal(requests.at(-1).searchParams.has('_sSort'), false);
});

function categoryRoute(url) {
  if (url.searchParams.get('_idGameRow')) return fixture('categories-root');
  return { 35464: fixture('categories-skins'), 42770: fixture('categories-operators') }[url.searchParams.get('_idCategoryRow')] || [];
}
const known = { perlica: '佩丽卡', 'chen qianyu': '陈千语', endministratorfemale: '女主', 'last rite': '别礼', si: '祀' };

test('the character branch is found by matching the manager catalog, and unknown names stay unmatched', async () => {
  assert.deepEqual(characterKeys('Endministrator (F)'), ['Endministrator (F)', 'EndministratorF', 'Endministratorfemale']);
  const { value, requests } = service(categoryRoute, {
    resolveCharacter: key => known[key.toLowerCase()] || null,
    characterAvatar: name => name === '佩丽卡' ? 'qaqr-image://perlica.png' : null
  });
  const result = await value.categories({ gameId: 'endfield' });
  assert.equal(result.characters.id, 42770);
  const byName = Object.fromEntries(result.characters.items.map(item => [item.name, item.character]));
  assert.deepEqual(byName.Perlica, { name: '佩丽卡', avatar: 'qaqr-image://perlica.png' });
  assert.equal(byName['Endministrator (F)'].name, '女主');
  assert.equal(byName['Argent Flow'], null);
  assert.equal(result.tree.find(node => node.id === 35464).children.length, 5);
  const count = requests.length;
  await value.categories({ gameId: 'endfield' });
  assert.equal(requests.length, count, 'category tree is cached');
  // No branch is chosen when too few names match.
  const none = await service(categoryRoute).value.categories({ gameId: 'endfield' });
  assert.equal(none.characters, null);
});

test('search with a category filters results by the category and its subcategories', async () => {
  const search = { _aMetadata: { _nRecordCount: 2, _nPerpage: 15, _bIsComplete: true }, _aRecords: [
    { ...record(1, false), _aRootCategory: { _sProfileUrl: 'https://gamebanana.com/mods/cats/35464' }, _aSubCategory: { _sProfileUrl: 'https://gamebanana.com/mods/cats/42737' } },
    { ...record(2, false), _aRootCategory: { _sProfileUrl: 'https://gamebanana.com/mods/cats/42706' } }] };
  const { value, requests } = service(url => url.pathname.endsWith('Results') ? search : categoryRoute(url));
  const result = await value.list({ gameId: 'endfield', query: 'perlica', category: 42770, sort: 'popularity', adult: 'show' });
  assert.deepEqual(result.items.map(item => item.id), ['1']);
  const searched = requests.find(url => url.pathname === '/apiv13/Util/Search/Results');
  assert.equal(searched.searchParams.get('_sOrder'), 'popularity');
  assert.equal(searched.searchParams.get('_idGameRow'), '21842');
});

test('updates and threaded comments become plain text with https links only', async () => {
  const { value, requests } = service(url => url.pathname.endsWith('/Updates') ? fixture('updates') : url.pathname.startsWith('/apiv13/Post/') ? fixture('replies') : fixture('posts'));
  const updates = await value.updates({ id: 651557 });
  assert.equal(updates.items.length, 2);
  assert.ok(updates.items[0].changes.every(change => change.category && change.text));
  assert.equal(updates.hasMore, true);
  const comments = await value.comments({ id: 651557 });
  assert.equal(comments.items[1].submitter, true);
  assert.ok(comments.items[0].replies > 0);
  const replies = await value.comments({ id: 651557, postId: comments.items[1].id, page: 2 });
  assert.equal(replies.items[0].text, 'Fixture reply');
  assert.equal(requests.at(-1).pathname, `/apiv13/Post/${comments.items[1].id}/Posts`);
  assert.equal(requests.at(-1).searchParams.get('_nPage'), '2');
  await assert.rejects(value.comments({ id: 651557, postId: '../1' }));
  const text = richText('<p>Hi <b>there</b></p><script>alert(1)</script><a href="https://example.com/a?x=1&amp;y=2">guide</a><a href="http://plain.test">old</a><a href="javascript:alert(1)">bad</a>');
  assert.equal(text.text, 'Hi there\nguideoldbad');
  assert.deepEqual(text.links, [{ url: 'https://example.com/a?x=1&y=2', label: 'guide' }]);
});

test('requests to the site are serialized and spaced', async () => {
  const times = [];
  const value = createGameBananaService({ spacing: 40, fetch: async () => {
    times.push(Date.now());
    return json(fixture('profile-v13'));
  } });
  await Promise.all([value.getPost({ id: 759539, gameId: 'endfield' }), value.getPost({ id: 759539, gameId: 'endfield' })]);
  assert.ok(times[1] - times[0] >= 35);
});
