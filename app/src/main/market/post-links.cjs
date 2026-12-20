"use strict";

const crypto = require("node:crypto");
const { publicPage } = require("../mods/source-links.cjs");

// Keep the original download link and its provenance together in the main process.
// The renderer selects an opaque handle, never a share URL, key fragment or source override.
function createPostLinks() {
  const links = new Map();
  const external = new Map();
  function resolveExternal(token, source, gameId) {
    const link = external.get(token);
    return link && link.source === source && link.gameId === gameId ? link : null;
  }
  function present(source, post) {
    const sourceUrl = publicPage(post.url, source);
    const megaLinks = (post.megaLinks || []).map(({ url, type, needsKey, needsPassword }) => {
      const token = crypto.randomUUID();
      links.set(token, { url, sourceUrl });
      if (links.size > 4096) links.delete(links.keys().next().value);
      return { token, type, needsKey, needsPassword };
    });
    const files = [post.file, ...(post.attachments || [])].filter(Boolean);
    const ids = new Map();
    for (const file of files) {
      const id = attachmentId(file);
      if (!ids.has(id)) ids.set(id, new Set());
      ids.get(id).add(file.url);
    }
    const attachment = file => {
      if (!file || file.isImage || file.thumbnail) return file;
      const { url, ...details } = file;
      const id = attachmentId(file);
      // A collision at presentation time stays ambiguous even if a later response omits one.
      return { ...details, name: publicText(file.name), path: ids.get(id).size > 1 ? "ambiguous:" + id : id };
    };
    const result = { ...post, megaLinks };
    if (sourceUrl) {
      result.url = sourceUrl;
      if (post.id === post.url) result.id = sourceUrl;
    }
    for (const key of ["url", "id", "user", "authorUrl", "thumbnail", "safeThumbnail"]) {
      if (result[key] && publicText(result[key]) !== result[key]) result[key] = "";
    }
    if (post.creator) result.creator = { ...post.creator, url: publicText(post.creator.url), id: publicText(post.creator.id) };
    if (post.images) result.images = post.images.filter(image => publicText(image.url) === image.url);
    const hidden = new Map();
    if (post.title) result.title = publicText(post.title);
    if (post.content) result.content = publicText(post.content, url => hidden.set(url, false));
    if (post.links) result.links = post.links.filter(link => publicText(link.url, url => hidden.set(url, true)) === link.url)
      .map(link => ({ ...link, label: publicText(link.label) }));
    // Parsed site links are checked again against that site's existing allowed-link set on
    // open. For plain text and external-only providers, offer the original post instead.
    const actions = [];
    for (const [url, parsed] of hidden) {
      const target = new URL(url);
      if (parsed && post.gameId && target.protocol === "https:" && !target.username && !target.password && !target.port) {
        const token = "post-link:" + crypto.randomUUID();
        external.set(token, { source, gameId: post.gameId, url, sourceUrl });
        if (external.size > 2000) external.delete(external.keys().next().value);
        actions.push({ token, host: target.hostname });
      } else if (sourceUrl && !actions.some(item => item.original)) {
        actions.push({ original: true, host: target.hostname });
      }
    }
    if (actions.length) result.privateLinks = actions;
    if (post.file) result.file = attachment(post.file);
    if (post.attachments) result.attachments = post.attachments.map(attachment);
    return result;
  }
  function response(source, result) {
    if (result.post) return { ...result, post: present(source, result.post) };
    if (result.items) return { ...result, items: result.items.map(post => present(source, post)) };
    return result;
  }
  return { response, resolve: token => links.get(token), resolveExternal };
}

// GameBanana already uses its file ID and the archives use provider-relative paths.
// HTML sites use a full URL. Drop only transient signing parameters, retaining the exact
// origin, path and resource selectors such as attachment.php?id=7.
const SIGNING = /^(?:x-amz-.+|x-goog-.+|signature|sign|sig|token|access_token|auth|auth_key|ticket|expires?|expiry|timestamp|policy|key-pair-id|key|hdnts|hmac|nonce|password|pwd)$/i;
function attachmentId(file) {
  const value = file.path;
  if (typeof value !== "string" || !/^https?:\/\//i.test(value)) return value;
  const url = new URL(value);
  const selectors = [...url.searchParams].filter(([key]) => !SIGNING.test(key)).sort();
  const stableId = file.id != null && /^[\w-]{1,128}$/.test(String(file.id)) ? String(file.id) : "";
  const identity = stableId ? [url.origin, stableId] : [url.origin, url.pathname, selectors];
  return "file:" + crypto.createHash("sha256").update(JSON.stringify(identity)).digest("hex");
}
const MEGA = /(?:^|\.)mega\.(?:nz|co\.nz|io)$/i;
const PRIVATE = /(?:^|\.)(?:pan\.baidu\.com|pan\.quark\.cn|drive\.google\.com|dropbox\.com|1drv\.ms|onedrive\.live\.com|aliyundrive\.com|alipan\.com|mediafire\.com)$/i;
function publicText(value, onHidden) {
  if (typeof value !== "string") return value;
  return value.replace(/(?:https?:\/\/|mega:\/\/|(?:www\.)?mega\.(?:nz|co\.nz|io)\/)[^\s<>"'，。；）)\]]+/gi, raw => {
    if (!/^https?:/i.test(raw)) return "[…]";
    try {
      const url = new URL(raw.replace(/&amp;/gi, "&"));
      if (MEGA.test(url.hostname)) return "[…]";
      if (url.username || url.password || PRIVATE.test(url.hostname) || [...url.searchParams.keys()].some(key => SIGNING.test(key))) {
        onHidden?.(url.href);
        return "[…]";
      }
      return raw;
    } catch { return "[…]"; }
  })
    .replace(/\s+href=(["'])\[…\]\1/gi, "");
}

module.exports = { createPostLinks, attachmentId, publicText };
