'use strict';

const i18n = require("../../../shared/i18n/core.cjs");
const {
  GAMES
} = require("./definitions.cjs");
const {
  allowedFileUrl
} = require("../archive-media.cjs");
const SITE = 'https://gamebanana.com';
const API = SITE + '/apiv13/';
// Sort aliases Mod/Index accepts; the first is what the site uses when none is given.
const SORTS = ['Generic_NewAndUpdated', 'Generic_Newest', 'Generic_LatestUpdated', 'Generic_MostLiked', 'Generic_MostViewed', 'Generic_MostDownloaded', 'Generic_MostCommented', 'Generic_LatestComment', 'Generic_Alphabetically', 'Generic_ReverseAlphabetically', 'Generic_Oldest'];
// Util/Search/Results takes _sOrder instead, and always returns 15 records a page.
const SEARCH_ORDERS = ['best_match', 'popularity', 'date', 'udate'];
const ADULT_MODES = ['hide', 'blur', 'show'];
const PER_PAGE = 24;
// A page that filtering thinned out is topped up from the next site pages, at most this many requests in all.
const FILL_REQUESTS = 5;
// Category trees change rarely; update notes and comments are reused while a dialog is reopened.
const CATEGORY_TTL = 30 * 60 * 1000,
  LIST_TTL = 60 * 1000;
