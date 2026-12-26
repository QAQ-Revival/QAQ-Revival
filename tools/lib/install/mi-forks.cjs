"use strict";

const { matchesSource } = require("./component-source.cjs");
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const i18n = require("../shared/i18n/core.cjs");
const RUNTIME_FILE = "d3d11.dll";
// Every build of the forks carries its repository in the version resource, so older builds still identify themselves.
// The DX11 fork is XXMI-Libs-Package and the Vulkan one XXMI-Libs-Vulkan, which was a branch of the former until 2026-11.
const FORK_MARKS = ["Mira-Tools", "QAQ-Revival"].map(owner => Buffer.from(`${owner}/XXMI-Libs-`, "utf16le"));
function hasForkMark(bytes) {
  return FORK_MARKS.some(mark => bytes.includes(mark));
}
// Only builds with the Vulkan backend read this setting, whichever branch or release they came from.
const VULKAN_MARK = Buffer.from("extended_rendering", "utf16le");
// The native Vulkan runtime as EFMI's d3d11.dll, before it became EFMR. Only recognised so it can be moved out.
const NATIVE_VULKAN_MARK = Buffer.from("QAQ-Revival/EF-Vulkan-Libs", "utf16le");
const EFMR_MARK = Buffer.from("QAQ-Revival/EFMR", "utf16le");
// Keep the legacy package ID "vulkan" for the DX12 bridge and its existing update catalog.
function runtimeBackend(bytes) {
  if (bytes.includes(NATIVE_VULKAN_MARK)) return "vulkan-native";
  return bytes.includes(VULKAN_MARK) ? "vulkan" : "dx11";
}
const hash = value => crypto.createHash("sha256").update(value).digest("hex");
const fileHash = file => fs.existsSync(file) ? hash(fs.readFileSync(file)) : null;
const error = (code, values) => Object.assign(Error(i18n.t(`settings.mi.fork.${code}`, values)), { code });
function plain(file) {
  for (let current = path.resolve(file); current !== path.dirname(current); current = path.dirname(current)) if (fs.existsSync(current) && fs.lstatSync(current).isSymbolicLink()) throw error("invalidBundle");
}
function bundleDirectory(roots, name) {
  const directory = roots.map(root => path.join(root, "local-components", name)).find(root => fs.existsSync(path.join(root, "component.json")));
  if (!directory) throw error("bundleMissing");
  return directory;
}
function loadBundle(roots, name, repository) {
  return loadBundleAt(bundleDirectory(roots, name), repository);
}
function loadBundleAt(directory, repository) {
  plain(directory);
  const manifest = JSON.parse(fs.readFileSync(path.join(directory, "component.json"), "utf8"));
  if (!matchesSource(manifest.source, `https://github.com/Mira-Tools/${repository}`) || !/^[a-f0-9]{40}$/.test(manifest.sourceCommit || "") || !manifest.files) throw error("invalidBundle");
  const files = {};
  for (const [relative, digest] of Object.entries(manifest.files)) {
    const file = path.resolve(directory, relative);
    if (!file.startsWith(directory + path.sep) || !/^[a-f0-9]{64}$/.test(digest)) throw error("invalidBundle");
    plain(file);
    if (fileHash(file) !== digest) throw error("invalidBundle");
    files[relative] = file;
  }
  return { manifest, files };
}

function peVersion(bytes) {
  const fixedInfo = bytes.indexOf(Buffer.from([0xbd, 0x04, 0xef, 0xfe]));
  if (fixedInfo < 0 || fixedInfo + 16 > bytes.length) return null;
  const high = bytes.readUInt32LE(fixedInfo + 8), low = bytes.readUInt32LE(fixedInfo + 12);
  return [high >>> 16, high & 0xffff, low >>> 16, low & 0xffff].join(".");
}

const runtimePackage = {
  name: "xxmi-runtime",
  repository: "Mira-Tools/XXMI-Libs-Package",
  load(directory, { downloaded = false } = {}) {
    const bundle = loadBundleAt(directory, "XXMI-Libs-Package");
    if (bundle.manifest.activityProtocol !== 1 || !bundle.files[RUNTIME_FILE] || !Array.isArray(bundle.manifest.compatibleRuntimeHashes)) throw error("invalidBundle");
    if (downloaded) {
      const bytes = fs.readFileSync(bundle.files[RUNTIME_FILE]);
      if (!hasForkMark(bytes) || runtimeBackend(bytes) !== "dx11" || peVersion(bytes) !== bundle.manifest.version) throw error("invalidBundle");
    }
    return bundle;
  },
  version(bundle) {
    if (!bundle.files[RUNTIME_FILE]) throw error("invalidBundle");
    return peVersion(fs.readFileSync(bundle.files[RUNTIME_FILE]));
  }
};

module.exports = { bundleDirectory, loadBundle, loadBundleAt, runtimePackage, hasForkMark, VULKAN_MARK, NATIVE_VULKAN_MARK, EFMR_MARK, runtimeBackend, peVersion, plain };
