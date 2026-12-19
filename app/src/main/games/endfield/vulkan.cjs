const i18n = require("../../../shared/i18n/core.cjs");
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const os = require('node:os');
const { compareVersions } = require('../../install/component-updates.cjs');
const { uidSettings, setUidSetting, nativeOptions, setNativeOption } = require('./native-settings.cjs');
const { supportsNames } = require('./native-runtime.cjs');
const { createRuntimeReader } = require('./native-runtime-reader.cjs');
const {
  hasUnsafeApproval,
  loadBundle,
  peVersion,
  replaceFiles,
  FORK_MARK,
  runtimeBackend
} = require("../../install/mi-forks.cjs");
const RUNTIME = 'd3d11.dll';
const supportsUid = local => local.backend === 'vulkan-native' && compareVersions(local.nativeVersion, '0.1.0.89') >= 0;
const supportsOptions = local => local.backend === 'vulkan-native' && compareVersions(local.nativeVersion, '0.1.0.206') >= 0;
const laterOptions = local => [['proportions', '0.1.0.209'], ['no_fade', '0.1.0.212'], ['radial_blur', '0.1.0.216'], ['lod0', '0.1.0.220']]
  .filter(([, version]) => compareVersions(local.nativeVersion, version) >= 0).map(([key]) => key);
