"use strict";

// 3DMigoto importers that QAQR runs itself: EFMRLoader starts the game and loads the d3d11.dll of the importer's folder
// into it (createLoaderLaunch). An importer whose files all ship with QAQR also has its folder put together here
// (createImporterLauncher); those with official releases of their own are in games/importers.
//
// The folder is the importer's root: d3d11.dll, d3dx.ini and Core/ from the packages, next to the user's Mods,
// d3dx_user.ini and QAQR's bridges (qaqm/). Only files of the packages are written. d3dx.ini comes from the package
// once; from then on it is the user's, and a launch changes nothing in it but the name of the game's executable.
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");
const i18n = require("../../shared/i18n/core.cjs");
const { bundleDirectory, peVersion, replaceFiles } = require("../install/mi-forks.cjs");
const RUNTIME = "d3d11.dll", CONFIG = "d3dx.ini", LOADER = "EFMRLoader.exe", STATUS = "loader-status.json";
const ELEVATION_REQUIRED = 740, ALREADY_EXISTS = 183;
const hash = bytes => crypto.createHash("sha256").update(bytes).digest("hex");
const isFile = file => {
  try {
    return !!file && fs.statSync(file).isFile();
  } catch {
    return false;
  }
};
const fileHash = file => isFile(file) ? hash(fs.readFileSync(file)) : null;

// A package that only ships with the installation, in the shape the component packages of the forks have.
function bundledPackage(roots, name, source) {
  return {
    active() {
      const directory = bundleDirectory(roots(), name);
      const manifest = JSON.parse(fs.readFileSync(path.join(directory, "component.json"), "utf8"));
      const files = Object.fromEntries(Object.keys(manifest.files || {}).map(relative => [relative, path.resolve(directory, relative)]));
      const intact = ([relative, file]) => file.startsWith(directory + path.sep) && fileHash(file) === manifest.files[relative];
      if (manifest.source !== source || !/^[a-f0-9]{40}$/.test(manifest.sourceCommit || "") || !Object.entries(files).every(intact)) throw Error(`Invalid component package: ${name}`);
      return { manifest, files };
    }
  };
}

