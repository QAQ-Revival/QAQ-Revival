"use strict";

// What is particular to each 3DMigoto importer QAQR runs by itself: the file in its Core that carries the version, the
// programs of its game, the values its d3dx.ini has to hold and how the game wants to be started.
const fs = require("node:fs");
const path = require("node:path");
const isDirectory = folder => {
  try {
    return fs.statSync(folder).isDirectory();
  } catch {
    return false;
  }
};
const isFile = file => {
  try {
    return fs.statSync(file).isFile();
  } catch {
    return false;
  }
};
// Renderer words of the user's own arguments give way to the one the runtime on disk needs.
const RENDERER = /^[-/]{1,2}(?:force-(?:d3d11|d3d12|vulkan)|dx11|dx12|d3d11|d3d12|vulkan)$/i;
const withoutRenderer = args => args.filter(word => !RENDERER.test(word));
// Epic's Star Rail and Zenless Zone Zero cannot log in unless they start from the folder of its launcher.
const epicFolder = game => {
  const folder = path.resolve(path.dirname(game), "../..");
  if (isFile(path.join(folder, "launcher_epic.exe"))) return folder;
  try {
    return /^[^=\r\n]+=.*epic/im.test(fs.readFileSync(path.join(path.dirname(game), "config.ini"), "utf8")) ? folder : null;
  } catch {
    return null;
  }
};
const itself = ({ gamePath, args }) => ({ program: gamePath, target: path.basename(gamePath), args });
const hoyo = options => ({ ...itself(options), method: "hook", folder: epicFolder(options.gamePath) });

// Folders of Client/Content, best first. The game crashes on one that is not installed.
const WUWA_TIERS = ["uhd", "hd", "sd"];
function wuwaRoot(gamePath) {
  for (let folder = path.dirname(gamePath), level = 0; level < 6; level++, folder = path.dirname(folder)) {
    if (isFile(path.join(folder, "Wuthering Waves.exe"))) return folder;
  }
  return "";
}
const WUWA_CLIENT = "Client-Win64-Shipping.exe";
function wuwa({ gamePath, args, resourceTier }) {
  const root = wuwaRoot(gamePath), client = path.join(root, "Client/Binaries/Win64", WUWA_CLIENT);
  if (!root || !isFile(client)) return null;
  const tiers = WUWA_TIERS.filter(tier => isDirectory(path.join(root, "Client/Content", tier.toUpperCase())));
  const tier = tiers.includes(resourceTier) ? resourceTier : tiers[0];
  const words = [...withoutRenderer(args), "-dx11"];
  if (tier && !words.some(word => /^-krqlv(?:=|$)/i.test(word))) words.push(`-krqlv=${tier}`);
  // The wrapper avoids crashes on laptops with two GPUs and in the Steam build, but takes no words of the user's.
  return args.length ? { program: client, target: WUWA_CLIENT, args: words }
    : { program: path.join(root, "Wuthering Waves.exe"), process: WUWA_CLIENT, target: WUWA_CLIENT, args: words };
}

const rendering = (texture, regions, buffers, resize) => [
  ["Rendering", "texture_hash", texture], ["Rendering", "track_texture_updates", texture],
  ["Rendering", "track_region_hashes", regions], ...(buffers === null ? [] : [["Rendering", "track_implicit_index_buffers", buffers]]),
  ["Rendering", "allow_buffer_resize", resize]
].map(([section, key, value]) => [section, key, String(value)]);
const core = importer => `Core/${importer}/main.ini`;
const PROFILES = {
  endfield: {
    importer: "EFMI", coreScript: core("EFMI"), programs: ["Endfield.exe"], ini: rendering(0, 1, 1, 0),
    // `backend` is the runtime's on disk: only the DX11 one needs the game on DX11.
    start: ({ gamePath, args, backend, launchParent }) => ({
      program: gamePath, target: path.basename(gamePath), parent: launchParent || null,
      args: backend === "dx11" ? ["-force-d3d11", ...withoutRenderer(args)] : withoutRenderer(args)
    })
  },
  "wuthering-waves": {
    importer: "WWMI", coreScript: "Core/WWMI/WuWa-Model-Importer.ini", programs: ["Wuthering Waves.exe", WUWA_CLIENT],
    ini: rendering(1, 0, null, 1), start: wuwa
  },
  "genshin-impact": {
    importer: "GIMI", coreScript: core("GIMI"), programs: ["YuanShen.exe", "GenshinImpact.exe"], ini: rendering(0, 0, null, 1),
    start: options => ({ ...hoyo(options), start: "shell" })
  },
  "honkai-star-rail": { importer: "SRMI", coreScript: core("SRMI"), programs: ["StarRail.exe"], ini: rendering(0, 0, 1, 1), start: hoyo },
  zzz: {
    importer: "ZZMI", coreScript: core("ZZMI"), programs: ["ZenlessZoneZero.exe", "ZenlessZoneZeroBeta.exe"],
    ini: rendering(0, 0, null, 1), start: hoyo
  }
};
// For a d3dx.ini fresh from its package. The packages for Mod authors leave shader hunting on, which writes over the
// picture, and beep at every warning. Later changes to these are the user's.
const DEFAULTS = [["Hunting", "hunting", "0"], ["Logging", "show_warnings", "0"], ["Input", "toggle_input", "ctrl alt shift VK_END"]];
module.exports = { PROFILES, DEFAULTS, WUWA_TIERS, wuwaRoot, withoutRenderer };
