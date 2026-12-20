"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { createHash, randomUUID } = require("node:crypto");
const files = require("./files.cjs");
const { logicalKey } = require("./resource-groups.cjs");
const { imageStories, textureName } = require("../../../shared/arknights-art.mjs");

const EMPTY = { stories: {}, titles: {}, refs: {}, albums: {}, names: {} };
const sections = ["main", "activity", "rogue", "record", "other"];

// One outstanding request per game version. Browsing the library and opening
// details share the same result. The worker is independent of the preview player.
// `tools` names the installed tools: what a newer one reads from the game, an older one's
// catalogue lacks.
function createStoryIndex({ paths, runWorker, cacheDir, tools }) {
  let current;
  // Keep only the current game catalogue. Per-Mod links depend on the
  // library and are joined from the current targets on each request.
  function diskFile(game) {
    if (!cacheDir) return null;
    const file = path.join(cacheDir(), "story-index-v1.json");
    files.assertOutsideGame(file, game.gamePath);
    return file;
  }
  function load(game) {
    try {
      const file = diskFile(game);
      if (!file) return;
      const record = JSON.parse(fs.readFileSync(file, "utf8"));
      if (record.key !== game.key || createHash("sha256").update(record.data).digest("hex") !== record.hash) return;
      return JSON.parse(record.data);
    } catch { /* A missing or incomplete cache is disposable. */ }
  }
  function save(game, value) {
    if (!Object.keys(value.stories).length || !Object.keys(value.refs).length) return;
    let temp;
    try {
      const file = diskFile(game);
      if (!file) return;
      fs.mkdirSync(path.dirname(file), { recursive: true });
      temp = file + "." + randomUUID() + ".tmp";
      const data = JSON.stringify(value);
      const hash = createHash("sha256").update(data).digest("hex");
      fs.writeFileSync(temp, JSON.stringify({ key: game.key, hash, data }), { flag: "wx" });
      fs.renameSync(temp, file);
    } catch {
      if (temp) try { fs.unlinkSync(temp); } catch { /* Already renamed or unavailable. */ }
    }
  }
  function version() {
    const { gamePath } = paths();
    if (!gamePath || !fs.existsSync(gamePath)) return null;
    const stamps = ["PersistentData/Bundles", "StreamingAssets/AB/Windows"].map(dir => {
      const file = path.join(path.dirname(gamePath), "Arknights_Data", dir, "hot_update_list.json");
      const stat = fs.statSync(file, { bigint: true, throwIfNoEntry: false });
      return stat && [stat.ino, stat.size, stat.mtimeNs, stat.ctimeNs].join("/");
    });
    const key = createHash("sha256").update(JSON.stringify([gamePath.toLowerCase(), ...stamps, tools?.() || ""])).digest("hex").slice(0, 20);
    return { gamePath, key };
  }
  function snapshot() {
    const key = version()?.key || "";
    return { key, index: current?.key === key ? current.value : undefined };
  }
  function read() {
    const game = version();
    if (!game) return Promise.resolve(EMPTY);
    if (current?.key === game.key) return current.promise;
    const entry = current = { key: game.key, value: load(game) };
    if (entry.value) {
      entry.promise = Promise.resolve(entry.value);
      return entry.promise;
    }
    entry.promise = Promise.resolve().then(() => runWorker({ action: "story-image-titles", gamePath: game.gamePath })).then(reply => {
      if (entry !== current || version()?.key !== game.key) return EMPTY;
      // A pre-index worker can still supply its legacy title counts.
      entry.value = { stories: reply.stories || {}, refs: reply.refs || {}, albums: reply.albums || {}, titles: reply.titles || {}, names: reply.names || {} };
      save(game, entry.value);
      return entry.value;
    }).catch(() => {
      if (entry === current) current = undefined;
      return EMPTY;
    });
    return entry.promise;
  }
  return { snapshot, read };
}

function compare(stories, a, b) {
  const left = stories[a], right = stories[b];
  return sections.indexOf(left.kind) - sections.indexOf(right.kind) || left.order - right.order || a.localeCompare(b);
}

// The PC converter binds a texture as <bundle>__texture_<Unity name>.png.
// Verify it within the actual PC album. Keep the entire image name, including
// variant numbers. Never use an Android object ID or the majority title of an AB.
function storyRef(index, key, targets) {
  const bundle = logicalKey(key);
  const images = index.albums[bundle];
  if (!images || !targets?.length) return index.refs[bundle] || { storyIds: [] };
  const storyIds = new Set();
  for (const target of targets) {
    for (const id of imageStories(images, target)) if (Object.hasOwn(index.stories, id)) storyIds.add(id);
  }
  return { storyIds: [...storyIds].sort((a, b) => compare(index.stories, a, b)) };
}

function subjectRefs(index, { subjects, bundles }) {
  const refs = {};
  const targets = new Map();
  for (const group of bundles || []) {
    const key = logicalKey(group.bundle || group.key);
    if (!index.albums[key]) continue;
    if (!targets.has(key)) targets.set(key, []);
    for (const target of group.targets || []) targets.get(key).push(target);
  }
  for (const subject of subjects) {
    if (subject.category !== "story" && subject.category !== "cg") continue;
    refs[subject.key] = storyRef(index, subject.key, targets.get(logicalKey(subject.key)));
  }
  return refs;
}

function catalogue(index, folders) {
  const modRefs = {};
  for (const [id, folder] of folders) {
    const refs = subjectRefs(index, folder);
    if (Object.keys(refs).length) modRefs[id] = refs;
  }
  return { stories: index.stories, titles: index.titles, refs: index.refs, albums: index.albums, names: index.names || {}, modRefs };
}

// A single atlas can contain pictures from several chapters. Expose just the
// names that a Mod actually supplies, even before the story catalogue arrives.
function listedBundle({ targets, ...group }) {
  if (targets?.length && /^avg\/(?:imgs?|images|bg|backgrounds)\//.test(group.bundle || group.key)) {
    group.pictures = [...new Set(targets.map(target => textureName(target).replace(/(?:\[alph[ae]\]|_alpha)$/, "")))];
  }
  return group;
}

module.exports = { createStoryIndex, storyRef, subjectRefs, catalogue, listedBundle };
