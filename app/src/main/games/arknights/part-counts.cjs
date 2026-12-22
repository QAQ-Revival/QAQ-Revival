"use strict";

const path = require("node:path");
const layout = require("./layout.cjs");

// Keep version counts for filtering and the library total. One effective
// version occupies one part, even when it supplies multiple texture pages.
function count(keys, versions) {
  const all = new Set(keys), enabled = new Set();
  for (const { key, active } of versions) {
    if (!key) continue;
    all.add(key);
    if (active && !key.startsWith("?") && !key.startsWith("audio/")) enabled.add(key);
  }
  return { partCount: all.size, enabledPartCount: enabled.size };
}

function roster(library, listings, originals) {
  const store = require("../../mods/store.cjs");
  const byOwner = new Map(store.sql("SELECT owner,value FROM preferences WHERE field='arknights-part'").all()
    .map(row => [row.owner, row.value]));
  const stories = new Map();
  const local = new Map();
  for (const [root, list] of listings) {
    const entries = [];
    for (const version of list) {
      if (!version.modName || !version.path) continue;
      const name = layout.partLabel(version.modName);
      const key = byOwner.get(store.owner(version.path)) || "?" + name;
      const part = { key, active: version.enabled };
      entries.push(part);
      const match = /^avg\/characters\/(?:avg(?:new)?|char)_(\d+_[a-z0-9]+)_\d+\.ab$/.exec(key);
      if (match) {
        const id = "char_" + match[1];
        if (!stories.has(id)) stories.set(id, []);
        stories.get(id).push(part);
      }
    }
    local.set(root, entries);
  }
  return (entry, aliases) => {
    if (path.dirname(entry.characterRootPath) !== layout.operatorBase(library)) return {};
    const ids = [...new Set(aliases.flatMap(alias => String(alias).toLowerCase().match(/char_\d+_[a-z0-9]+/g) || []))];
    const originalParts = [...new Set(ids.flatMap(id => originals[id] || []))];
    return { ...count(originalParts,
      [...local.get(entry.characterRootPath) || [], ...ids.flatMap(id => stories.get(id) || [])]), originalParts };
  };
}

module.exports = { count, roster };
