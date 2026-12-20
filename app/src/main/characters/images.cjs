"use strict";

const i18n = require("../../shared/i18n/core.cjs");
module.exports = {
  initialize,
  getScopedCharacterImagesDir,
  findImageFileInDir,
  findModPreviewImageFile,
  getImageMimeTypeFromExt,
  getLocalImageUrl,
  readImageAsDataUrl,
  findCharacterCoverFilePath,
  getCharacterCoverUrl,
  createCoverLookup
};
const electron = require("electron");
const path = require("path");
const fs = require("fs");
const { pathToFileURL } = require("node:url");
const charactersCatalog = require("./catalog.cjs");
const charactersSkins = require("./skins.cjs");
const gamesNevernessLoader = require("../games/neverness/loader.cjs");
const gamesSettings = require("../games/settings.cjs");
const modsNevernessPaks = require("../games/neverness/paks.cjs");
const IMAGES_PATH = path.join(electron.app.getPath("userData"), "images");
function getScopedCharacterImagesDir(characterName, gameId2 = gamesSettings.getActiveGameScopeId()) {
  const safeGameId = charactersSkins.assertSafeAppearancePathSegment(gameId2 || "default", i18n.t("backend.validation.gameId"));
  const safeCharacterName = charactersSkins.assertSafeAppearancePathSegment(characterName, i18n.t("backend.validation.characterName"));
  return path.join(IMAGES_PATH, safeGameId, safeCharacterName);
}
function findImageFileInDir(dirPath, {
  requireCoverPrefix = false
} = {}) {
  if (!dirPath || !fs.existsSync(dirPath)) return null;
  const files = fs.readdirSync(dirPath);
  const targetFile = files.find(fileName => {
    if (!/\.(png|jpg|jpeg|webp|gif|bmp)$/i.test(fileName)) return false;
    if (requireCoverPrefix && !fileName.startsWith("_cover")) return false;
    return true;
  });
  return targetFile ? path.join(dirPath, targetFile) : null;
}
function findModPreviewImageFile(dirPath) {
  return require("../mods/preview-gallery.cjs").findPreviewImageFile(dirPath);
}
function getImageMimeTypeFromExt(ext) {
  return {
    ".jpg": "image/jpeg",
    ".jpeg": "image/jpeg",
    ".png": "image/png",
    ".gif": "image/gif",
    ".webp": "image/webp",
    ".bmp": "image/bmp",
    ".svg": "image/svg+xml",
    ".ico": "image/x-icon",
    ".tiff": "image/tiff",
    ".tif": "image/tiff"
  }[String(ext || "").toLowerCase()] || "image/jpeg";
}
function readImageAsDataUrl(imagePath) {
  if (!imagePath || !fs.existsSync(imagePath)) return null;
  const ext = path.extname(imagePath).toLowerCase();
  const imageBuffer = fs.readFileSync(imagePath);
  return `data:${getImageMimeTypeFromExt(ext)};base64,${imageBuffer.toString("base64")}`;
}
function getLocalImageUrl(imagePath, stat) {
  if (imagePath?.startsWith("data:image/")) return imagePath;
  if (!imagePath) return null;
  stat ||= fs.statSync(imagePath);
  const url = pathToFileURL(imagePath);
  url.searchParams.set("v", `${stat.mtimeMs}-${stat.size}`);
  return url.href;
}
function findImageFileInChildDirs(dirPath) {
  if (!dirPath || !fs.existsSync(dirPath)) return null;
  const childDirs = fs.readdirSync(dirPath, {
    withFileTypes: true
  }).filter(entry => entry.isDirectory());
  for (const childDir of childDirs) {
    const imagePath = findImageFileInDir(path.join(dirPath, childDir.name));
    if (imagePath) return imagePath;
  }
  return null;
}
function findCharacterCoverFilePath(characterName, gameId2 = gamesSettings.getActiveGameScopeId(), modsPath = gamesSettings.getModsPath(gameId2), knownEntry = null) {
  const aliases = charactersCatalog.getCharacterAliasCandidates(characterName, gameId2, knownEntry);
  const pathAliases = aliases.filter(charactersSkins.isSafeAppearancePathSegment);
  for (const alias of pathAliases) {
    const scopedCoverPath = findImageFileInDir(getScopedCharacterImagesDir(alias, gameId2), {
      requireCoverPrefix: true
    });
    if (scopedCoverPath) return scopedCoverPath;
  }
  for (const alias of pathAliases) {
    const legacyCoverPath = findImageFileInDir(path.join(IMAGES_PATH, alias), {
      requireCoverPrefix: true
    });
    if (legacyCoverPath) return legacyCoverPath;
  }
  if (modsPath) {
    if (gamesNevernessLoader.isNevernessDx12Mode(gameId2)) {
      for (const alias of pathAliases) {
        const paths = gamesNevernessLoader.getNevernessDx12Paths(gameId2);
        const dx12CharacterPaths = [path.join(modsPath, alias), modsNevernessPaks.getNevernessDx12DisabledCharacterPath(alias, paths, {
          gameId: gameId2
        })].filter(Boolean);
        for (const dx12CharacterPath of dx12CharacterPaths) {
          const dx12RootCoverPath = findImageFileInDir(dx12CharacterPath);
          if (dx12RootCoverPath) return dx12RootCoverPath;
          const dx12ModCoverPath = findImageFileInChildDirs(dx12CharacterPath);
          if (dx12ModCoverPath) return dx12ModCoverPath;
        }
      }
    }
    for (const alias of pathAliases) {
      const modCoverPath = findImageFileInDir(path.join(modsPath, alias), {
        requireCoverPrefix: true
      });
      if (modCoverPath) return modCoverPath;
    }
  }
  return null;
}
function getCharacterCoverUrl(characterName, gameId2 = gamesSettings.getActiveGameScopeId(), knownEntry = null) {
  try {
    const canonicalCharacterName = knownEntry?.displayName || charactersCatalog.getCharacterMappingEntry(characterName, gameId2)?.displayName || characterName;
    const coverFilePath = findCharacterCoverFilePath(canonicalCharacterName, gameId2, gamesSettings.getModsPath(gameId2), knownEntry);
    if (coverFilePath && fs.existsSync(coverFilePath)) {
      return getLocalImageUrl(coverFilePath);
    }
    return fallbackCover(canonicalCharacterName, gameId2, knownEntry);
  } catch (e) {}
  return null;
}

