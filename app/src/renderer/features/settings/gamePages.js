import { t } from "../../../shared/i18n/index.mjs";

const XXMI_IMPORTERS = {
  endfield: "EFMI",
  "genshin-impact": "GIMI",
  zzz: "ZZMI",
  "wuthering-waves": "WWMI",
  "honkai-star-rail": "SRMI",
};
const usesXxmi = (gameId) => !!XXMI_IMPORTERS[gameId];
// Games with a Pak loader, and those with a module of their own instead of the common one.
const PAK_GAMES = ["neverness-to-everness", "silver-palace"];
const OWN_MODULE = [...PAK_GAMES, "azur-promilia"];
// The Mod loader a game's second module is named after.
function loaderName(gameId) {
  if (usesXxmi(gameId)) return XXMI_IMPORTERS[gameId];
  if (gameId === "azur-promilia") return "APMI";
  if (gameId === "arknights") return "Arknights Loader";
  return t("settings.game.loaderModule");
}

// The loader a game's second module switches: the one named after it, else the game's only one.
const moduleLoader = (game) =>
  game?.modLoaders?.find((loader) =>
    game.id === "endfield" ? loader.id === "efmi" : loader.primary,
  );

// A game's settings as peer modules: the game itself, its picture and its Mod loaders; Endfield has EFMR, EFMI and
// EFF. A module that names a `loader` belongs to that loader and folds away in the navigation while it is not in use.
// A loader with one component shows its version in the overview; with several they get a page.
// Page ids are stable; other views and tests open pages by them.
function getGameModules(gameId) {
  const when = (condition, ...pages) => (condition ? pages : []);
  const page = ([id, icon, label]) => ({ id, icon, label });
  const picture = [
    // Arknights is 2D: there is nothing for DLSS to work on, and it has a sharpening of its own. NVIDIA has no profile of
    // Azur Promilia to set.
    ...when(gameId === "arknights", ["arknights-quality", "hd", t("arknights.settings.quality")]),
    ...when(!["arknights", "azur-promilia"].includes(gameId), ["enhance", "sparkles", t("settings.enhance.title")]),
    ...when(gameId === "endfield", ["endfield-hdr", "sun", "HDR"]),
    ...when(gameId === "wuthering-waves", ["wuwa-tuning", "monitor", t("settings.game.rendering")]),
    // Asset bundles (Arknights) and Pak files hold no loose textures a 3D loader uploads.
    ...when(!["arknights", ...PAK_GAMES].includes(gameId), ["texture-memory", "image", t("settings.textures.page")]),
  ];
  return [
    {
      id: "game",
      label: t("settings.game.gameModule"),
      pages: [
        ["game-paths", "folder", t("settings.game.pathAndUpdate")],
        ...when(["endfield", "wuthering-waves"].includes(gameId), ["steam-bridge", "link", t("settings.game.steamBridge")]),
      ].map(page),
    },
    ...when(picture.length > 0, {
      id: "picture",
      label: t("settings.game.pictureModule"),
      pages: picture.map(page),
    }),
    ...when(gameId === "endfield", {
      id: "efmr",
      loader: "efmr",
      label: "EFMR",
      pages: [
        ["efmr", "grid", t("settings.game.overview")],
        ["efmr-native", "shirt", t("settings.efmr.pages.mods")],
        ["efmr-view", "monitor", t("settings.efmr.pages.view")],
        ["efmr-camera", "camera", t("settings.efmr.pages.camera")],
        ["efmr-hotkeys", "keyboard", t("settings.game.hotkeys")],
      ].map(page),
    }),
    ...when(PAK_GAMES.includes(gameId), {
      id: "pak",
      label: "Pak",
      pages: [["pak", "grid", t("settings.game.overview")]].map(page),
    }),
    ...when(gameId === "azur-promilia", {
      id: "apmi",
      label: "APMI",
      pages: [
        ["apmi", "grid", t("settings.game.overview")],
        ["loader-hotkeys", "keyboard", t("settings.game.hotkeys")],
      ].map(page),
    }),
    ...when(!OWN_MODULE.includes(gameId), {
      id: "loader",
      ...(gameId === "endfield" && { loader: "efmi" }),
      label: loaderName(gameId),
      pages: [
        ["loader-overview", "grid", t("settings.game.overview")],
        ...when(
          usesXxmi(gameId),
          ["loader-components", "box", t("settings.game.components")],
        ),
        ...when(usesXxmi(gameId), ["loader-hotkeys", "keyboard", t("settings.game.hotkeys")]),
        ...when(
          gameId === "genshin-impact",
          ["genshin-anticrash", "shield", t("settings.game.antiError")],
          ["genshin-compatibility", "activity", t("settings.game.compatibility")],
        ),
        ...when(
          gameId === "arknights",
          ["arknights-input", "cursor", t("arknights.settings.input")],
        ),
      ].map(page),
    }),
    ...when(gameId === "endfield", {
      id: "eff",
      loader: "eff",
      label: "EFF",
      pages: [
        ["eff", "grid", t("settings.game.overview")],
        ["eff-hotkeys", "keyboard", t("settings.game.hotkeys")],
      ].map(page),
    }),
  ];
}

// The pages of one game's settings, in navigation order.
const getGamePages = (gameId) => getGameModules(gameId).flatMap((module) => module.pages);

// Pages that became part of another one. A remembered or linked id still opens where its content went.
const MOVED_PAGES = {
  "game-updates": "game-paths",
  "efmi-vulkan": "loader-components",
  "wuwa-dx12": "loader-components",
  "efmi-native": "efmr-native",
  "eff-components": "eff",
  "arknights-tools": "loader-overview",
};
const resolveGamePage = (id) => MOVED_PAGES[id] || id;

export { getGameModules, getGamePages, loaderName, moduleLoader, resolveGamePage, usesXxmi };