const hash = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
const isFile = file => {
  try {
    return !!file && fs.statSync(file).isFile();
  } catch {
    return false;
  }
};
// The Launcher passes this field to the game. Other words in it stay; only the renderer choice moves.
function rendererArgument(value, vulkan) {
  const others = String(value ?? '').split(/\s+/).filter(word => word && !/^-force-(?:d3d11|d3d12|vulkan)$/i.test(word));
  return (vulkan ? others : ['-force-d3d11', ...others]).join(' ');
}
function createEfmiVulkanService({
  resolveInstallation,
  packages,
  miForks,
  bundleRoots,
  // The fork's own releases of this runtime: the newer of the bundled copy and a downloaded one.
  forkPackage,
  nativePackage,
  assertStopped,
  readPresent,
  notifyChanged = () => {},
  userName = os.userInfo().username
}) {
  let busy = false;
  const inspectRuntime = createRuntimeReader();
  const roots = () => typeof bundleRoots === 'function' ? bundleRoots() : bundleRoots;
  function forkBundle() {
    const bundle = forkPackage ? forkPackage.active() : loadBundle(roots(), 'xxmi-runtime-vulkan', 'XXMI-Libs-Vulkan');
    if (!bundle.files[RUNTIME] || bundle.manifest.backend !== 'vulkan') throw Error(i18n.t("backend.efmiVulkan.invalidFork"));
    return bundle;
  }
  const tryFork = () => {
    try {
      return forkBundle();
    } catch {
      return null;
    }
  };
  function nativeBundle() {
    try {
      return nativePackage?.active() || null;
    } catch {
      return null;
    }
  }
  function installation() {
    const found = resolveInstallation();
    if (!found?.miRoot || !found.launcherRoot) return { miRoot: '', launcherRoot: '', gamePath: found?.gamePath || '' };
    return found;
  }
  const configFile = root => path.join(root, 'XXMI Launcher Config.json');
  function readConfig(root) {
    return JSON.parse(fs.readFileSync(configFile(root), 'utf8').replace(/^﻿/, ''));
  }
  function writeArgument(root, vulkan) {
    const config = readConfig(root);
    if (!config.Importers?.EFMI?.Importer) throw Error(i18n.t("backend.efmiVulkan.launcherConfigMissing"));
    const next = rendererArgument(config.Importers.EFMI.Importer.d3d11_mode_cmd_args, vulkan);
    if (config.Importers.EFMI.Importer.d3d11_mode_cmd_args === next) return false;
    config.Importers.EFMI.Importer.d3d11_mode_cmd_args = next;
    const temporary = configFile(root) + '.qaqr-update-' + crypto.randomUUID();
    try {
      fs.writeFileSync(temporary, JSON.stringify(config, null, 4));
      fs.renameSync(temporary, configFile(root));
    } finally {
      if (fs.existsSync(temporary)) fs.unlinkSync(temporary);
    }
    return true;
  }
  // The libraries the runtimes bring along. Only copies this manager recognises are removed again.
  function knownLibraries(fork) {
    const known = new Map();
    const add = (name, digest) => {
      if (name !== RUNTIME && /\.dll$/i.test(name)) known.set(name, [...(known.get(name) || []), digest]);
    };
    for (const info of [packages.selected(), packages.pending()]) if (info) for (const [name, digest] of Object.entries(info.files)) add(name, digest);
    if (fork) for (const [name, digest] of Object.entries(fork.manifest.files)) add(name, digest);
    return known;
  }
  // Local state comes from the file on disk; the channel of a running game is whatever it loaded from there.
  function readLocal(root, fork, native) {
    const file = path.join(root, RUNTIME);
    if (!isFile(file)) return { backend: 'dx11', enabled: false, channel: null };
    const bytes = fs.readFileSync(file), current = hash(bytes);
    const backend = runtimeBackend(bytes);
    if (backend === 'dx11') return { backend, enabled: false, channel: null };
    if (backend === 'vulkan-native') return {
      backend, enabled: true, channel: 'native', nativeVersion: peVersion(bytes),
      nativeOutdated: !!native && current !== native.manifest.files[RUNTIME]
    };
    if (fork && fork.manifest.files[RUNTIME] === current) return { backend, enabled: true, channel: 'fork' };
    if (packages.selected().files[RUNTIME] === current || packages.pending()?.files[RUNTIME] === current) return { backend, enabled: true, channel: 'official' };
    return { backend, enabled: true, channel: bytes.includes(FORK_MARK) ? 'outdated' : 'other' };
  }
  async function status() {
    const { miRoot, launcherRoot, gamePath } = installation();
    const checks = [];
    const check = (id, title, ok, message) => checks.push({ id, title, ok: !!ok, message });
    const fork = tryFork();
    const native = nativeBundle();
    const hasMi = !!miRoot && isFile(path.join(miRoot, 'd3dx.ini')) && isFile(path.join(miRoot, RUNTIME));
    const local = hasMi ? readLocal(miRoot, fork, native) : { backend: 'dx11', enabled: false, channel: null };
    check('game', i18n.t("backend.efmiVulkan.gameTitle"), isFile(gamePath), gamePath || i18n.t("backend.efmiVulkan.gameRequired"));
    check('mi', i18n.t("backend.efmiVulkan.miTitle"), hasMi, miRoot || i18n.t("backend.efmiVulkan.miRequired"));
    const approval = hasMi && hasUnsafeApproval(launcherRoot, 'EFMI', userName);
    check('approval', 'Unsafe Mode', approval, i18n.t(approval ? "backend.efmiVulkan.approvalGranted" : "backend.efmiVulkan.approvalRequired"));
    if (hasMi && local.enabled) {
      let argument;
      try {
        argument = readConfig(launcherRoot).Importers?.EFMI?.Importer?.d3d11_mode_cmd_args;
      } catch {
        argument = null;
      }
      const cleared = !/-force-d3d11/i.test(argument ?? '-force-d3d11');
      check('argument', i18n.t("backend.efmiVulkan.argumentTitle"), cleared, i18n.t(cleared ? "backend.efmiVulkan.argumentCleared" : "backend.efmiVulkan.argumentPresent"));
    }
    const present = await readPresent();
    const presentKey = present.vendor !== 'nvidia' ? (present.vendor === 'other' ? 'presentOtherVendor' : 'presentUnknown') : present.value === 0 ? 'presentNative' : present.value === 1 ? 'presentLayered' : 'presentAuto';
    const nativeChecks = [...checks, {
      id: 'gpu', title: 'NVIDIA', ok: present.vendor === 'nvidia',
      message: present.vendor === 'nvidia' ? present.gpu || 'NVIDIA' : i18n.t("backend.efmiVulkan.nativeGpu")
    }];
    const bridgeChecks = [...checks, {
      id: 'present', title: i18n.t("backend.efmiVulkan.presentTitle"),
      ok: present.vendor === 'nvidia' && present.value !== 0, message: i18n.t(`backend.efmiVulkan.${presentKey}`)
    }];
    const activeChecks = local.backend === 'vulkan-native' ? nativeChecks : bridgeChecks;
    const dx11 = hasMi && !local.enabled ? miForks.status('endfield').components?.find(item => item.id === 'runtime') : null;
    return {
      success: true,
      ...local,
      uid: supportsUid(local) ? uidSettings(miRoot) : null,
      names: supportsUid(local) && supportsNames(local.nativeVersion) ? uidSettings(miRoot, true) : null,
      options: supportsOptions(local) ? nativeOptions(miRoot, laterOptions(local)) : null,
      ready: activeChecks.every(item => item.ok),
      checks: activeChecks,
      bridgeChecks,
      nativeChecks,
      confirmReplace: dx11?.confirmReplace === true,
      sources: {
        official: { version: packages.selected().version },
        native: native ? { version: native.manifest.version, build: native.manifest.sourceCommit.slice(0, 12) } : null,
        fork: fork ? { version: fork.manifest.version || null, build: fork.manifest.sourceCommit.slice(0, 12) } : null
      },
      updates: packages.state(),
      forkUpdates: forkPackage ? forkPackage.state(fork?.manifest.version) : null,
      nativeUpdates: nativePackage?.state(native?.manifest.version) || null,
      paths: { mi: miRoot, game: gamePath, launcher: launcherRoot }
    };
  }
  async function locked(action) {
    if (busy) throw Error(i18n.t("backend.efmiVulkan.operationInProgress"));
    busy = true;
    try {
      const result = await action();
      notifyChanged();
      return result;
    } finally {
      busy = false;
    }
  }
  async function runtime() {
    try {
      const { miRoot } = installation();
      if (!miRoot || !isFile(path.join(miRoot, 'd3dx.ini'))) return { success: false };
      const native = nativeBundle();
      const local = readLocal(miRoot, null, native);
      const summary = await inspectRuntime(miRoot, local, native?.manifest, { complete: true });
      return summary ? { success: true, runtime: summary } : { success: false };
    } catch {
      return { success: false };
    }
  }
  function setUid(change) {
    return locked(() => {
      // A downloaded update or a preview tab says nothing about the DLL in use.
      const { miRoot } = installation();
      const local = miRoot && readLocal(miRoot);
      if (!local || !isFile(path.join(miRoot, 'd3dx.ini')) || !supportsUid(local)) {
        throw Error(i18n.t('backend.efmiVulkan.uidUnavailable'));
      }
      setUidSetting(miRoot, change, supportsNames(local.nativeVersion));
      return status();
    });
  }
  function setOption(change) {
    return locked(() => {
      const { miRoot } = installation();
      const local = miRoot && readLocal(miRoot);
      if (!local || !isFile(path.join(miRoot, 'd3dx.ini')) || !supportsOptions(local)) {
        throw Error(i18n.t('backend.efmiVulkan.optionsUnavailable'));
      }
      setNativeOption(miRoot, change, laterOptions(local));
      return status();
    });
  }
  async function vulkanFiles(channel, fork, info) {
    if (channel === 'fork') {
      if (!fork) throw Error(i18n.t("backend.efmiVulkan.forkMissing"));
      return new Map(Object.keys(fork.manifest.files).filter(name => /\.dll$/i.test(name)).map(name => [name, fs.readFileSync(fork.files[name])]));
    }
    return packages.ensure(info);
  }
  function apply(root, launcherRoot, files, vulkan) {
    const relatives = [...files.keys()];
    const before = relatives.map(relative => ({
      relative,
      bytes: fs.existsSync(path.join(root, relative)) ? fs.readFileSync(path.join(root, relative)) : null
    }));
    replaceFiles(root, relatives.map(relative => ({ relative, bytes: files.get(relative) })));
    try {
      writeArgument(launcherRoot, vulkan);
    } catch (error) {
      replaceFiles(root, before);
      throw error;
    }
  }
  function requireReady(state, ids, checks = state.checks) {
    const blocked = checks.filter(item => ids.includes(item.id) && !item.ok);
    if (blocked.length) throw Error(blocked.map(item => `${item.title}：${item.message}`).join('\n'));
  }
  function withoutBridge(root, fork, bytes) {
    const files = new Map([[RUNTIME, bytes]]);
    for (const [name, digests] of knownLibraries(fork)) {
      const file = path.join(root, name);
      if (isFile(file) && digests.includes(hash(fs.readFileSync(file)))) files.set(name, null);
    }
    return files;
  }
  function nativeFiles(root, fork) {
    const native = nativeBundle();
    if (!native) throw Error(i18n.t("backend.efmiVulkan.nativeMissing"));
    return withoutBridge(root, fork, fs.readFileSync(native.files[RUNTIME]));
  }
  async function setEnabled(enabled, options) {
    if (typeof enabled !== 'boolean') throw Error(i18n.t("backend.efmiVulkan.invalidValue"));
    return setBackend(enabled ? 'vulkan' : 'dx11', options);
  }
  async function setBackend(backend, { confirmed = false } = {}) {
    if (!['dx11', 'vulkan', 'vulkan-native'].includes(backend)) throw Error(i18n.t("backend.efmiVulkan.invalidValue"));
    const enabled = backend !== 'dx11';
    return locked(async () => {
      const state = await status();
      const { mi: root, launcher: launcherRoot } = state.paths;
      if (state.backend === backend) {
        if (root) writeArgument(launcherRoot, enabled);
        return { success: true, enabled, backend };
      }
      const fork = tryFork();
      if (enabled) {
        const native = backend === 'vulkan-native';
        if (native) requireReady(state, ['game', 'mi', 'approval', 'gpu'], state.nativeChecks);
        else requireReady(state, ['game', 'mi', 'approval']);
        if (state.confirmReplace && !confirmed) throw Error(i18n.t("backend.efmiVulkan.confirmRequired"));
        const channel = native ? 'native' : fork ? 'fork' : 'official';
        const files = native ? nativeFiles(root, fork) : await vulkanFiles(channel, fork);
        await assertStopped(state.paths);
        apply(root, launcherRoot, files, true);
        return { success: true, enabled, backend, channel, restartRequired: true };
      }
      requireReady(state, ['mi']);
      const target = miForks.dx11Runtime('endfield', ['fork', 'native'].includes(state.channel) ? 'fork' : 'official');
      const files = withoutBridge(root, fork, target.bytes);
      await assertStopped(state.paths);
      apply(root, launcherRoot, files, false);
      return { success: true, enabled, backend, channel: target.channel, restartRequired: true };
    });
  }
  async function setChannel(target) {
    if (!['official', 'fork'].includes(target)) throw Error(i18n.t("backend.efmiVulkan.invalidValue"));
    return locked(async () => {
      const state = await status();
      if (state.backend !== 'vulkan') throw Error(i18n.t("backend.efmiVulkan.notEnabled"));
      requireReady(state, ['approval']);
      if (state.channel === target) return { success: true, channel: target };
      const files = await vulkanFiles(target, tryFork());
      await assertStopped(state.paths);
      apply(state.paths.mi, state.paths.launcher, files, true);
      return { success: true, channel: target, restartRequired: true };
    });
  }
  async function checkUpdates(options) {
    await Promise.all([packages.checkUpdates(), forkPackage?.check(options), nativePackage?.check(options)]);
    return status();
  }
  async function updateNative() {
    return locked(async () => {
      const state = await status();
      const inUse = state.backend === 'vulkan-native';
      if (!state.nativeUpdates?.updateAvailable && !state.nativeOutdated) throw Error(i18n.t("backend.efmiVulkan.alreadyCurrent"));
      if (inUse) {
        requireReady(state, ['mi', 'approval', 'gpu']);
        await assertStopped(state.paths);
      }
      if (state.nativeUpdates?.updateAvailable) await nativePackage.update(state.sources.native?.version);
      if (inUse) apply(state.paths.mi, state.paths.launcher, nativeFiles(state.paths.mi, tryFork()), true);
      const next = await status();
      return { ...next, updated: next.sources.native?.version, applied: inUse, restartRequired: inUse };
    });
  }
  // Takes the fix the fork released last. One that is in use is replaced with it, so the game has to be
  // closed before anything is downloaded; the official runtime is left in place.
  async function updateFork() {
    return locked(async () => {
      if (!forkPackage) throw Error(i18n.t("backend.efmiVulkan.alreadyCurrent"));
      const state = await status();
      const inUse = state.enabled && ['fork', 'outdated'].includes(state.channel);
      if (inUse) {
        requireReady(state, ['approval']);
        await assertStopped(state.paths);
      }
      const installed = await forkPackage.update(tryFork()?.manifest.version);
      if (inUse) apply(state.paths.mi, state.paths.launcher, await vulkanFiles('fork', tryFork()), true);
      return { ...await status(), updated: installed.version, applied: inUse, restartRequired: inUse };
    });
  }
  async function update() {
    return locked(async () => {
      const state = await status();
      const info = packages.pending();
      if (!state.updates.updateAvailable || !info) throw Error(i18n.t("backend.efmiVulkan.alreadyCurrent"));
      const files = await packages.ensure(info);
      if (state.enabled && state.channel === 'official') {
        await assertStopped(state.paths);
        apply(state.paths.mi, state.paths.launcher, files, true);
      }
      packages.commit(info);
      return status();
    });
  }
  // The launch reads the DLL on disk, so the renderer the game is told to use can never disagree with it.
  async function prepareLaunch() {
    const { miRoot, launcherRoot } = installation();
    if (!miRoot || !isFile(path.join(miRoot, RUNTIME))) return { vulkan: false };
    const { enabled } = readLocal(miRoot, tryFork());
    if (enabled && !hasUnsafeApproval(launcherRoot, 'EFMI', userName)) throw Error(i18n.t("backend.efmiVulkan.approvalRequired"));
    try {
      writeArgument(launcherRoot, enabled);
    } catch (error) {
      // Without the field the Launcher defaults to DX11, which is only wrong for the Vulkan runtime.
      if (enabled) throw error;
    }
    return { vulkan: enabled };
  }
  return {
    status,
    runtime,
    setBackend,
    setUid,
    setOption,
    updateNative,
    setEnabled,
    setChannel,
    checkUpdates,
    update,
    updateFork,
    prepareLaunch
  };
}
async function assertEndfieldStopped({ launcher }, run) {
  const bin = launcher ? path.join(launcher, 'Resources', 'Bin') : '';
  const literal = value => "'" + String(value).replace(/'/g, "''") + "'";
  const count = await run(`$ErrorActionPreference='Stop'; $bin=${literal(bin)}; @(Get-Process | Where-Object { $_.ProcessName -eq 'Endfield' -or ($bin -and $_.Path -and [IO.Path]::GetDirectoryName($_.Path) -eq $bin) }).Count`);
  if (String(count).trim() !== '0') throw Error(i18n.t("backend.efmiVulkan.closeGameFirst"));
}
module.exports = {
  createEfmiVulkanService,
  assertEndfieldStopped,
  rendererArgument
};