// Sets one value in the text of an ini file as 3DMigoto finds it: in the first section of that name, on the first
// line with that key. Everything else, line endings and comments included, stays as it is.
const SECTION = /^(?:\uFEFF|\xEF\xBB\xBF)?[ \t]*\[([^\]\r\n]*)\][ \t]*(?:[;#][^\r\n]*)?[\r\n]*$/;
const ENTRY = /^([ \t]*([^;#=\s][^=\r\n]*?)[ \t]*=[ \t]*)([^\r\n]*)([\r\n]*)$/;
function setIniValue(text, section, key, value) {
  const lines = text.match(/[^\r\n]*(?:\r\n|\r|\n|$)/g).filter(Boolean);
  const newline = /\r\n|\r|\n/.exec(text)?.[0] || "\r\n", added = `${key} = ${value}${newline}`;
  const ended = line => /[\r\n]$/.test(line) ? line : line + newline;
  const sectionOf = line => SECTION.exec(line)?.[1].trim().toLowerCase();
  const start = lines.findIndex(line => sectionOf(line) === section.toLowerCase());
  if (start < 0) return (text && ended(text)) + `[${section}]${newline}` + added;
  for (let index = start + 1; index < lines.length && sectionOf(lines[index]) === undefined; index++) {
    const [, head, name, current, end] = ENTRY.exec(lines[index]) || [];
    if (name?.toLowerCase() !== key.toLowerCase()) continue;
    if (current.trim().toLowerCase() === value.toLowerCase()) return text;
    lines[index] = head + value + end;
    return lines.join("");
  }
  lines.splice(start, 1, ended(lines[start]), added);
  return lines.join("");
}
// latin1 keeps every byte of a file whose encoding is the user's business.
const editIni = (bytes, ...change) => Buffer.from(setIniValue(bytes.toString("latin1"), ...change), "latin1");
// "global $version = 0.50" is 0.5.0, in every importer's Core.
function coreVersion(file) {
  const match = isFile(file) && /^global\s+\$(?:\w+_)?version\s*=\s*(\d+)\.(\d)(\d*)/m.exec(fs.readFileSync(file, "utf8"));
  return match ? `${match[1]}.${match[2]}.${match[3] || 0}` : null;
}

// Starts games through EFMRLoader, which reports in loader-status.json beside the runtime.
function createLoaderLaunch({
  // The package with EFMRLoader.exe, which runs from where it lies.
  loaderPackage,
  // (executable, workingDirectory, args) => { success, error }, with administrator rights.
  startLoader,
  // The i18n group with packageMissing, gameRequired, loaderFailed, loaderElevation and loaderBusy.
  texts,
  // Longer than the loader itself waits: a minute for the game's process and 90 seconds for the hook.
  launchTimeout = 160000,
  pollInterval = 100,
  sleep = ms => new Promise(resolve => setTimeout(resolve, ms)),
  now = Date.now
}) {
  const fail = (key, values) => Error(i18n.t(`${texts}.${key}`, values));
  async function readLoaderStatus(file, request) {
    try {
      const state = JSON.parse(fs.readFileSync(file, "utf8"));
      return state?.request === request ? state : null;
    } catch {
      return null; // Not written yet, or caught mid-write.
    }
  }
  // `root` is the importer's folder. `launchParent` is the launcher process a game insists on as its parent, `process`
  // the program that gets the runtime when the one started only opens it, `folder` another working folder. `method` is
  // "hook" for 3DMigoto's CBT hook, `start` "shell" or "manual". `earlier` and `libraries` are DLLs of other tools to
  // load before and after the runtime; `skipped` tells that one did not load.
  return async function launch({ root, gamePath, launchParent = null, process = null, method = null, start = null, folder = null, args = [], earlier = [], libraries = [] }) {
    if (!isFile(gamePath)) throw fail("gameRequired");
    let loader;
    try {
      loader = loaderPackage.active().files[LOADER];
    } catch { /* Said below. */ }
    if (!loader) throw fail("packageMissing");
    const status = path.join(root, STATUS), request = crypto.randomUUID();
    fs.rmSync(status, { force: true });
    const option = (name, value) => value ? [name, value] : [];
    const started = await startLoader(loader, root, ["--game", gamePath, "--dll", path.join(root, RUNTIME), "--request", request,
      ...option("--launch", launchParent), ...option("--process", process), ...option("--method", method),
      ...option("--start", start), ...option("--folder", folder),
      ...earlier.flatMap(file => ["--before", file]), ...libraries.flatMap(file => ["--with", file]),
      ...args.flatMap(word => ["--arg", word])]);
    if (!started?.success) throw fail("loaderFailed", { code: started?.error || "start" });
    const deadline = now() + launchTimeout;
    while (now() < deadline) {
      const state = await readLoaderStatus(status, request);
      if (state?.state === "waiting") return { success: true, waiting: true };
      if (state?.state === "loaded") return { success: true, pid: state.pid, ...(state.error ? { skipped: state.error } : {}) };
      if (state?.state === "error") throw state.error === ELEVATION_REQUIRED ? fail("loaderElevation") : method === "hook" && state.error === ALREADY_EXISTS ? fail("loaderBusy") : fail("loaderFailed", { code: state.error });
      await sleep(pollInterval);
    }
    throw fail("loaderFailed", { code: "timeout" });
  };
}

function createImporterLauncher({
  root,
  // Component packages: `runtimePackage` holds d3d11.dll, `corePackage` Core/ and the default d3dx.ini, and
  // `loaderPackage` EFMRLoader.exe, which runs from where it lies.
  runtimePackage, corePackage, loaderPackage,
  // The Core script that carries its version, relative to the root.
  coreScript,
  // [section, key, value] to set in the package's d3dx.ini when it is first put in place.
  defaults = [],
  // Rejects while the game has the folder's files open.
  assertStopped,
  startLoader,
  // The i18n group of createLoaderLaunch, with operationInProgress.
  texts,
  notifyChanged = () => {},
  ...timing
}) {
  root = path.resolve(root);
  const start = createLoaderLaunch({ loaderPackage, startLoader, texts, launchTimeout: 30000, ...timing });
  let busy = false;
  const at = relative => path.join(root, relative);
  const fail = (key, values) => Error(i18n.t(`${texts}.${key}`, values));
  const active = source => {
    try {
      return source.active();
    } catch {
      return null;
    }
  };
  // Per package, the files it puts into the root. d3dx.ini is left out: it differs as soon as anyone edits it.
  function parts() {
    const pick = (source, wanted) => {
      const bundle = active(source);
      if (!bundle) return null;
      return { build: bundle.manifest.sourceCommit.slice(0, 12), files: bundle.files, digests: Object.entries(bundle.manifest.files).filter(([relative]) => wanted(relative)) };
    };
    return { runtime: pick(runtimePackage, relative => relative === RUNTIME), core: pick(corePackage, relative => relative !== CONFIG) };
  }
  const changed = part => part.digests.filter(([relative, digest]) => fileHash(at(relative)) !== digest).map(([relative]) => relative);
  const installed = () => [RUNTIME, CONFIG, coreScript].every(name => isFile(at(name)));
  // What the folder holds. `build` names the package a part came from, and is null for any other files.
  function inspect() {
    if (!installed()) return { installed: false, outdated: false, runtime: { version: null, build: null }, core: { version: null, build: null } };
    const { runtime, core } = parts();
    const build = part => part && !changed(part).length ? part.build : null;
    const state = {
      installed: true,
      runtime: { version: peVersion(fs.readFileSync(at(RUNTIME))), build: build(runtime) },
      core: { version: coreVersion(at(coreScript)), build: build(core) }
    };
    return { ...state, outdated: !state.runtime.build || !state.core.build };
  }
  async function locked(action) {
    if (busy) throw fail("operationInProgress");
    busy = true;
    try {
      const result = await action();
      notifyChanged();
      return result;
    } finally {
      busy = false;
    }
  }
  // Only what differs from the packages is written, so an intact folder is left alone.
  async function installFiles() {
    const { runtime, core } = parts();
    if (!runtime?.files[RUNTIME] || !core?.files[CONFIG]) throw fail("packageMissing");
    const plans = [runtime, core].flatMap(part => changed(part).map(relative => ({ relative, bytes: fs.readFileSync(part.files[relative]) })));
    if (!isFile(at(CONFIG))) {
      plans.push({ relative: CONFIG, bytes: defaults.reduce((bytes, change) => editIni(bytes, ...change), fs.readFileSync(core.files[CONFIG])) });
    }
    if (plans.length) {
      await assertStopped();
      fs.mkdirSync(root, { recursive: true });
      replaceFiles(root, plans);
    }
    fs.mkdirSync(at("Mods"), { recursive: true });
  }
  const install = () => locked(installFiles);
  // Brings the folder up to the packages and names the game in d3dx.ini: the runtime unloads itself from any other
  // executable. Runs before the bridges, which write into the folder.
  const prepareLaunch = ({ target }) => locked(async () => {
    await installFiles();
    const bytes = fs.readFileSync(at(CONFIG)), next = editIni(bytes, "Loader", "target", target);
    if (!next.equals(bytes)) replaceFiles(root, [{ relative: CONFIG, bytes: next }]);
  });
  const launch = options => start({ root, ...options });
  return { root, installed, inspect, install, prepareLaunch, launch };
}

module.exports = { createImporterLauncher, createLoaderLaunch, bundledPackage, setIniValue, coreVersion, isFile, RUNTIME, CONFIG, LOADER };
