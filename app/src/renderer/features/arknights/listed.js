import { t } from "../../../shared/i18n/index.mjs";

// The kinds of thing whose every object is one bundle of the game, so that a page can list all of
// them whether or not a Mod holds one: where the game keeps them, which files of that folder are
// such objects, the category page they are listed on, and for sounds the kind each one is.
function soundKind(key) {
  if (/\/avg_se_/.test(key)) return "storySounds";
  if (/\/(?:enmy_|enemy\/)/.test(key)) return "enemySounds";
  if (/\/player\//.test(key)) return "operatorSounds";
  return key.startsWith("audio/custom_se/") ? "activitySounds" : "generalSounds";
}

export const LISTED = {
  other: { category: "other" },
  namecards: { category: "namecards", prefix: "arts/ui/namecardskin/", match: /^arts\/ui\/namecardskin\/(?:\[uc\])?nc_[^/]+\.ab$/ },
  themes: { category: "interface", prefix: "arts/ui/hometheme/", match: /^arts\/ui\/hometheme\/(?:\[uc\])?tm_[^/]+\.ab$/ },
  homeBackgrounds: { category: "interface", prefix: "arts/ui/homebackground/", match: /^arts\/ui\/homebackground\/wrapper\/[^/]+\.ab$/ },
  music: { category: "audio", prefix: "audio/sound_beta_2/music/", match: /\.ab$/, audio: true },
  sounds: { category: "audio", prefix: "audio/", match: /^audio\/(?:custom_se\/|sound_beta_2\/(?!music\/|voice))/, audio: true,
    sections: ["storySounds", "operatorSounds", "enemySounds", "activitySounds", "generalSounds"], sectionOf: soundKind },
};

// A dedicated item follows the logical AB. A pack shared by multiple objects
// keeps one switch and is searchable by its members, never by a guessed split.
export const OTHER_SECTIONS = ["summons","devices","enemies","characters","battle","effects","enemyEffects","stageProps","maps","mainScenes","eventScenes","rogueScenes","memoryScenes","sandboxScenes","lighting","furniture","baseRooms","shop","events","storyEffects","storyAssets","loading","guide","items","icons","sprites","shaders","common","misc"];

export function otherSection(key) {
  if (/^(?:chararts|skinpack)\/(?:\[uc\])?token_|\/\[uc\]tokens\.ab$/.test(key)) return "summons";
  if (/(?:^|\/)(?:\[uc\])?trap_|\/trap\//.test(key)) return "devices";
  if (/^pkgrps\/btl_pfb_fx_enemy/.test(key)) return "enemyEffects";
  if (/^battle\/(?:enm_pfb|prefabs\/enemies)|\/enemy_\d/.test(key)) return "enemies";
  if (/^scenes\//.test(key)) {
    if (key.endsWith("/lightingdata.ab") || key.includes("/lightingsettings")) return "lighting";
    if (key.startsWith("scenes/activities/")) return "eventScenes";
    if (key.startsWith("scenes/obt/roguelike/")) return "rogueScenes";
    if (key.startsWith("scenes/obt/memory/")) return "memoryScenes";
    if (key.startsWith("scenes/obt/sandbox/")) return "sandboxScenes";
    return "mainScenes";
  }
  if (/^(?:building\/diy|arts\/shop\/furngroup)\/|^spritepack\/fur_/.test(key)) return "furniture";
  if (/^(?:arts\/)?building\//.test(key)) return "baseRooms";
  if (/^arts\/(?:shop|.*gacha)/.test(key)) return "shop";
  if (key.startsWith("arts/maps/") || key.includes("maptestassets")) return "maps";
  if (key === "arts/rglktopic.ab") return "rogueScenes";
  if (/^(?:activity|retro|arkvent|akvt|crisisv2longterm)\//.test(key)) return "events";
  if (/^avg\/(?:effects|fx)\//.test(key)) return "storyEffects";
  if (/^(?:arts\/)?avg\/|^cutin\//.test(key)) return "storyAssets";
  if (/^arts\/loading/.test(key)) return "loading";
  if (key.startsWith("arts/guidebook")) return "guide";
  if (/^arts\/(?:items\/|ui_item_icons_)/.test(key)) return "items";
  if (/^arts\/(?:camplogo|enemies|skills|teamicon|dynavatars|misc)\/|^arts\/(?:dynavatars_|.*_hub\.ab)/.test(key)) return "icons";
  if (key.startsWith("battle/prefabs/levelprefabs/")) return "stageProps";
  if (/^pkgrps\/.*fx_|\/(?:effects?|fx)[_/.]/.test(key)) return "effects";
  if (/^(?:chararts|skinpack|charpack|npcpack|arts\/dynchars)\//.test(key)) return "characters";
  if (/^(?:battle|pkgrps)\//.test(key)) return "battle";
  if (key.startsWith("spritepack/")) return "sprites";
  if (/^(?:shaders|graphics)\/|shaders\.ab$|_shader_/.test(key)) return "shaders";
  if (/^(?:refs|prefabs|config)\//.test(key) || key.includes("common") || key.endsWith("lipsync.ab")) return "common";
  return "misc";
}

export function fileCategory(key, fallback, refs) {
  // Raw imports can be filed as characters/avg_….ab without an avg/ prefix.
  // Honour their detected type even before the PC conversion has a binding.
  if (fallback === "story" || fallback === "cg") return "story";
  if (LISTED.namecards.match.test(key)) return "namecards";
  if (key.startsWith("audio/")) return "audio";
  if (/^(?:ui\/|arts\/(?:ui|charportraits|charavatars)\/|spritepack\/(?:ui_|char_))/.test(key)) return "interface";
  if (/^(?:skinpack|chararts|arts\/dynchars)\/char_\d+_/.test(key)) return fallback === "other" ? "other" : "operators";
  if (/^avg\/(?:characters|images|imgs|bg|backgrounds)\//.test(key)) {
    return (fallback === "cg" || fallback === "story" || refs?.[key]?.storyIds?.length) ? "story" : "other";
  }
  if (key.startsWith("?") && fallback && fallback !== "operators") return fallback === "cg" ? "story" : fallback;
  return "other";
}

// The game's own name of a thing a Mod replaces, from its tables: a name card, a theme and a
// background by its file, a piece of music by where it is kept, a summon, device or enemy by its
// id. Empty where the game names none.
export function listedName(names, key) {
  if (!names || !key) return "";
  const path = key.toLowerCase().replace(/\.[a-f0-9]{6}(?=\.ab$)/, "").replace(/\.ab$/, "");
  if (LISTED.music.match.test(key) && path.startsWith(LISTED.music.prefix)) return names.music?.[path] || names.music?.[path.replace(/_(?:intro|loop)$/, "")] || "";
  const stem = path.split("/").at(-1).replace(/^\[[a-z]+\]/, "");
  for (const id of ["namecards", "themes", "homeBackgrounds"]) if (LISTED[id].match.test(path + ".ab")) return names[id]?.[stem] || "";
  const pack = /(?:^|\/)(?:btl_pfb_tokens|enm_pfb|trap)_(\d+)$/.exec(path);
  if (pack && names.members?.[path + ".ab"]?.length > 1)
    return t("arknights.categories.resourcePack", { number: Number(pack[1]) + 1 });
  const name = names.bundles?.[path + ".ab"];
  if (stem === "lightingdata") return (name || path.split("/").at(-2)) + " · " + t("arknights.categories.groups.lighting");
  if (name) {
    const voice = path.match(/\/voice(?:_(\w+))?\//);
    if (voice) return name + " · " + (voice[1]?.toUpperCase() || "JP");
    return name;
  }
  if (/^(?:token|trap)_/.test(stem)) return names.tokens?.[stem] || "";
  if (/^enemy_\d/.test(stem)) return names.enemies?.[stem] || "";
  if (/^char_\d+_[a-z0-9]+$/.test(stem)) return names.operators?.[stem]?.name || "";
  return "";
}

// Translate only identifiers verified by this Mod's own resource bindings.
// The original name remains the filesystem, preset and switch identity.
export function withResourceNames(mod, names) {
  if (!names) return mod;
  const scope = mod.arknightsScope || mod;
  const bundles = scope.bundles || [];
  const title = mod.displayName || mod.importDisplayName || mod.modName || mod.name;
  let display = title;
  const canName = title && !mod.customDisplayName && (!mod.displayName || mod.name === mod.displayName);
  const parts = canName && title.match(/^(.*·\s*)?(?:\[uc\])?([^·]+?)( \(\d+\))?$/i);
  function resolve(key) {
    const name = listedName(names, key);
    if (name && parts) {
      const stem = key.split("/").at(-1).replace(/(?:\.[a-f0-9]{6})?\.ab$/i, "").replace(/^\[[a-z]+\]/i, "");
      // Generated split titles include a translated prefix and sometimes a copy number.
      if (parts[2].trim().toLowerCase() === stem.toLowerCase()) {
        display = (parts[1] || "") + name + (parts[3] || "");
      }
    }
    return name;
  }
  let named;
  for (const [i, bundle] of bundles.entries()) {
    if (bundle.kind && bundle.kind !== "bundle") continue;
    const name = resolve(bundle.bundle || bundle.key);
    if (name) {
      named ||= bundles.slice();
      named[i] = { ...bundle, resourceName: name };
    }
  }
  if (canName && display === title) for (const subject of mod.subjects || []) resolve(subject.key);
  if (!named && display === title) return mod;
  return { ...mod, ...(display !== title && { displayName: display }),
    ...(named && (mod.arknightsScope ? { arknightsScope: { ...scope, bundles: named } } : { bundles: named })) };
}

export const listedIn = category => Object.keys(LISTED).filter(id => category === "all" || LISTED[id].category === category);
