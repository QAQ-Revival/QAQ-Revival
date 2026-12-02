"use strict";

const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");

const HOYO = {
  "genshin-impact": { cn: "1Z8W5NHUQb", global: "gopR6Cufr3", biz: "hk4e" },
  "honkai-star-rail": { cn: "64kMb5iAWu", global: "4ziysqXOQ8", biz: "hkrpg" },
  zzz: { cn: "x6znKlJ0xK", global: "U5hbdsT9W7", biz: "nap" },
};
const WUWA = {
  cn: "https://prod-cn-alicdn-gamestarter.kurogame.com/launcher/game/10003_oLNgHF1CESo51DGHN2odtp40e3oI1HfZ/G152/official/index.json",
  bilibili: "https://prod-cn-alicdn-gamestarter.kurogame.com/launcher/game/10004_IY6xmlAusbImBjWrpPj1OwNuirXEO44x/G152/bilibili/index.json",
};
function version(value) {
  return typeof value === "string" && /^\d+(?:\.\d+){1,5}$/.test(value) && value.length < 64 ? value : "";
}
function compareVersions(left, right) {
  if (!version(left) || !version(right)) return null;
  const a = left.split(".").map(Number), b = right.split(".").map(Number);
  for (let index = 0; index < Math.max(a.length, b.length); index++) {
    if ((a[index] || 0) !== (b[index] || 0)) return (a[index] || 0) > (b[index] || 0) ? 1 : -1;
  }
  return 0;
}
function read(file, limit = 1024 * 1024) {
  try {
    const stat = fs.statSync(file);
    return stat.isFile() && stat.size <= limit ? fs.readFileSync(file) : null;
  } catch { return null; }
}
function json(file) {
  try { return JSON.parse(read(file)?.toString("utf8").replace(/^\uFEFF/, "") || "null"); } catch { return null; }
}
function plaintext(buffer) {
  if (!buffer?.length) return "";
  for (let index = 0; index < buffer.length; index++) {
    const byte = buffer[index];
    if ((byte < 0x20 && byte !== 0x09 && byte !== 0x0a && byte !== 0x0d) || byte === 0x7f) return "";
  }
  return buffer.toString("utf8");
}
function ini(text, name) {
  return new RegExp(`^\\s*${name}\\s*=\\s*([^\\r\\n;]*)`, "mi").exec(text)?.[1].trim() || "";
}
function unityString(buffer, offset, big) {
  if (offset < 0 || offset + 4 > buffer.length) return null;
  const length = big ? buffer.readUInt32BE(offset) : buffer.readUInt32LE(offset);
  const aligned = offset + 4 + ((length + 3) & ~3);
  if (length > 256 || aligned > buffer.length) return null;
  for (let index = offset + 4 + length; index < aligned; index++) if (buffer[index] !== 0) return null;
  return { value: buffer.toString("utf8", offset + 4, offset + 4 + length), next: aligned };
}
function unityObjects(buffer, targetClassId) {
  if (!buffer || buffer.length < 48) return [];
  const format = buffer.readUInt32BE(8), endian = buffer[16];
  if (format < 17 || format > 30 || (endian !== 0 && endian !== 1)) return [];
  const big = endian === 1;
  const dataOffset = format >= 22 ? Number(buffer.readBigUInt64BE(32)) : buffer.readUInt32BE(12);
  let pos = format >= 22 ? 48 : 20;
  if (!Number.isSafeInteger(dataOffset) || dataOffset <= pos || dataOffset > buffer.length) return [];
  const u32 = offset => big ? buffer.readUInt32BE(offset) : buffer.readUInt32LE(offset);
  const i32 = offset => big ? buffer.readInt32BE(offset) : buffer.readInt32LE(offset);
  const i16 = offset => big ? buffer.readInt16BE(offset) : buffer.readInt16LE(offset);
  const zero = buffer.indexOf(0, pos);
  if (zero < 0 || zero - pos > 64 || zero + 10 > buffer.length) return [];
  pos = zero + 5;
  const hasTree = buffer[pos++];
  const typeCount = i32(pos);
  pos += 4;
  if (typeCount < 0 || typeCount > 100000) return [];
  const types = [];
  for (let index = 0; index < typeCount; index++) {
    if (pos + 23 > buffer.length) return [];
    const classId = i32(pos);
    pos += 5;
    const scriptIndex = i16(pos);
    pos += 2 + (classId === 114 || scriptIndex >= 0 ? 32 : 16);
    if (hasTree) {
      if (pos + 8 > buffer.length) return [];
      const nodes = i32(pos), stringBytes = i32(pos + 4);
      pos += 8;
      if (nodes < 0 || stringBytes < 0) return [];
      pos += nodes * (format >= 19 ? 32 : 24) + stringBytes;
      if (format >= 21) {
        if (pos + 4 > buffer.length) return [];
        const dependencies = i32(pos);
        pos += 4 + Math.max(0, dependencies) * 4;
      }
    }
    if (pos > buffer.length) return [];
    types.push(classId);
  }
  if (pos + 4 > buffer.length) return [];
  const objectCount = i32(pos);
  pos += 4;
  if (objectCount < 0 || objectCount > 500000) return [];
  const result = [];
  for (let index = 0; index < objectCount; index++) {
    pos = (pos + 3) & ~3;
    const entrySize = format >= 22 ? 24 : 20;
    if (pos + entrySize > buffer.length) return result;
    pos += 8;
    const byteStart = format >= 22 ? Number(big ? buffer.readBigInt64BE(pos) : buffer.readBigInt64LE(pos)) : u32(pos);
    pos += format >= 22 ? 8 : 4;
    const byteSize = u32(pos);
    const typeIndex = i32(pos + 4);
    pos += 8;
    if (typeIndex >= 0 && typeIndex < types.length && types[typeIndex] === targetClassId) {
      const start = dataOffset + byteStart;
      if (Number.isSafeInteger(start) && start >= dataOffset && start + byteSize <= buffer.length) {
        result.push({ raw: buffer.subarray(start, start + byteSize), big });
      }
    }
  }
  return result;
}
function unityDataDirectories(game, root) {
  const stem = path.basename(game.gamePath, path.extname(game.gamePath));
  const fallback = game.id === "arknights" ? "Arknights_Data" : "Endfield_Data";
  return [...new Set([stem ? `${stem}_Data` : "", fallback].filter(Boolean))].map(name => path.join(root, name));
}
function readArknightsVersion(game, root) {
  for (const dataDir of unityDataDirectories(game, root)) {
    const buffer = read(path.join(dataDir, "sharedassets0.assets"), 16 * 1024 * 1024);
    if (!buffer) continue;
    for (const { raw, big } of unityObjects(buffer, 114)) {
      const name = unityString(raw, 28, big);
      if (name?.value !== "GlobalOptions") continue;
      // GlobalOptions stores the launcher package version (_udtVersion) right before _auditVersionCode.
      const dev = unityString(raw, name.next, big);
      const configPath = dev && unityString(raw, dev.next, big);
      const cross = configPath && unityString(raw, configPath.next, big);
      const udt = cross && unityString(raw, cross.next + 36, big);
      const audit = udt && unityString(raw, udt.next, big);
      if (version(udt?.value) && (configPath?.value === "Config/config" || /^V\d/i.test(audit?.value || ""))) {
        return version(udt.value);
      }
      for (let offset = name.next; offset <= raw.length - 8; offset += 4) {
        const candidate = unityString(raw, offset, big);
        if (!version(candidate?.value)) continue;
        const next = unityString(raw, candidate.next, big);
        if (next && /^V\d+[A-Za-z0-9_-]{3,}$/.test(next.value)) return version(candidate.value);
      }
    }
  }
  return "";
}
function readUnityBundleVersion(game, root) {
  for (const dataDir of unityDataDirectories(game, root)) {
    const buffer = read(path.join(dataDir, "globalgamemanagers"), 16 * 1024 * 1024);
    if (!buffer) continue;
    for (const { raw, big } of unityObjects(buffer, 129)) {
      if (raw.length < 64 || raw.length > 65536) continue;
      let start = 0;
      for (let offset = 0; offset <= raw.length - 8; offset += 4) {
        const entry = unityString(raw, offset, big);
        if (entry?.value.startsWith("public.app-category.")) { start = entry.next; break; }
      }
      const hits = [];
      for (let offset = start; offset <= raw.length - 8; offset += 4) {
        const entry = unityString(raw, offset, big);
        if (entry && version(entry.value)) hits.push(entry.value);
      }
      if (start > 0 && hits.length) return hits[0];
      if (hits.length === 1) return hits[0];
    }
  }
  return "";
}
function ancestors(file) {
  const result = [];
  for (let directory = path.dirname(file), depth = 0; depth < 6 && directory !== path.dirname(directory); depth++, directory = path.dirname(directory)) result.push(directory);
  return result;
}
function kuroIndex(game, directories, region) {
  const roots = [...new Set([...(game.officialLauncherPath ? ancestors(game.officialLauncherPath) : []), ...directories])];
  const candidates = [];
  for (const root of roots) {
    candidates.push(path.join(root, "Assets/KRApp.conf"));
    try {
      const versions = fs.readdirSync(root, { withFileTypes: true }).filter(item => item.isDirectory() && version(item.name))
        .map(item => item.name).sort((a, b) => compareVersions(b, a));
      candidates.push(...versions.map(name => path.join(root, name, "Assets/KRApp.conf")));
    } catch { /* Only the selected installation and its nearby launcher are inspected. */ }
  }
  for (const file of candidates) {
    try {
      // Public application metadata shipped with the launcher, not account data.
      const encoded = read(file)?.toString("utf8").trim();
      if (!encoded) continue;
      const bytes = Buffer.from(encoded, "base64");
      for (let index = 0; index < bytes.length; index++) bytes[index] ^= 0x63;
      const config = JSON.parse(bytes.toString("utf8"));
      for (const entry of config.games || []) {
        const channel = entry.gameId === "G153" && String(entry.resId) === "50004" ? "global"
          : entry.gameId === "G152" && String(entry.resId) === "10003" ? "cn"
          : entry.gameId === "G152" && String(entry.resId) === "10004" ? "bilibili" : "";
        if (!channel || (region && channel !== region)) continue;
        const url = new URL(entry.configUrl);
        // The old G152/10003_... path still returns HTTP 200 but is frozen at 3.7.1.
        if (url.protocol !== "https:" || url.username || url.password || url.port || url.search || url.hash
          || !/^prod-(?:cn-)?(?:ali|vol)cdn-gamestarter\.kurogame\.(?:com|xyz)$/.test(url.hostname)
          || !new RegExp(`^/launcher/game/${entry.resId}_[A-Za-z0-9]+/${entry.gameId}/[A-Za-z0-9_-]+/index\\.json$`).test(url.pathname)) continue;
        return { source: url.href, region: channel };
      }
    } catch { /* Invalid or older launcher metadata does not supply a network destination. */ }
  }
  return null;
}
function localClient(game, selectedRegion = "auto") {
  const base = { id: "client", installed: "", region: "", manifestHash: "", state: "unconfigured" };
  if (!game?.gamePath || !fs.existsSync(game.gamePath)) return base;
  const directories = ancestors(game.gamePath);
  let root = directories[0], detected = "";
  base.state = "unknown";
  if (HOYO[game.id]) {
    const config = read(path.join(root, "config.ini"))?.toString("utf8") || "";
    base.installed = version(ini(config, "game_version"));
    const sdk = ["config.ini", "GenshinImpact_Data/Plugins/PCGameSDK/Config.ini", "YuanShen_Data/Plugins/PCGameSDK/Config.ini", "StarRail_Data/Plugins/PCGameSDK/Config.ini", "ZenlessZoneZero_Data/Plugins/PCGameSDK/Config.ini"]
      .map(file => read(path.join(root, file))?.toString("utf8") || "").join("\n");
    if (/\b(?:hk4e|hkrpg|nap)_cn\b/.test(sdk) || path.basename(game.gamePath).toLowerCase() === "yuanshen.exe") detected = "cn";
    else if (/\b(?:hk4e|hkrpg|nap)_(?:global|os)\b/.test(sdk) || path.basename(game.gamePath).toLowerCase() === "genshinimpact.exe") detected = "global";
    else if (/mihoyo launcher/i.test(root)) detected = "cn";
    else if (/hoyoplay/i.test(root)) detected = "global";
    // Channel packages can differ from the official mainland client.
    if (ini(config, "channel") === "14") detected = "bilibili";
  } else if (game.id === "wuthering-waves") {
    root = directories.find(directory => fs.existsSync(path.join(directory, "launcherDownloadConfig.json"))) || root;
    const config = json(path.join(root, "launcherDownloadConfig.json"));
    detected = String(config?.appId) === "10003" ? "cn" : String(config?.appId) === "10004" ? "bilibili" : String(config?.appId) === "50004" ? "global" : "";
    const common = json(path.join(root, "launcherDownloadConfig/common.json"));
    const bundleVersions = Object.values(config?.bundles || {}).map(bundle => version(bundle.version)).filter(Boolean);
    // New launchers leave the top-level version at the base install. The common pack is authoritative.
    base.installed = version(common?.version) || (bundleVersions.length && bundleVersions.every(item => item === bundleVersions[0]) ? bundleVersions[0] : "") || version(config?.version);
    if (config?.state || common?.state || Object.values(config?.bundles || {}).some(bundle => bundle.state)) base.state = "incomplete";
    const index = kuroIndex(game, directories, selectedRegion === "auto" ? detected : selectedRegion);
    if (index) { base.source = index.source; detected ||= index.region; }
  } else if (["endfield", "arknights"].includes(game.id)) {
    const config = plaintext(read(path.join(root, "config.ini")));
    base.installed = version(ini(config, "game_version")) || version(ini(config, "version"))
      || (game.id === "arknights" ? readArknightsVersion(game, root) : readUnityBundleVersion(game, root));
    if (game.id === "arknights" && !base.installed) {
      const clientVersion = readUnityBundleVersion(game, root);
      if (clientVersion) base.clientVersion = clientVersion;
    }
    const manifest = read(path.join(root, "game_files"), 16 * 1024 * 1024);
    // A 16-byte encrypted empty manifest carries no installed-version evidence (Arknights).
    if (manifest?.length > 16) base.manifestHash = crypto.createHash("md5").update(manifest).digest("hex");
    if (ini(config, "channel") === "2") detected = "bilibili";
    else if (/gryphlink|gryphline/i.test(`${root} ${game.officialLauncherPath || ""}`)) detected = "global";
    else if (game.id === "arknights" || /hypergryph/i.test(`${root} ${game.officialLauncherPath || ""}`)) detected = "cn";
  } else {
    return { ...base, state: "unsupported" };
  }
  base.region = selectedRegion === "auto" ? detected : selectedRegion;
  if (!base.region) base.state = "regionRequired";
  return base;
}
async function fetchJson(fetchImpl, url, options = {}) {
  const response = await fetchImpl(url, { ...options, headers: { Accept: "application/json", ...options.headers }, signal: AbortSignal.timeout(15000), credentials: "omit", redirect: "error", cache: "no-store" });
  if (!response.ok) throw Error(`HTTP ${response.status}`);
  if (Number(response.headers?.get("content-length")) > 2 * 1024 * 1024) throw Error("Version response is too large");
  const text = await response.text();
  if (Buffer.byteLength(text) > 2 * 1024 * 1024) throw Error("Version response is too large");
  return JSON.parse(text);
}
async function checkClient(game, local, fetchImpl = globalThis.fetch) {
  const result = { ...local, latest: "", preDownload: "", updateAvailable: false, error: "", source: "" };
  delete result.clientVersion;
  if (["unconfigured", "unsupported", "regionRequired", "incomplete"].includes(local.state)) return result;
  try {
    let latest, preload, manifestHash, clientLatest;
    if (HOYO[game.id] && ["cn", "global"].includes(local.region)) {
      const host = local.region === "cn" ? "hyp-api.mihoyo.com" : "sg-hyp-api.hoyoverse.com";
      const launcher = local.region === "cn" ? "jGHBHlcOq1" : "VYTpXlbWo8";
      const id = HOYO[game.id][local.region];
      // HoYoPlay moved to Sophon branches; getGamePackages can still return obsolete versions.
      result.source = `https://${host}/hyp/hyp-connect/api/getGameBranches?launcher_id=${launcher}&game_ids%5B%5D=${id}`;
      const response = await fetchJson(fetchImpl, result.source);
      if (response.retcode !== 0) throw Error("Invalid HoYoPlay response");
      const entry = response.data?.game_branches?.find(item => item.game?.id === id);
      latest = entry?.main?.tag;
      preload = entry?.pre_download?.tag;
    } else if (game.id === "wuthering-waves" && (local.source || WUWA[local.region])) {
      result.source = local.source || WUWA[local.region];
      const response = await fetchJson(fetchImpl, result.source);
      latest = response.resourcePacks?.common?.version || response.default?.version;
      preload = response.predownload?.resourcePacks?.common?.version || response.predownload?.version;
    } else if (["endfield", "arknights"].includes(game.id) && !(game.id === "arknights" && local.region === "global")) {
      const global = local.region === "global", channel = global ? "6" : local.region === "bilibili" ? "2" : "1";
      const appcode = game.id === "arknights" ? "GzD1CpaWgmSq1wew" : global ? "YDUTE5gscDZ229CW" : "6LL0KJuqHBVz33WK";
      result.source = `https://launcher.${global ? "gryphline" : "hypergryph"}.com/api/proxy/batch_proxy`;
      const response = await fetchJson(fetchImpl, result.source, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ proxy_reqs: [{ kind: "get_latest_game", get_latest_game_req: { appcode, channel, sub_channel: channel, version: "", launcher_appcode: "" } }] }) });
      const entry = response.proxy_rsps?.[0]?.get_latest_game_rsp;
      latest = entry?.version;
      manifestHash = entry?.pkg?.game_files_md5;
      clientLatest = version(entry?.client_version);
    } else return { ...result, state: "unsupported" };
    result.latest = version(latest);
    result.preDownload = version(preload);
    if (!result.latest) throw Error("No valid release version in the official response");
    if (local.manifestHash && /^[a-f\d]{32}$/i.test(manifestHash || "")) {
      if (local.manifestHash === manifestHash.toLowerCase()) result.installed = result.latest;
      // A different manifest can also be a repaired or newer install; never claim it proves an update.
      else if (!result.installed) {
        if (local.clientVersion && clientLatest && compareVersions(clientLatest, local.clientVersion) !== 0) {
          result.installed = local.clientVersion;
          result.latest = clientLatest;
        } else return { ...result, state: "verify" };
      }
    } else if (!result.installed && local.clientVersion && clientLatest) {
      result.installed = local.clientVersion;
      result.latest = clientLatest;
    }
    const order = compareVersions(result.latest, result.installed);
    result.state = order === null ? "unknown" : order > 0 ? "available" : order < 0 ? "ahead" : "current";
    result.updateAvailable = order !== null && order > 0;
  } catch (error) {
    result.state = "error";
    result.error = error.name === "TimeoutError" ? "timeout" : "connection";
  }
  return result;
}
module.exports = { compareVersions, localClient, checkClient, version };