// Discover existing cover folders once per library read. Most aliases have
// neither an override nor a folder, so probing every candidate was expensive.
async function createCoverLookup(gameId, listings) {
  async function folders(root) {
    const entries = await fs.promises.readdir(root, { withFileTypes: true }).catch(() => []);
    return new Map(entries.filter(e => e.isDirectory()).map(e => [e.name.toLowerCase(), path.join(root, e.name)]));
  }
  const roots = await Promise.all([folders(path.dirname(getScopedCharacterImagesDir("_", gameId))), folders(IMAGES_PATH)]);
  const mods = new Map([...listings.keys()].map(dir => [path.basename(dir).toLowerCase(), dir]));
  return async (entry, terms) => {
    const aliases = terms.filter(charactersSkins.isSafeAppearancePathSegment).map(name => name.toLowerCase());
    for (const index of [...roots, mods]) for (const alias of aliases) {
      const folder = index.get(alias);
      if (!folder) continue;
      const children = listings.get(folder) || await fs.promises.readdir(folder, { withFileTypes: true }).catch(() => []);
      const file = children.find(e => e.isFile() && e.name.startsWith("_cover") && /\.(png|jpg|jpeg|webp|gif|bmp)$/i.test(e.name));
      if (!file) continue;
      const cover = path.join(folder, file.name);
      const stat = await fs.promises.stat(cover).catch(() => null);
      if (stat) return getLocalImageUrl(cover, stat);
    }
    return fallbackCover(entry.displayName, gameId, entry, listings.get(entry.characterRootPath));
  };
}

function fallbackCover(canonicalCharacterName, gameId2, knownEntry, children) {
  try {
    const image = charactersCatalog.getCharacterConfigForGame(gameId2).characterImages?.[canonicalCharacterName];
    // Temporary recruits have no portrait in the public catalogue. Reuse
    // an existing local thumbnail without embedding the PNG in the list.
    if (!image && gameId2 === "arknights" && knownEntry?.characterRootPath &&
        require("../games/arknights/operators.cjs").extra.has(canonicalCharacterName)) {
      const folder = knownEntry.characterRootPath;
      require("../games/arknights/files.cjs").assertNoLinks(folder);
      for (const item of children || fs.readdirSync(folder, { withFileTypes: true })) {
        if (!item.isDirectory() || item.name.startsWith(".")) continue;
        const url = require("../mods/preview-gallery.cjs").cardUrl(path.join(folder, item.name));
        if (url) return url;
      }
    }
    return charactersCatalog.characterImageCache.coverUrl(image);
  } catch (e) {}
  return null;
}
function initialize() {
  if (!fs.existsSync(IMAGES_PATH)) {
    fs.mkdirSync(IMAGES_PATH, {
      recursive: true
    });
  }
}
Object.assign(module.exports, {
  IMAGES_PATH
});
