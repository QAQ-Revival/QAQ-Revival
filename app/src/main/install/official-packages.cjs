"use strict";

// The official packages QAQR installs without the XXMI Launcher: the 3DMigoto runtime and each importer's Core.
// Upstream publishes them as releases on GitHub. The release notes carry a signature of the archive, made with a key
// of the package's author; an archive without a valid one is never unpacked. What was downloaded is kept under the
// data folder, so a package can be put back without a network.
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const AdmZip = require("adm-zip");
const i18n = require("../../shared/i18n/core.cjs");
const { readJsonFileSync, writeJsonFileSync } = require("../core/json-store.cjs");
const { compareVersions } = require("./component-updates.cjs");
const SPECTRUM = "MHYwEAYHKoZIzj0CAQYFK4EEACIDYgAEYac352uRGKZh6LOwK0fVDW/TpyECEfnRtUp+bP2PJPP63SWOkJ3a/d9pAnPfYezRVJ1hWjZtpRTT8HEAN/b4mWpJvqO43SAEV/1Q6vz9Rk/VvRV3jZ6B/tmqVnIeHKEb";
const PACKAGES = {
  XXMI: { repository: "SpectrumQT/XXMI-Libs-Package", asset: "XXMI-PACKAGE-v%s.zip", key: SPECTRUM, required: "d3d11.dll" },
  EFMI: { repository: "SpectrumQT/EFMI-Package", asset: "EFMI-PACKAGE-v%s.zip", key: SPECTRUM },
  WWMI: { repository: "SpectrumQT/WWMI-Package", asset: "WWMI-PACKAGE-v%s.zip", key: SPECTRUM },
  SRMI: { repository: "SpectrumQT/SRMI-Package", asset: "SRMI-TEST-PACKAGE-v%s.zip", key: SPECTRUM },
  GIMI: {
    repository: "SilentNightSound/GIMI-Package", asset: "GIMI-PACKAGE-v%s.zip",
    key: "MHYwEAYHKoZIzj0CAQYFK4EEACIDYgAET5SWORxEdlJ3RXWIFiuwMX6oyZedz+DgaxtsbpWyxNQJDgIDj4uKLLJlvhRNpnkFEuQntgJKzJs0SpASBEguPOTE7VSnmp+x5uyDmsQsWzsRSAZip++a02jqR/K2j18H"
  },
  ZZMI: {
    repository: "leotorrez/ZZMI-Package", asset: "ZZMI-PACKAGE-v%s.zip",
    key: "MHYwEAYHKoZIzj0CAQYFK4EEACIDYgAEb11GjbKQS6SmRe8TcIc5VMu5Ob3moo5v2YeD+s53xEe4bVPGcToUNLu3Jgqo0OwWZ4RsNy1nR0HId6pR09HedyEMifxebsyPT3T5PH82QozEXHQlTDySklWUfGItoOdf"
  }
};
const FRESH = 60 * 1000, MAX_ARCHIVE = 32 * 1024 * 1024, MAX_CONTENT = 128 * 1024 * 1024, KEPT = 2;
const VERSION = /^\d+(?:\.\d+){1,3}$/;
const hash = bytes => crypto.createHash("sha256").update(bytes).digest("hex");
const failure = (code, values) => Object.assign(Error(i18n.t(`backend.officialPackages.${code}`, values)), { code });
const verified = (key, signature, bytes) => {
  try {
    return crypto.verify("sha256", bytes, { key: Buffer.from(key, "base64"), format: "der", type: "spki" }, Buffer.from(signature, "base64"));
  } catch {
    return false;
  }
};
const BASE64 = "(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{4}|[A-Za-z0-9+/]{3}=|[A-Za-z0-9+/]{2}==)";
// Newest first, each { version, signature }. Upstream's pre-releases count: QAQR takes them as soon as they are out.
function fromApi(releases, asset) {
  return releases.filter(release => !release.draft).map(release => {
    const version = String(release.tag_name || "").replace(/^v/i, "");
    const signature = new RegExp(`^## Signature[\\r\\n]+- (${BASE64})\\r?$`, "m").exec(release.body || "")?.[1];
    return VERSION.test(version) && signature && (release.assets || []).some(item => item.name === asset.replace("%s", version)) ? { version, signature } : null;
  }).filter(Boolean);
}
// The feed of a repository's releases has the same notes and no hourly limit on anonymous requests.
const unescape = text => text.replace(/&(lt|gt|quot|amp|#(\d+));/g, (_, name, code) => code ? String.fromCharCode(code) : { lt: "<", gt: ">", quot: "\"", amp: "&" }[name]);
const SIGNATURE = new RegExp(`<h2>Signature</h2>\\s*<ul>\\s*<li>(${BASE64})</li>`);
function signedRelease(version, notes) {
  const signature = SIGNATURE.exec(notes)?.[1];
  return VERSION.test(version || "") && signature ? { version, signature } : null;
}
function fromFeed(text) {
  return [...text.matchAll(/<entry>([\s\S]*?)<\/entry>/g)].map(([, entry]) => {
    const version = /\/releases\/tag\/v?([\d.]+)"/i.exec(entry)?.[1];
    return signedRelease(version, unescape(unescape(/<content[^>]*>([\s\S]*?)<\/content>/.exec(entry)?.[1] || "")));
  }).filter(Boolean);
}
function fromPage(text) {
  return [...text.matchAll(/<section\b[^>]*\bid="release-v?([\d.]+)"[^>]*>([\s\S]*?)<\/section>/g)]
    .map(([, version, notes]) => signedRelease(version, notes)).filter(Boolean);
}
// Files of an archive by their path. Anything that would leave the folder it is unpacked into spoils the package.
function unpack(bytes) {
  const files = new Map();
  let total = 0;
  for (const entry of new AdmZip(bytes).getEntries()) {
    if (entry.isDirectory) continue;
    const name = entry.entryName.replace(/\\/g, "/").replace(/^\.\//, "");
    if (name.split("/").some(part => !part || part === "." || part === ".." || /[<>:"|?*\u0000-\u001f]|[. ]$/.test(part)) || (total += entry.header.size) > MAX_CONTENT) throw failure("invalidPackage");
    files.set(name, entry.getData());
  }
  if (!files.size) throw failure("invalidPackage");
  return files;
}

function createOfficialPackage(name, { storeRoot, fetch: fetchImpl, now = Date.now }) {
  const { repository, asset, key, required } = PACKAGES[name];
  const store = () => path.join(typeof storeRoot === "function" ? storeRoot() : storeRoot, name);
  let catalog = null, checking = null;
  function saved() {
    if (catalog) return catalog;
    catalog = { latest: null, checkedAt: null, error: null };
    try {
      const value = readJsonFileSync(path.join(store(), "catalog.json"));
      if (VERSION.test(value.latest?.version || "") && typeof value.latest.signature === "string") catalog.latest = value.latest;
      if (Number.isFinite(value.checkedAt)) catalog.checkedAt = value.checkedAt;
    } catch { /* Never asked, or the file is damaged: the next check writes it again. */ }
    return catalog;
  }
  async function request(url, { limit, timeout, accept, onBytes = () => {} }) {
    const response = await fetchImpl(url, { signal: AbortSignal.timeout(timeout), credentials: "omit", headers: accept ? { Accept: accept } : {} });
    if (!response.ok) throw failure("requestFailed", { status: response.status });
    const total = Number(response.headers?.get?.("content-length")) || 0, chunks = [];
    let size = 0;
    for await (const chunk of response.body) {
      if ((size += chunk.length) > limit) throw failure("requestFailed", { status: "size" });
      chunks.push(Buffer.from(chunk));
      onBytes(size, total);
    }
    return Buffer.concat(chunks);
  }
  async function releases() {
    const text = async (url, accept) => (await request(url, { limit: 8 * 1024 * 1024, timeout: 20000, accept })).toString("utf8");
    try {
      const found = fromApi(JSON.parse(await text(`https://api.github.com/repos/${repository}/releases?per_page=10`, "application/vnd.github+json")), asset);
      if (found.length) return found;
    } catch { /* Limited or blocked; the feed says the same. */ }
    const page = `https://github.com/${repository}/releases`;
    try {
      const found = fromFeed(await text(page + ".atom"));
      if (found.length) return found;
    } catch { /* The release page carries the same signed notes. */ }
    return fromPage(await text(page, "text/html"));
  }
  // Never rejects. Without a network, what is on disk goes on being used and the row says the check failed.
  function check({ force = false } = {}) {
    if (checking) return checking;
    if (!force && !saved().error && now() - (saved().checkedAt ?? -Infinity) < FRESH) return Promise.resolve(saved());
    checking = (async () => {
      const next = { ...saved(), error: null, checkedAt: now() };
      try {
        const [latest] = (await releases()).sort((a, b) => compareVersions(b.version, a.version));
        if (!latest) throw failure("noRelease");
        next.latest = latest;
      } catch (error) {
        next.error = error.code ? error.message : i18n.t("backend.officialPackages.requestFailed", { status: "network" });
      }
      catalog = next;
      try {
        fs.mkdirSync(store(), { recursive: true });
        writeJsonFileSync(path.join(store(), "catalog.json"), { latest: next.latest, checkedAt: next.checkedAt });
      } catch { /* What was found still holds for this run. */ }
      return next;
    })().finally(() => { checking = null; });
    return checking;
  }
  // A downloaded package, checked against the digests written when its signature was.
  function read(version) {
    const root = path.join(store(), version), manifest = readJsonFileSync(path.join(root, "package.json"));
    const files = {};
    for (const [relative, digest] of Object.entries(manifest.files)) {
      const file = path.resolve(root, "files", relative);
      if (!file.startsWith(path.join(root, "files") + path.sep) || hash(fs.readFileSync(file)) !== digest) throw failure("invalidPackage");
      files[relative] = file;
    }
    return { manifest: { version, files: manifest.files }, files };
  }
  const versions = () => {
    try {
      return fs.readdirSync(store()).filter(entry => VERSION.test(entry)).sort((a, b) => compareVersions(b, a));
    } catch {
      return [];
    }
  };
  // The newest package on disk that checks out, or an error with code "missing".
  function active() {
    for (const version of versions()) {
      try {
        return read(version);
      } catch { /* Damaged. An older one may still be there, and the next download replaces it. */ }
    }
    throw failure("missing", { name });
  }
  // Downloads the latest release unless it is on disk already, and returns the package.
  async function download(onProgress = () => {}) {
    const { latest, error } = saved().latest && !saved().error ? saved() : await check({ force: true });
    if (!latest) throw Error(error);
    try {
      return read(latest.version);
    } catch { /* Not here yet. */ }
    const file = asset.replace("%s", latest.version);
    let bytes;
    try {
      bytes = await request(`https://github.com/${repository}/releases/download/v${latest.version}/${file}`, { limit: MAX_ARCHIVE, timeout: 5 * 60 * 1000, onBytes: onProgress });
    } catch (error) {
      throw error.code === "requestFailed" ? error : failure("requestFailed", { status: "network" });
    }
    if (!verified(key, latest.signature, bytes)) throw failure("signatureInvalid", { name: file });
    const files = unpack(bytes);
    if (required && !files.has(required)) throw failure("invalidPackage");
    const root = store(), incoming = path.join(root, ".incoming-" + crypto.randomUUID()), final = path.join(root, latest.version);
    try {
      for (const [relative, content] of files) {
        const target = path.join(incoming, "files", relative);
        fs.mkdirSync(path.dirname(target), { recursive: true });
        fs.writeFileSync(target, content);
      }
      writeJsonFileSync(path.join(incoming, "package.json"), {
        source: `https://github.com/${repository}/releases/tag/v${latest.version}`, version: latest.version, signature: latest.signature,
        files: Object.fromEntries([...files].map(([relative, content]) => [relative, hash(content)]))
      });
      fs.rmSync(final, { recursive: true, force: true });
      fs.renameSync(incoming, final);
    } finally {
      fs.rmSync(incoming, { recursive: true, force: true });
    }
    for (const old of versions().slice(KEPT)) fs.rmSync(path.join(root, old), { recursive: true, force: true });
    return read(latest.version);
  }
  // `installed` is the version in use now, read from disk by the caller.
  const state = installed => {
    const { latest, error, checkedAt } = saved();
    return { latest: latest?.version || null, error, checkedAt, source: `https://github.com/${repository}`,
      updateAvailable: !!latest && !!installed && compareVersions(latest.version, installed) > 0 };
  };
  return { check, download, active, state, versions };
}
function createOfficialPackages(options) {
  const made = new Map();
  return name => {
    if (!PACKAGES[name]) throw Error("Unknown official package: " + name);
    if (!made.has(name)) made.set(name, createOfficialPackage(name, options));
    return made.get(name);
  };
}
module.exports = { createOfficialPackages, fromApi, fromFeed, PACKAGES };
