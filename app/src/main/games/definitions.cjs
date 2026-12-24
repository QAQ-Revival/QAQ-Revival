"use strict";

const i18n = require("../../shared/i18n/core.cjs");
const { profiles } = require("../system/diagnostic-capabilities.cjs");
const WUWA_FIX_GAME_ID = "wuthering-waves";
// A game's Mod loaders, in the order the interface lists them. Filters, counts and launch modes come from here.
// A game with several switches each of them on and off; a launch loads those that are on.
// - primary: a loader that owns the game's Mod folder and is started by the game's own launch. A game may declare
//   several; the game configuration's primaryLoader names the current one, the others are parked (see
//   currentPrimaryLoader and mods/loaders.cjs). Without dataRoot its Mods are the game's modFolderPath.
// - dataRoot: the loader keeps its Mods in data/<dataRoot>/Mods/<character>/<Mod>. One that is not primary has a
//   service registered under the same id in mods/loaders.cjs.
// - modState: how a Mod of it is told apart and switched off. "folder-prefix" renames the Mod's folder,
//   "marker-file" renames the file that makes a folder a Mod (the first suffix is the one written).
// - capabilities: local requirements and associated packages used by both diagnostic surfaces.
const folderLoader = (id, label) => ({ id, label, capabilities: profiles[id], primary: true, modState: { kind: "folder-prefix", prefix: "DISABLED_" } });
const BUILTIN_GAMES = [{
  id: "arknights",
  name: "明日方舟",
  shortName: "明日方舟",
  description: i18n.t("arknights.description"),
  imageFile: "arknights.png",
  iconUrl: "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/61/7f/6d/617f6d74-5328-fd8c-6df4-0b709977abb9/AppIcon-0-0-1x_U007emarketing-0-8-0-85-220.png/128x128bb.jpg",
  defaultLaunchMode: "ARKNIGHTS",
  supportedLaunchModes: ["ARKNIGHTS"],
  loaders: [folderLoader("arknights", "QAQR Arknights Loader")],
  modLoaderLabel: "QAQR Arknights Loader",
  executableHint: "Arknights.exe",
  marketGameId: "arknights"
}, {
  id: "genshin-impact",
  name: "原神",
  shortName: "原神",
  description: i18n.t("backend.games.definitions.genshinDescription"),
  imageFile: "原神.png",
  iconUrl: "https://launcher-webstatic.mihoyo.com/launcher-public/2025/10/14/9ebf1bc5af2d83ca5fca21adb49cf341_1713549758249501746.png",
  iconFallbacks: ["https://is1-ssl.mzstatic.com/image/thumb/Purple211/v4/bf/ab/ae/bfabaee8-79c9-c80e-8cea-0aeb5a8f898d/AppIcon-0-0-1x_U007epad-0-1-85-220.png/128x128bb.jpg"],
  defaultLaunchMode: "GIMI",
  supportedLaunchModes: ["GIMI", "XXMI"],
  loaders: [folderLoader("gimi", "GIMI")],
  modLoaderLabel: i18n.t("backend.games.definitions.gimiLoader"),
  executableHint: "YuanShen.exe / GenshinImpact.exe",
  marketGameId: "genshin-impact"
}, {
  id: "endfield",
  name: "明日方舟终末地",
  shortName: "终末地",
  description: i18n.t("backend.games.definitions.endfieldDescription"),
  imageFile: "明日方舟终末地.png",
  iconUrl: "https://is1-ssl.mzstatic.com/image/thumb/Purple211/v4/27/37/a1/2737a1b0-5428-64a6-0c4e-6fb34fc02e05/AppIcon-0-0-1x_U007emarketing-0-8-0-85-220.png/128x128bb.jpg",
  defaultLaunchMode: "EFMI",
  supportedLaunchModes: ["EFMI", "XXMI"],
  loaders: [{ ...folderLoader("efmr", "EFMR"), dataRoot: "EFMR" }, folderLoader("efmi", "EFMI"), {
    id: "eff",
    label: "EFF",
    capabilities: profiles.eff,
    dataRoot: "EFF",
    modState: { kind: "marker-file", file: "mod.ini", disabledSuffixes: [".effmm-disabled", ".disable"] }
  }],
  modLoaderLabel: i18n.t("backend.games.definitions.efmiLoader"),
  executableHint: "Endfield.exe",
  marketGameId: "endfield"
}, {
  id: "zzz",
  name: "绝区零",
  shortName: "绝区零",
  description: i18n.t("backend.games.definitions.zzzDescription"),
  imageFile: "绝区零.png",
  iconUrl: "https://launcher-webstatic.mihoyo.com/launcher-public/2026/09/02/894b89b5aaea805f6420156c7c07a1a3_1073444568422177775.png",
  iconFallbacks: ["https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/96/68/b9/9668b943-f1f8-8a86-57b0-978e1527b35f/AppIcon-0-0-1x_U007emarketing-0-8-0-85-220.png/128x128bb.jpg"],
  defaultLaunchMode: "ZZMI",
  supportedLaunchModes: ["ZZMI", "XXMI"],
  loaders: [folderLoader("zzmi", "ZZMI")],
  modLoaderLabel: i18n.t("backend.games.definitions.zzmiLoader"),
  executableHint: "ZenlessZoneZero.exe",
  marketGameId: "zzz"
}, {
  id: "wuthering-waves",
  name: "鸣潮",
  shortName: "鸣潮",
  description: i18n.t("backend.games.definitions.wuwaDescription"),
  imageFile: "鸣潮.png",
  iconUrl: "https://is1-ssl.mzstatic.com/image/thumb/Purple211/v4/21/b5/e7/21b5e794-b277-cbaa-406e-f93535bec0de/AppIcon-0-0-1x_U007emarketing-0-8-0-85-220.png/128x128bb.jpg",
  defaultLaunchMode: "WWMI",
  supportedLaunchModes: ["WWMI", "XXMI"],
  loaders: [folderLoader("wwmi", "WWMI")],
  modLoaderLabel: i18n.t("backend.games.definitions.wwmiLoader"),
  executableHint: "Wuthering Waves.exe",
  marketGameId: "wuthering-waves"
}, {
  id: "neverness-to-everness",
  name: "异环",
  shortName: "异环",
  description: i18n.t("backend.games.definitions.nevernessDescription"),
  imageFile: "异环.webp",
  iconUrl: "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/39/62/a3/3962a3e8-cfd6-ba1a-0c56-970e7efd8f20/AppIcon-0-0-1x_U007emarketing-0-8-0-85-220.png/128x128bb.jpg",
  defaultLaunchMode: "PAK",
  supportedLaunchModes: ["PAK"],
  loaders: [folderLoader("pak", "Pak")],
  modLoaderLabel: i18n.t("backend.games.definitions.pakLoader"),
  executableHint: "NTELauncher.exe",
  marketGameId: "neverness-to-everness"
}, {
  id: "honkai-star-rail",
  name: "崩坏：星穹铁道",
  shortName: "星穹铁道",
  description: i18n.t("backend.games.definitions.starRailDescription"),
  imageFile: "崩坏星穹铁道.png",
  iconUrl: "https://launcher-webstatic.mihoyo.com/launcher-public/2026/05/14/d824123e77e762a0f350df1b560dcad0_8859327557457118203.png",
  iconFallbacks: ["https://is1-ssl.mzstatic.com/image/thumb/Purple211/v4/79/96/83/7996837b-22e5-4eec-f395-150b8cfc3ca1/AppIcon-0-0-1x_U007emarketing-0-8-0-85-220.png/128x128bb.jpg"],
  defaultLaunchMode: "SRMI",
  supportedLaunchModes: ["SRMI", "XXMI"],
  loaders: [folderLoader("srmi", "SRMI")],
  modLoaderLabel: i18n.t("backend.games.definitions.srmiLoader"),
  executableHint: "StarRail.exe",
  marketGameId: "honkai-star-rail"
}, {
  id: "silver-palace",
  name: "白银之城",
  shortName: "白银之城",
  description: i18n.t("backend.games.definitions.silverPalaceDescription"),
  imageFile: "白银之城.png",
  iconUrl: "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/82/50/2d/82502dad-2243-65cb-c7de-3e82806f658c/AppIcon-0-0-1x_U007emarketing-0-4-85-220.png/128x128bb.jpg",
  defaultLaunchMode: "PAK",
  supportedLaunchModes: ["PAK"],
  loaders: [folderLoader("pak", "Pak")],
  modLoaderLabel: i18n.t("backend.games.definitions.pakLoader"),
  executableHint: "SilverPalaceClient.exe",
  marketGameId: "silver-palace"
}, {
  id: "azur-promilia",
  name: "蓝色星原：旅谣",
  shortName: "蓝色星原",
  description: i18n.t("backend.games.definitions.azurPromiliaDescription"),
  imageFile: "蓝色星原.png",
  iconUrl: "https://is1-ssl.mzstatic.com/image/thumb/Purple221/v4/26/2e/54/262e54ed-c626-7c19-268a-4022c8df28b7/AppIcon-0-0-1x_U007emarketing-0-8-0-85-220.png/128x128bb.jpg",
  defaultLaunchMode: "APMI",
  supportedLaunchModes: ["APMI"],
  loaders: [folderLoader("apmi", "APMI")],
  modLoaderLabel: i18n.t("backend.games.definitions.apmiLoader"),
  executableHint: "AzurPromilia.exe",
  marketGameId: "azur-promilia"
}];
const BUILTIN_GAME_MAP = new Map(BUILTIN_GAMES.map(game => [game.id, game]));
const getGameLoaders = gameId => BUILTIN_GAME_MAP.get(gameId)?.loaders || [];
const getGameLoader = (gameId, loaderId) => getGameLoaders(gameId).find(loader => loader.id === loaderId) || null;
// Games whose Mods are Unreal packages.
const isPakGame = gameId => !!getGameLoader(gameId, "pak");
const primaryLoaders = gameId => getGameLoaders(gameId).filter(loader => loader.primary);
// The primary loader a game configuration runs. One from before primaryLoader existed keeps the loader of its own
// Mod folder, the primary one without a dataRoot.
function currentPrimaryLoader(game) {
  const declared = primaryLoaders(game?.id);
  return declared.find(loader => loader.id === game?.primaryLoader) || declared.find(loader => !loader.dataRoot) || declared[0] || null;
}
module.exports = {
  getGameLoaders,
  getGameLoader,
  isPakGame,
  primaryLoaders,
  currentPrimaryLoader,
  WUWA_FIX_GAME_ID,
  BUILTIN_GAMES,
  BUILTIN_GAME_MAP
};
