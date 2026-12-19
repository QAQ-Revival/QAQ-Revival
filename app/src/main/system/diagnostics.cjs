"use strict";

// The portable diagnostic package: the manager's logs and settings, the Mod loaders' logs and state files and
// the component manifests, with personal data taken out before anything is written. Nothing from a Mod folder,
// a save state or the database goes in.
const fs = require("node:fs");
const path = require("node:path");
const AdmZip = require("adm-zip");

// Loader logs grow to tens of MB; the end of the file is where a failure is.
const TAIL_BYTES = 2 * 1024 * 1024;
const REDACTED = "<redacted>";
const escapeRegExp = value => value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
const SEPARATOR = "(?:\\\\{1,2}|/)";
// Names whose value is a secret or identifies the player. Short counters such as `token=15` in EFF's log stay.
const SECRET_KEY = "(?:access[_-]?token|refresh[_-]?token|id[_-]?token|auth[_-]?key|authkey|token|secret|client[_-]?secret|password|passwd|pwd|api[_-]?key|apikey|session[_-]?id|session|sid|credential|private[_-]?key|signature|ticket|uid|account[_-]?id|user[_-]?id|email|phone)";
const KEEP_VALUE = /^(?:\d{1,6}|true|false|null|none|on|off)$/i;
// Headers whose whole value is a secret, up to the end of the line.
const HEADER_KEY = "(?:proxy-authorization|authorization|set-cookie|cookie)";
const TOKEN_FORMATS = [
  /-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----/g,
  /\bgh[pousr]_[A-Za-z0-9]{20,}/g,
  /\bgithub_pat_[A-Za-z0-9_]{20,}/g,
  /\bsk-[A-Za-z0-9_-]{16,}/g,
  /\bAIza[0-9A-Za-z_-]{30,}/g,
  /\bxox[abpr]-[A-Za-z0-9-]{10,}/g,
  /\beyJ[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{6,}/g
];
const EMAIL = /[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}/g;
const URL_PATTERN = /\b[a-z][a-z0-9+.-]*:\/\/[^\s"'<>]+/gi;
const PROFILE_PATH = new RegExp(`([A-Za-z]:${SEPARATOR}(?:Users|Documents and Settings)${SEPARATOR})[^\\\\/\\r\\n"'<>|:*?]+`, "gi");

// Every rule applies to every text, logs and settings alike. `home`, `users` and `hosts` come from the
// running system; `secrets` are values known to identify this installation, such as its client id.
function createRedactor({ home = "", users = [], hosts = [], secrets = [] } = {}) {
  const literal = (values, minimum) => [...new Set(values.map(value => String(value || "").trim()).filter(value => value.length >= minimum))]
    .sort((a, b) => b.length - a.length);
  const secretValues = literal(secrets, 8);
  const homePattern = home && path.isAbsolute(home)
    ? new RegExp(home.split(/[\\/]+/).filter(Boolean).map(escapeRegExp).join(SEPARATOR) + `(?=${SEPARATOR}|[^A-Za-z0-9_.-]|$)`, "gi")
    : null;
  // Short names would match ordinary words; a profile path still catches them.
  const names = [...literal(users, 3).map(value => [value, "<user>"]), ...literal(hosts, 3).map(value => [value, "<host>"])]
    .map(([value, label]) => [new RegExp(`(?<![A-Za-z0-9_])${escapeRegExp(value)}(?![A-Za-z0-9_])`, "gi"), label]);
  return function redact(input) {
    let text = String(input ?? "");
    // Addresses first: a marker inserted earlier would end the match before the query does.
    text = text.replace(URL_PATTERN, url => url
      .replace(/^([a-z][a-z0-9+.-]*:\/\/)[^/?#@\s]*@/i, `$1${REDACTED}@`)
      .replace(/([?&][^=&#\s]*=)[^&#\s]*/g, `$1${REDACTED}`)
      .replace(/#.*$/, `#${REDACTED}`));
    for (const value of secretValues) text = text.split(value).join(REDACTED);
    for (const pattern of TOKEN_FORMATS) text = text.replace(pattern, REDACTED);
    text = text.replace(/\b(Bearer|Basic|Digest)\s+[A-Za-z0-9._~+/=-]{8,}/g, `$1 ${REDACTED}`);
    text = text.replace(new RegExp(`(?<![A-Za-z0-9])(${HEADER_KEY}["']?\\s*[:=]\\s*)[^\\r\\n]+`, "gi"), `$1${REDACTED}`);
    // A quoted value is taken up to its closing quote, so a password with spaces goes whole.
    text = text.replace(new RegExp(`(?<![A-Za-z0-9])(${SECRET_KEY}["']?\\s*[:=]\\s*)(?:"([^"\\r\\n]*)"|'([^'\\r\\n]*)'|([^\\s"'&,;<>\\]}]+))`, "gi"),
      (match, prefix, doubled, single, bare) => {
        const value = doubled ?? single ?? bare;
        if (KEEP_VALUE.test(value) || value.startsWith(REDACTED)) return match;
        const quote = doubled !== undefined ? '"' : single !== undefined ? "'" : "";
        return prefix + quote + REDACTED + quote;
      });
    text = text.replace(EMAIL, "<email>");
    if (homePattern) text = text.replace(homePattern, "%USERPROFILE%");
    text = text.replace(PROFILE_PATH, "$1<user>");
    for (const [pattern, label] of names) text = text.replace(pattern, label);
    return text;
  };
}

// Keys as well as values are redacted: some settings are maps keyed by a path.
function redactValue(value, redact) {
  if (typeof value === "string") return redact(value);
  if (Array.isArray(value)) return value.map(item => redactValue(item, redact));
  if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).map(([key, item]) => [redact(key), redactValue(item, redact)]));
  return value;
}

// The settings a diagnosis needs. Everything else is left out by name, so a setting added later never slips in.
const CONFIG_FIELDS = ["language", "activeGameId", "closeBehavior", "uiZoom", "modMarketCardSize", "modDownloadImageRatio", "compatibilityMode", "compatibilityLevel",
  "overlayAutoReloadEnabled", "overlayPresetAutoReloadEnabled", "overlayClickableHotkeysEnabled", "overlayHotkey", "overlayWindowScale",
  "persistBridgeEnabled", "persistBridgeByGame", "persistBridgeSettingsVersion", "persistBridgeCacheSize", "randomLaunch",
  "modsPath", "gamePath", "loaderPath", "efmiPath", "xxmiPath", "managedXxmiRoot", "arknightsLegacyDataRoot"];
const GAME_FIELDS = ["id", "name", "isBuiltIn", "hidden", "gamePath", "modLoaderPath", "dx12LauncherPath", "modFolderPath", "officialLauncherPath",
  "nevernessDx12DisabledModsDir", "launchMode", "supportedLaunchModes", "primaryLoader", "disabledLoaders", "loaderPicked", "efmrMigrated", "marketGameId"];
// Large maps are reduced to how many entries they hold.
const COUNTED_FIELDS = ["characterUsage", "pinnedMods", "hiddenCharactersByGame", "modAddedAt", "persistBridgeTracking"];
const size = value => Array.isArray(value) ? value.length : value && typeof value === "object" ? Object.keys(value).length : 0;
function countOf(field, value) {
  if (field === "characterUsage" || field === "pinnedMods") return size(value);
  if (field === "persistBridgeTracking") return Object.fromEntries(Object.entries(value || {}).map(([root, item]) => [root, Object.fromEntries(Object.entries(item || {}).map(([key, list]) => [key, size(list)]))]));
  return Object.fromEntries(Object.entries(value || {}).map(([key, item]) => [key, size(item)]));
}
// Launch arguments may carry a value someone pasted in; only bare switches such as -force-d3d11 are kept.
const launchSwitches = value => String(value || "").split(/\s+/).filter(part => /^--?[A-Za-z][A-Za-z0-9_-]*$/.test(part));
function sanitizeConfig(config, redact) {
  const source = config && typeof config === "object" ? config : {};
  const result = {};
  for (const field of CONFIG_FIELDS) if (Object.hasOwn(source, field)) result[field] = source[field];
  result.games = (Array.isArray(source.games) ? source.games : []).map(game => {
    const entry = {};
    for (const field of GAME_FIELDS) if (Object.hasOwn(game || {}, field)) entry[field] = game[field];
    if (game?.launchArgs) entry.launchSwitches = launchSwitches(game.launchArgs);
    const omitted = Object.keys(game || {}).filter(key => !GAME_FIELDS.includes(key) && key !== "launchArgs");
    if (omitted.length) entry.omittedFields = omitted;
    return entry;
  });
  result.counts = Object.fromEntries(COUNTED_FIELDS.filter(field => Object.hasOwn(source, field)).map(field => [field, countOf(field, source[field])]));
  result.omittedFields = Object.keys(source).filter(key => !CONFIG_FIELDS.includes(key) && !COUNTED_FIELDS.includes(key) && key !== "games");
  return redactValue(result, redact);
}

// The last `limit` bytes of a text file, starting at a whole line. UTF-16 files (with a byte order mark) are read as such.
function readTail(file, limit = TAIL_BYTES) {
  const fd = fs.openSync(file, "r");
  try {
    const total = fs.fstatSync(fd).size;
    const head = Buffer.alloc(Math.min(2, total));
    fs.readSync(fd, head, 0, head.length, 0);
    const wide = head.length === 2 && head[0] === 0xff && head[1] === 0xfe;
    let start = Math.max(0, total - limit);
    if (wide && start % 2) start++;
    const buffer = Buffer.alloc(total - start);
    for (let read = 0; read < buffer.length;) {
      const count = fs.readSync(fd, buffer, read, buffer.length - read, start + read);
      if (!count) break;
      read += count;
    }
    let text = buffer.toString(wide ? "utf16le" : "utf8").replace(/^\uFEFF/, "");
    if (start > 0) {
      const lineEnd = text.indexOf("\n");
      text = lineEnd >= 0 ? text.slice(lineEnd + 1) : "";
    }
    return { text, size: total, truncated: start > 0 };
  } finally {
    fs.closeSync(fd);
  }
}

// `sources` are { name, file } for files read from disk, { name, text } or { name, json } for what the manager
// composes. Missing files are listed, not fatal. `summary` goes in last with the list of what was included.
function buildDiagnosticPackage({ sources, summary = {}, redact, limit = TAIL_BYTES }) {
  const zip = new AdmZip();
  const files = [], missing = [];
  for (const source of sources) {
    let text, truncated = false, originalSize;
    if (source.file) {
      let stat;
      try { stat = fs.statSync(source.file); } catch { stat = null; }
      if (!stat?.isFile()) {
        missing.push(source.name);
        continue;
      }
      try {
        ({ text, truncated, size: originalSize } = readTail(source.file, limit));
      } catch (error) {
        missing.push(`${source.name} (${error.code || "unreadable"})`);
        continue;
      }
      text = redact(text);
      if (truncated) text = `[Only the last ${limit} bytes of ${originalSize} are included]\n` + text;
    } else if (Object.hasOwn(source, "json")) {
      text = JSON.stringify(redactValue(source.json, redact), null, 2) + "\n";
    } else {
      text = redact(source.text);
    }
    zip.addFile(source.name, Buffer.from(text, "utf8"));
    files.push({ name: source.name, bytes: Buffer.byteLength(text), ...(truncated ? { truncatedFrom: originalSize } : {}) });
  }
  const summaryText = JSON.stringify(redactValue({ ...summary, files, missing }, redact), null, 2) + "\n";
  zip.addFile("summary.json", Buffer.from(summaryText, "utf8"));
  return { buffer: zip.toBuffer(), files: [...files.map(file => file.name), "summary.json"], missing };
}

module.exports = { TAIL_BYTES, createRedactor, redactValue, sanitizeConfig, readTail, buildDiagnosticPackage };
