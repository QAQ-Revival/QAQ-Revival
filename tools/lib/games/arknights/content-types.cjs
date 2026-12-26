"use strict";

const path = require("node:path");

const CONTENT_TYPE_ORDER = [
  "baseIllustration", "skinIllustration", "illustration", "dynamic",
  "baseChibi", "skinChibi", "chibi", "storyPortrait", "avatar", "portrait",
  "cg", "background", "voice", "music", "sound", "effect", "enemy",
  "summon", "battleObject", "namecard", "ui", "map", "video", "other",
];
const cleanPath = value => String(value || "").replace(/\\/g, "/").toLowerCase();
const stemOf = value => value.replace(/\.(?:png|skel|atlas|json)(?:\.txt)?$/, "").replace(/\[(?:alpha|alphe)\]$|_alpha$/, "").replace(/__(?:page|atlas)\d+$/, "");

function typedResources(resources, classifyAppearance) {
  const records = resources.map(resource => {
    const bundle = cleanPath(resource.bundle);
    const relative = cleanPath(resource.relative || resource.resource);
    const name = path.posix.basename(cleanPath(resource.resource));
    return { ...resource, bundle, name, location: bundle || relative, group: bundle || path.posix.dirname(relative), stem: stemOf(name) };
  });
  const skeletons = new Set(records.filter(record => /\.(?:skel|atlas)(?:\.txt)?$/.test(record.name)).map(record => `${record.group}/${record.stem}`));
  function appearanceType(record, kind) {
    const scope = classifyAppearance(record);
    if (scope === "base") return `base${kind}`;
    if (scope.startsWith("skin:") || /(?:char_\d+_[a-z0-9]+|token_\d+_[a-z0-9_]+)_[a-z][a-z0-9]*[#@_]\d+/.test(record.name)) return `skin${kind}`;
    return kind.toLowerCase();
  }
  function classify(record) {
    const { name, location, stem } = record;
    const texture = name.split("__texture_").at(-1);
    if (/\.(?:ini|json|txt)$/.test(name) && !record.bundle && !/^(?:(?:sp_|entry_)?dyn_|illust_|front_|back_|build_)/.test(name)) return null;
    // Bundle locations take precedence over names of individual textures.
    if (/(?:^|\/)avg\/characters\//.test(location)) return "storyPortrait";
    if (/(?:^|\/)avg\/(?:bg|backgrounds)\//.test(location)) return "background";
    if (/(?:^|\/)avg\/(?:imgs|images)\//.test(location)) return /^bg_/.test(texture) ? "background" : "cg";
    if (/\.(?:mp4|webm|usm|avi)$/.test(name)) return "video";
    const audio = /\.(?:wav|ogg|mp3|flac)$/.test(name) || /(?:^|\/)(?:audio|voice(?:_[a-z]+)?|music|bgm)\//.test(location);
    if (audio) {
      if (/(?:^|\/)(?:music|bgm)(?:\/|[_.])/.test(location) || /^(?:music|bgm)_/.test(name)) return "music";
      if (/(?:^|\/)voice(?:_[a-z]+)?\//.test(location)) return "voice";
      if (/(?:^|\/)audio\//.test(location) || /^(?:sfx|se|sound)_/.test(name)) return "sound";
      return "voice";
    }
    // Ignore metadata and instructions. Recognize Spine text/JSON only when
    // it names a model or has an explicit binding to a game bundle.
    if (!/\.(?:png|skel|atlas|ab|bundle|unity3d)$/.test(name) &&
        !(/\.(?:json|txt)$/.test(name) && (record.bundle || /^(?:(?:sp_|entry_)?dyn_|illust_|front_|back_|build_)/.test(name)))) return null;
    // A portrait's effect/background textures are part of that portrait, not
    // separate background or VFX replacements.
    if (/(?:^|\/)arts\/dynchars\/effect/.test(location)) return "effect";
    if (/^(?:(?:sp_|entry_)?dyn_(?:illust|portrait|entrance)_)/.test(name)) return "dynamic";
    if (/(?:^|\/)arts\/dynchars\//.test(location)) return "dynamic";
    if (/^avg_(?:npc_\d+(?:_|\.|$)|(?:char_)?\d+_[a-z][a-z0-9]*_)/.test(name)) return "storyPortrait";
    if (/(?:^|\/)arts\/charavatars\//.test(location) || /^charavatars_/.test(name)) return "avatar";
    if (/(?:^|\/)arts\/charportraits\//.test(location) || /^charportraits_/.test(name)) return "portrait";
    if (/(?:^|\/)arts\/ui\/namecardskin\//.test(location)) return "namecard";
    if (/(?:^|\/)(?:arts\/ui|ui|activity|spritepack)\//.test(location)) return "ui";
    if (/(?:^|\/)(?:arts|battle)\/maps\//.test(location)) return "map";
    if (/(?:^|\/)(?:avg\/effects|battle\/prefabs\/effects|refs\/fx)\//.test(location) || /^(?:fx_|effect_)/.test(name)) return "effect";
    if (/(?:^|\/)battle\/prefabs\/enemies\//.test(location) || /^(?:(?:front|back)_)?enemy_/.test(name)) return "enemy";
    if (/^(?:(?:front|back|build)_)?token_/.test(name) || /\/\[uc\]tokens\.ab$/.test(location)) return "summon";
    if (/^(?:(?:front|back|build)_)?trap_/.test(name)) return "battleObject";
    if (/^(?:bg|background)_/.test(name)) return "background";
    if (/^(?:cg_|avg_\d+_\d+)/.test(name)) return "cg";
    if (/(?:^|\/)chararts\//.test(location) && /\.ab$/.test(name)) return "baseIllustration";
    if (/(?:^|\/)skinpack\//.test(location) && /\.ab$/.test(name)) return "skinIllustration";
    if (/(?:^|\/)(?:charpack|npcpack)\//.test(location)) return "chibi";
    if (/^(char_\d+_[a-z0-9]+)__texture_\1(?:[_@][a-z0-9]+[#_]\d+)?\.png$/.test(name) && /^(?:chararts|skinpack)\//.test(location)) return appearanceType(record, "Chibi");
    if (/^(?:front|back|build)_char_/.test(name)) return appearanceType(record, "Chibi");
    if (/^(?:sp_)?illust_char_/.test(name)) return appearanceType(record, "Illustration");
    if (/^char_\d+_[a-z0-9]+/.test(name) && !name.includes("__texture_") && /\.(?:png|skel|atlas|json)(?:\.txt)?$/.test(name)) {
      return appearanceType(record, skeletons.has(`${record.group}/${stem}`) ? "Chibi" : "Illustration");
    }
    return "other";
  }
  for (const record of records) record.type = classify(record);
  return records;
}

function classifyContentTypes(resources, classifyAppearance) {
  const groups = new Map();
  let unknownLooseResource = false;
  for (const record of typedResources(resources, classifyAppearance)) {
    const { type } = record;
    if (!type) continue;
    if (type === "other" && !record.bundle && !/__(?:texture|page|atlas)/.test(record.name)) unknownLooseResource = true;
    const types = groups.get(record.group) || new Set();
    types.add(type);
    groups.set(record.group, types);
  }
  const found = new Set();
  for (const types of groups.values()) {
    // Generic atlas/material textures in a classified bundle support its
    // named resources; they should not add an "other" chip to every Mod.
    if (types.size > 1) types.delete("other");
    for (const type of types) found.add(type);
  }
  if (unknownLooseResource) found.add("other");
  return CONTENT_TYPE_ORDER.filter(type => found.has(type));
}

// A subject is a game bundle. Several PC resources (including CG and background
// textures) can belong to it. Loose files without a binding keep their own name.
function logicalBundle(record) {
  let bundle = record.bundle;
  if (!bundle && /\.(?:ab|bundle|unity3d)$/.test(record.name)) {
    bundle = record.location.match(/(?:^|\/)((?:avg|arts|chararts|skinpack|charpack|npcpack|audio|ui|spritepack|activity|battle|refs)\/.+)$/)?.[1] || record.name;
  }
  return bundle.replace(/\.[a-f0-9]{6}(?=\.ab$)/, "");
}

function subjectCategory(bundle, type) {
  if (bundle.startsWith("avg/characters/")) return "story";
  if (/^avg\/(?:imgs|images|bg|backgrounds)\//.test(bundle)) return "cg";
  if (bundle.startsWith("arts/dynchars/effect")) return "other";
  if (/^(?:chararts|skinpack|arts\/dynchars)\//.test(bundle)) return "operators";
  if (/^char_\d+_[a-z0-9]+(?:_[^/]*)?\.ab$/.test(bundle)) return "operators";
  if (bundle.startsWith("audio/")) return bundle.includes("/voice") ? "operators" : "audio";
  if (/^(?:arts\/(?:ui|charavatars|charportraits)|ui|spritepack|activity)\//.test(bundle)) return "interface";
  if (/^(?:avg|charpack|npcpack|battle|refs)\//.test(bundle)) return "other";
  if (type === "storyPortrait") return "story";
  if (type === "cg" || type === "background") return "cg";
  if (type === "music" || type === "sound") return "audio";
  if (["ui", "namecard", "avatar", "portrait"].includes(type)) return "interface";
  if (["baseIllustration", "skinIllustration", "illustration", "dynamic", "voice", "chibi"].includes(type)) return "operators";
  return "other";
}

function classifySubjects(resources, hasOperator) {
  const subjects = new Map();
  for (const record of typedResources(resources, () => "")) {
    if (!record.type) continue;
    const bundle = logicalBundle(record);
    const key = bundle || "?" + record.name;
    if (subjects.has(key)) continue;
    const category = subjectCategory(bundle, record.type);
    subjects.set(key, { key, category: category === "operators" && !hasOperator ? "other" : category });
  }
  return [...subjects.values()];
}

module.exports = { CONTENT_TYPE_ORDER, classifyContentTypes, classifySubjects };
