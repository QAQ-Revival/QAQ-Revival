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
  namecards: { category: "namecards", prefix: "arts/ui/namecardskin/", match: /^arts\/ui\/namecardskin\/(?:\[uc\])?nc_[^/]+\.ab$/ },
  themes: { category: "interface", prefix: "arts/ui/hometheme/", match: /^arts\/ui\/hometheme\/(?:\[uc\])?tm_[^/]+\.ab$/ },
  homeBackgrounds: { category: "interface", prefix: "arts/ui/homebackground/", match: /^arts\/ui\/homebackground\/wrapper\/[^/]+\.ab$/ },
  music: { category: "audio", prefix: "audio/sound_beta_2/music/", match: /\.ab$/, audio: true },
  sounds: { category: "audio", prefix: "audio/", match: /^audio\/(?:custom_se\/|sound_beta_2\/(?!music\/|voice))/, audio: true,
    sections: ["storySounds", "operatorSounds", "enemySounds", "activitySounds", "generalSounds"], sectionOf: soundKind },
};

export const listedIn = category => Object.keys(LISTED).filter(id => category === "all" || LISTED[id].category === category);