function id(value) {
  if (!/^[1-9]\d{0,11}$/.test(String(value))) throw Error(i18n.t("backend.gamebanana.invalidEntry"));
  return String(value);
}
function plain(value) {
  return String(value || '').replace(/<script\b[^>]*>[\s\S]*?<\/script>/gi, '').replace(/<style\b[^>]*>[\s\S]*?<\/style>/gi, '').replace(/<\/?(?:p|br|div|li|h[1-6]|blockquote)\b[^>]*>/gi, '\n').replace(/<[^>]*>/g, '').replace(/&(?:amp|lt|gt|quot|#39|nbsp);/g, entity => ({
    '&amp;': '&',
    '&lt;': '<',
    '&gt;': '>',
    '&quot;': '"',
    '&#39;': "'",
    '&nbsp;': ' '
  })[entity]).replace(/\n{3,}/g, '\n\n').slice(0, 30000).trim();
}
function httpsUrl(value) {
  try {
    const url = new URL(String(value || '').replace(/&amp;/g, '&'));
    return url.protocol === 'https:' && !url.username && !url.password && !url.port ? url.href : '';
  } catch {
    return '';
  }
}
// Site-authored text (comments, update notes) as plain text plus its https links; never markup.
function richText(html, limit = 20000) {
  const source = String(html || '').slice(0, limit * 4);
  const links = [];
  for (const match of source.matchAll(/<a\b[^>]*\bhref\s*=\s*(["'])(.*?)\1[^>]*>([\s\S]*?)<\/a>/gi)) {
    const url = httpsUrl(match[2]);
    if (url && !links.some(link => link.url === url)) links.push({
      url,
      label: plain(match[3]).slice(0, 200) || new URL(url).hostname
    });
  }
  return {
    text: plain(source).slice(0, limit),
    links: links.slice(0, 50)
  };
}
function imageUrl(base, file) {
  if (!base || !file) return '';
  try {
    const url = new URL(`${base}/${file}`);
    return url.protocol === 'https:' && url.hostname === 'images.gamebanana.com' && !url.username && !url.password && !url.port ? url.href : '';
  } catch {
    return '';
  }
}
// apiv13 lists carry one `screenshot`, profile pages `screenshots`; apiv11 used `_aPreviewMedia._aImages`.
function previewImages(value, name) {
  const content = value._aPreviewContent || {};
  const shots = [...(Array.isArray(content.screenshots) ? content.screenshots : content.screenshot ? [content.screenshot] : []), ...(Array.isArray(value._aPreviewMedia?._aImages) ? value._aPreviewMedia._aImages : [])];
  const images = [];
  for (const shot of shots) {
    const url = imageUrl(shot?._sBaseUrl, shot?._sFile);
    if (!url || images.some(image => image.url === url)) continue;
    images.push({
      url,
      thumbnail: imageUrl(shot._sBaseUrl, shot._sFile530 || shot._sFile220 || shot._sFile100) || url,
      safeThumbnail: imageUrl(shot._sBaseUrl, shot._sFile220Sfw),
      name
    });
  }
  return images;
}
function contentRatings(value) {
  const ratings = value._aContentRatings;
  return ratings && typeof ratings === 'object' ? Object.values(ratings).map(item => plain(item).slice(0, 60)).filter(Boolean).slice(0, 8) : [];
}
// Lists flag rated submissions; profile pages list the ratings. The site hides `hide` entries from guests too.
function isAdult(value) {
  return value._bHasContentRatings === true || contentRatings(value).length > 0 || value._sInitialVisibility === 'hide';
}
function categoryId(value) {
  const match = String(value?._sProfileUrl || '').match(/\/mods\/cats\/([1-9]\d{0,11})(?:$|[/?#])/);
  const own = Number(value?._idRow);
  return Number.isSafeInteger(own) && own > 0 ? own : match ? Number(match[1]) : 0;
}
// Antivirus result per file. Only `done` + `clean` has been seen on the live site; other results are shown verbatim.
function scanStatus(file) {
  const state = String(file._sAvState || ''),
    result = String(file._sAvResult || '');
  if (!state && !result) return null;
  const detail = plain(file._sAnalysisResultVerbose).slice(0, 160);
  if (state !== 'done') return {
    status: 'pending',
    result: '',
    detail
  };
  return {
    status: result === 'clean' ? 'clean' : 'flagged',
    result: plain(result).slice(0, 60),
    detail
  };
}
function normalize(value) {
  const postId = id(value._idRow);
  const title = plain(value._sName);
  const images = previewImages(value, title);
  const files = Array.isArray(value._aFiles) ? value._aFiles : Object.values(value._aFiles || {});
  const ratings = contentRatings(value);
  const category = value._aSubCategory || value._aCategory;
  return {
    id: postId,
    service: 'gamebanana',
    user: String(value._aSubmitter?._idRow || ''),
    title: title || i18n.t("backend.gamebanana.untitled"),
    author: plain(value._aSubmitter?._sName),
    images,
    thumbnail: images[0]?.thumbnail || '',
    safeThumbnail: images[0]?.safeThumbnail || '',
    adult: isAdult(value),
    ratings,
    categoryIds: [categoryId(value._aRootCategory || value._aSuperCategory), categoryId(category)].filter(Boolean),
    categoryName: plain(category?._sName).slice(0, 100),
    likes: Number(value._nLikeCount) || 0,
    views: Number(value._nViewCount) || 0,
    postCount: Number(value._nPostCount) || 0,
    updatesCount: Number(value._nUpdatesCount) || 0,
    version: plain(value._sVersion).slice(0, 40),
    creator: {
      id: String(value._aSubmitter?._idRow || ''),
      service: 'gamebanana',
      name: plain(value._aSubmitter?._sName) || i18n.t("backend.gamebanana.authorUnknown"),
      url: `${SITE}/members/${value._aSubmitter?._idRow || ''}`,
      avatar: ''
    },
    content: String(value._sText || value._sDescription || '').slice(0, 200000),
    url: `${SITE}/mods/${postId}`,
    published: Number(value._tsDateAdded || 0) * 1000,
    game: Number(value._aGame?._idRow),
    updated: Number(value._tsDateUpdated || value._tsDateModified || value._tsDateAdded || 0) * 1000,
    attachments: files.filter(file => !file._bIsArchived && allowedFileUrl(file._sDownloadUrl, 'gamebanana')).map(file => ({
      path: id(file._idRow),
      name: plain(file._sFile).slice(0, 180),
      url: file._sDownloadUrl,
      size: Number(file._nFilesize) || 0,
      description: plain(file._sDescription),
      version: plain(file._sVersion).slice(0, 40),
      scan: scanStatus(file),
      isImage: false
    }))
  };
}
function categoryItem(value) {
  const itemId = Number(value?._idRow);
  if (!Number.isSafeInteger(itemId) || itemId <= 0) return null;
  return {
    id: itemId,
    name: plain(value._sName).slice(0, 100),
    count: Number(value._nItemCount) || 0,
    childCount: Number(value._nCategoryCount) || 0,
    icon: httpsUrl(value._sIconUrl).startsWith('https://images.gamebanana.com/') ? httpsUrl(value._sIconUrl) : ''
  };
}
// Lookup keys for a category name. GameBanana marks gendered variants as "Name (F)" / "Name (M)".
function characterKeys(name) {
  const base = String(name || '').trim();
  const compact = text => text.replace(/[^\p{L}\p{N}]+/gu, '');
  const keys = [base, compact(base)];
  const gender = base.match(/^(.+?)\s*\(([FM])\)$/i);
  if (gender) keys.push(compact(gender[1]) + (gender[2].toUpperCase() === 'F' ? 'female' : 'male'));
  return [...new Set(keys.filter(Boolean))];
}
function matchCharacter(name, lookup) {
  for (const key of characterKeys(name)) {
    const hit = lookup(key);
    if (hit) return hit;
  }
  return null;
}
function nodes(tree) {
  return tree.flatMap(node => [node, ...nodes(node.children || [])]);
}
// The branch whose subcategories are characters: the expanded one matching the most known characters.
function characterBranch(tree, lookup) {
  let best = null;
  for (const node of nodes(tree)) {
    if (!node.children?.length) continue;
    const matched = node.children.filter(child => matchCharacter(child.name, lookup)).length;
    if (matched >= 3 && (!best || matched > best.matched || matched === best.matched && node.children.length > best.node.children.length)) best = {
      node,
      matched
    };
  }
  return best?.node || null;
}
function createGameBananaService({
  fetch: fetchImpl,
  resolveCharacter = () => null,
  characterAvatar = () => null,
  spacing = 350,
  now = Date.now
}) {
  const cache = new Map();
  let gate = Promise.resolve(),
    last = 0;
  // One request at a time, spaced out, for every GameBanana API call of this app.
  function schedule(task) {
    const run = gate.then(async () => {
      const wait = last + spacing - now();
      if (wait > 0) await new Promise(resolve => setTimeout(resolve, wait));
      last = now();
      return task();
    });
    gate = run.catch(() => {});
    return run;
  }
  async function fetchJson(endpoint, verifyUrl) {
    const controller = new AbortController(),
      timer = setTimeout(() => controller.abort(), 30000);
    try {
      const response = await fetchImpl(API + endpoint, {
        credentials: 'include',
        cache: 'no-store',
        signal: controller.signal
      });
      if ([401, 403].includes(response.status)) throw Object.assign(Error(i18n.t("backend.gamebanana.verificationRequired")), {
        code: 'VERIFY_REQUIRED',
        verifyUrl
      });
      if (response.status === 429) throw Error(i18n.t("backend.gamebanana.rateLimited"));
      if (!response.ok) throw Error(i18n.t("backend.gamebanana.requestFailed", {
        status: response.status
      }));
      if (!(response.headers.get('content-type') || '').includes('json')) throw Object.assign(Error(i18n.t("backend.gamebanana.verificationPage")), {
        code: 'VERIFY_REQUIRED',
        verifyUrl
      });
      return await response.json();
    } catch (error) {
      if (controller.signal.aborted) throw Error(i18n.t("backend.gamebanana.requestTimedOut"));
      throw error;
    } finally {
      clearTimeout(timer);
    }
  }
  function request(endpoint, verifyUrl, ttl = 0) {
    const hit = ttl && cache.get(endpoint);
    if (hit && hit.expires > now()) return hit.value;
    const value = schedule(() => fetchJson(endpoint, verifyUrl));
    if (ttl) {
      cache.set(endpoint, {
        value,
        expires: now() + ttl
      });
      value.catch(() => cache.delete(endpoint));
      while (cache.size > 80) cache.delete(cache.keys().next().value);
    }
    return value;
  }
  function gameOf(gameId) {
    const game = GAMES[gameId];
    if (!game) throw Error(i18n.t("backend.gamebanana.gameSectionMissing"));
    return game;
  }
  const trees = new Map();
  function categories({
    gameId
  } = {}) {
    gameOf(gameId);
    const hit = trees.get(gameId);
    if (hit && hit.expires > now()) return hit.value;
    const value = buildCategories(gameId);
    trees.set(gameId, {
      value,
      expires: now() + CATEGORY_TTL
    });
    value.catch(() => trees.delete(gameId));
    return value;
  }
  async function buildCategories(gameId) {
    const game = gameOf(gameId),
      verifyUrl = `${SITE}/mods/games/${game.banana}`;
    const children = async params => {
      const data = await request('Mod/Categories?' + new URLSearchParams({
        ...params,
        _sSort: 'a_to_z',
        _bShowEmpty: 'false'
      }), verifyUrl, CATEGORY_TTL);
      return Array.isArray(data) ? data.map(categoryItem).filter(Boolean) : [];
    };
    const tree = await children({
      _idGameRow: String(game.banana)
    });
    // Expand the largest branches first, within a small request budget.
    const queue = tree.filter(node => node.childCount > 0).map(node => ({
      node,
      depth: 1
    }));
    for (let budget = 8; queue.length && budget > 0; budget--) {
      queue.sort((a, b) => b.node.count - a.node.count);
      const {
        node,
        depth
      } = queue.shift();
      node.children = await children({
        _idCategoryRow: String(node.id)
      });
      if (depth < 3) queue.push(...node.children.filter(child => child.childCount > 0).map(child => ({
        node: child,
        depth: depth + 1
      })));
    }
    const lookup = key => resolveCharacter(key, gameId);
    const branch = characterBranch(tree, lookup);
    return {
      tree,
      characters: branch ? {
        id: branch.id,
        name: branch.name,
        items: branch.children.map(child => {
          const name = matchCharacter(child.name, lookup);
          return {
            ...child,
            character: name ? {
              name,
              avatar: characterAvatar(name, gameId) || ''
            } : null
          };
        })
      } : null
    };
  }
  function descendants(tree, selected) {
    const node = nodes(tree).find(item => item.id === selected);
    return new Set(node ? nodes([node]).map(item => item.id) : [selected]);
  }
  async function list({
    gameId,
    query = '',
    page = 1,
    cursor = '',
    sort = '',
    category = 0,
    adult = 'hide'
  } = {}) {
    const game = gameOf(gameId);
    page = Math.max(1, Math.min(10000, Math.floor(Number(page) || 1)));
    query = String(query).trim().slice(0, 100);
    adult = ADULT_MODES.includes(adult) ? adult : 'hide';
    category = Number.isSafeInteger(Number(category)) && Number(category) > 0 ? Number(category) : 0;
    // Search cannot be scoped to a category on the site, so its results are filtered here.
    const scope = query && category ? descendants((await categories({
      gameId
    })).tree, category) : null;
    const keep = item => (adult !== 'hide' || !item.adult) && (!scope || item.categoryIds.some(value => scope.has(value)));
    const filtering = adult === 'hide' || !!scope;
    let sitePage = Math.max(1, Math.min(10000, Math.floor(Number(cursor) || page)));
    const items = [];
    let total = 0,
      hidden = 0,
      more = false,
      perPage = PER_PAGE;
    for (let requests = 0; requests < (filtering ? FILL_REQUESTS : 1); requests++) {
      const params = new URLSearchParams({
        _nPage: String(sitePage)
      });
      let endpoint = 'Mod/Index';
      if (query) {
        endpoint = 'Util/Search/Results';
        params.set('_sSearchString', query);
        params.set('_sModelName', 'Mod');
        params.set('_idGameRow', String(game.banana));
        if (SEARCH_ORDERS.includes(sort)) params.set('_sOrder', sort);
      } else {
        params.set('_nPerpage', String(PER_PAGE));
        params.set('_aFilters[Generic_Game]', String(game.banana));
        if (category) params.set('_aFilters[Generic_Category]', String(category));
        if (SORTS.includes(sort)) params.set('_sSort', sort);
      }
      // Not cached: the page's refresh button must reach the site.
      const data = await request(endpoint + '?' + params, `${SITE}/mods/games/${game.banana}`);
      if (!Array.isArray(data._aRecords)) throw Error(i18n.t("backend.gamebanana.listFormatChanged"));
      perPage = Number(data._aMetadata?._nPerpage) || perPage;
      total = Number(data._aMetadata?._nRecordCount) || 0;
      for (const value of data._aRecords) {
        if (Number(value._aGame?._idRow) !== game.banana || value._sModelName !== 'Mod') continue;
        let item;
        try {
          item = normalize(value);
        } catch {
          continue; // Ignore malformed records.
        }
        if (keep(item)) items.push(item);
        else if (adult === 'hide' && item.adult) hidden++;
      }
      const complete = data._aMetadata?._bIsComplete;
      more = typeof complete === 'boolean' ? !complete : sitePage * perPage < total;
      sitePage++;
      if (!more || items.length >= perPage) break;
    }
    return {
      items,
      page,
      total: filtering ? null : total,
      hidden,
      hasMore: more,
      nextUrl: more ? String(sitePage) : ''
    };
  }
  async function getPost(ref = {}) {
    const data = await request(`Mod/${id(ref.id)}/ProfilePage`, `${SITE}/mods/${id(ref.id)}`);
    if (data._bIsPrivate || data._bIsWithheld || data._bIsTrashed) throw Object.assign(Error(i18n.t("backend.gamebanana.entryUnavailable")), {
      code: 'VERIFY_REQUIRED',
      verifyUrl: `${SITE}/mods/${id(ref.id)}`
    });
    const post = normalize(data);
    if (!GAMES[ref.gameId] || post.game !== GAMES[ref.gameId].banana) throw Error(i18n.t("backend.gamebanana.gameMismatch"));
    return {
      post: {
        ...post,
        gameId: ref.gameId
      }
    };
  }
  function pageOf(data, records) {
    return {
      items: records,
      total: Number(data._aMetadata?._nRecordCount) || 0,
      hasMore: data._aMetadata?._bIsComplete === false
    };
  }
  async function updates({
    id: modId,
    page = 1
  } = {}) {
    page = Math.max(1, Math.min(1000, Math.floor(Number(page) || 1)));
    const data = await request(`Mod/${id(modId)}/Updates?` + new URLSearchParams({
      _nPage: String(page),
      _nPerpage: '5'
    }), `${SITE}/mods/${id(modId)}`, LIST_TTL);
    if (!Array.isArray(data?._aRecords)) throw Error(i18n.t("backend.gamebanana.listFormatChanged"));
    return {
      page,
      ...pageOf(data, data._aRecords.flatMap(value => {
        const itemId = Number(value?._idRow);
        if (!Number.isSafeInteger(itemId) || itemId <= 0) return [];
        return [{
          id: String(itemId),
          title: plain(value._sName).slice(0, 200),
          version: plain(value._sVersion).slice(0, 40),
          published: Number(value._tsDateAdded || 0) * 1000,
          changes: (Array.isArray(value._aChangeLog) ? value._aChangeLog : []).filter(entry => entry && typeof entry === 'object').slice(0, 100).map(entry => ({
            category: plain(entry.cat).slice(0, 40),
            text: plain(entry.text).slice(0, 1000)
          })).filter(entry => entry.text),
          ...richText(value._sText)
        }];
      }))
    };
  }
  // Comments of a Mod, or the replies to one comment when `postId` is given.
  async function comments({
    id: modId,
    postId,
    page = 1
  } = {}) {
    page = Math.max(1, Math.min(1000, Math.floor(Number(page) || 1)));
    const owner = postId ? `Post/${id(postId)}/Posts` : `Mod/${id(modId)}/Posts`;
    const data = await request(owner + '?' + new URLSearchParams({
      _nPage: String(page)
    }), `${SITE}/mods/${id(modId)}`, LIST_TTL);
    if (!Array.isArray(data?._aRecords)) throw Error(i18n.t("backend.gamebanana.listFormatChanged"));
    return {
      page,
      ...pageOf(data, data._aRecords.flatMap(value => {
        const itemId = Number(value?._idRow);
        if (!Number.isSafeInteger(itemId) || itemId <= 0) return [];
        return [{
          id: String(itemId),
          author: plain(value._aPoster?._sName).slice(0, 100) || i18n.t("backend.gamebanana.authorUnknown"),
          submitter: Array.isArray(value._aLabels) && value._aLabels.includes('Submitter'),
          pinned: Number(value._iPinLevel) > 0,
          published: Number(value._tsDateAdded || 0) * 1000,
          replies: Number(value._nReplyCount) || 0,
          ...richText(value._sText)
        }];
      }))
    };
  }
  return {
    list,
    getPost,
    categories,
    updates,
    comments
  };
}
module.exports = {
  createGameBananaService,
  normalize,
  richText,
  scanStatus,
  characterKeys,
  matchCharacter,
  SORTS,
  SEARCH_ORDERS
};
