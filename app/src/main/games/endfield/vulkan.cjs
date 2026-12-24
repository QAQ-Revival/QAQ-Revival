const i18n = require("../../../shared/i18n/core.cjs");
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const {
  loadBundle,
  replaceFiles,
  FORK_MARK,
  runtimeBackend
} = require("../../install/mi-forks.cjs");
const RUNTIME = 'd3d11.dll';
const hash = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
const isFile = file => {
  try {
    return !!file && fs.statSync(file).isFile();
  } catch {
    return false;
  }
};
function createEfmiVulkanService({
  resolveInstallation,
  packages,
  miForks,
  bundleRoots,
  // The fork's own releases of this runtime: the newer of the bundled copy and a downloaded one.
  forkPackage,
  assertStopped,
  readPresent,
  notifyChanged = () => {}
}) {
  let busy = false;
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
  function installation() {
    const found = resolveInstallation();
    return { miRoot: found?.miRoot || '', gamePath: found?.gamePath || '' };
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
  function readLocal(root, fork) {
    const file = path.join(root, RUNTIME);
    if (!isFile(file)) return { backend: 'dx11', enabled: false, channel: null };
    const bytes = fs.readFileSync(file), current = hash(bytes);
    const backend = runtimeBackend(bytes);
    if (backend === 'dx11') return { backend, enabled: false, channel: null };
    // The native runtime this folder held before it became EFMR. The start-up migration moves it out; until then it
    // is reported as it is, and switching to DX11 replaces it.
    if (backend === 'vulkan-native') return { backend, enabled: true, channel: 'native', legacyNative: true };
    if (fork && fork.manifest.files[RUNTIME] === current) return { backend, enabled: true, channel: 'fork' };
    if (packages.selected().files[RUNTIME] === current || packages.pending()?.files[RUNTIME] === current) return { backend, enabled: true, channel: 'official' };
    return { backend, enabled: true, channel: bytes.includes(FORK_MARK) ? 'outdated' : 'other' };
  }
  async function status() {
    const { miRoot, gamePath } = installation();
    const checks = [];
    const check = (id, title, ok, message) => checks.push({ id, title, ok: !!ok, message });
    const fork = tryFork();
    const hasMi = !!miRoot && isFile(path.join(miRoot, 'd3dx.ini')) && isFile(path.join(miRoot, RUNTIME));
    const local = hasMi ? readLocal(miRoot, fork) : { backend: 'dx11', enabled: false, channel: null };
    check('game', i18n.t("backend.efmiVulkan.gameTitle"), isFile(gamePath), gamePath || i18n.t("backend.efmiVulkan.gameRequired"));
    check('mi', i18n.t("backend.efmiVulkan.miTitle"), hasMi, miRoot || i18n.t("backend.efmiVulkan.miRequired"));
    const present = await readPresent();
    const presentKey = present.vendor !== 'nvidia' ? (present.vendor === 'other' ? 'presentOtherVendor' : 'presentUnknown') : present.value === 0 ? 'presentNative' : present.value === 1 ? 'presentLayered' : 'presentAuto';
    const bridgeChecks = [...checks, {
      id: 'present', title: i18n.t("backend.efmiVulkan.presentTitle"),
      ok: present.vendor === 'nvidia' && present.value !== 0, message: i18n.t(`backend.efmiVulkan.${presentKey}`)
    }];
    const dx11 = hasMi && !local.enabled ? miForks.status('endfield').components?.find(item => item.id === 'runtime') : null;
    return {
      success: true,
      ...local,
      ready: bridgeChecks.every(item => item.ok),
      checks: bridgeChecks,
      bridgeChecks,
      confirmReplace: dx11?.confirmReplace === true,
      sources: {
        official: { version: packages.selected().version },
        fork: fork ? { version: fork.manifest.version || null, build: fork.manifest.sourceCommit.slice(0, 12) } : null
      },
      updates: packages.state(),
      forkUpdates: forkPackage ? forkPackage.state(fork?.manifest.version) : null,
      paths: { mi: miRoot, game: gamePath }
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
  async function vulkanFiles(channel, fork, info) {
    if (channel === 'fork') {
      if (!fork) throw Error(i18n.t("backend.efmiVulkan.forkMissing"));
      return new Map(Object.keys(fork.manifest.files).filter(name => /\.dll$/i.test(name)).map(name => [name, fs.readFileSync(fork.files[name])]));
    }
    return packages.ensure(info);
  }
  const replaceAll = (root, files) => replaceFiles(root, [...files].map(([relative, bytes]) => ({ relative, bytes })));
  function requireReady(state, ids) {
    const blocked = state.checks.filter(item => ids.includes(item.id) && !item.ok);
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
  async function setEnabled(enabled, options) {
    if (typeof enabled !== 'boolean') throw Error(i18n.t("backend.efmiVulkan.invalidValue"));
    return setBackend(enabled ? 'vulkan' : 'dx11', options);
  }
  async function setBackend(backend, { confirmed = false } = {}) {
    if (!['dx11', 'vulkan'].includes(backend)) throw Error(i18n.t("backend.efmiVulkan.invalidValue"));
    const enabled = backend !== 'dx11';
    return locked(async () => {
      const state = await status();
      const root = state.paths.mi;
      if (state.backend === backend) return { success: true, enabled, backend };
      const fork = tryFork();
      if (enabled) {
        requireReady(state, ['game', 'mi']);
        if (state.confirmReplace && !confirmed) throw Error(i18n.t("backend.efmiVulkan.confirmRequired"));
        const channel = fork ? 'fork' : 'official';
        const files = await vulkanFiles(channel, fork);
        await assertStopped(state.paths);
        replaceAll(root, files);
        return { success: true, enabled, backend, channel, restartRequired: true };
      }
      requireReady(state, ['mi']);
      const target = miForks.dx11Runtime('endfield', ['fork', 'native'].includes(state.channel) ? 'fork' : 'official');
      const files = withoutBridge(root, fork, target.bytes);
      await assertStopped(state.paths);
      replaceAll(root, files);
      return { success: true, enabled, backend, channel: target.channel, restartRequired: true };
    });
  }
  async function setChannel(target) {
    if (!['official', 'fork'].includes(target)) throw Error(i18n.t("backend.efmiVulkan.invalidValue"));
    return locked(async () => {
      const state = await status();
      if (state.backend !== 'vulkan') throw Error(i18n.t("backend.efmiVulkan.notEnabled"));
      if (state.channel === target) return { success: true, channel: target };
      const files = await vulkanFiles(target, tryFork());
      await assertStopped(state.paths);
      replaceAll(state.paths.mi, files);
      return { success: true, channel: target, restartRequired: true };
    });
  }
  async function checkUpdates(options) {
    await Promise.all([packages.checkUpdates(), forkPackage?.check(options)]);
    return status();
  }
  // Takes the fix the fork released last. One that is in use is replaced with it, so the game has to be
  // closed before anything is downloaded; the official runtime is left in place.
  async function updateFork() {
    return locked(async () => {
      if (!forkPackage) throw Error(i18n.t("backend.efmiVulkan.alreadyCurrent"));
      const state = await status();
      const inUse = state.enabled && ['fork', 'outdated'].includes(state.channel);
      if (inUse) await assertStopped(state.paths);
      const installed = await forkPackage.update(tryFork()?.manifest.version);
      if (inUse) replaceAll(state.paths.mi, await vulkanFiles('fork', tryFork()));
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
        replaceAll(state.paths.mi, files);
      }
      packages.commit(info);
      return status();
    });
  }
  return {
    status,
    setBackend,
    setEnabled,
    setChannel,
    checkUpdates,
    update,
    updateFork
  };
}
// The XXMI Launcher writes into the same folder, for those who still open it.
async function assertEndfieldStopped(run) {
  const running = String(await run(`$ErrorActionPreference='Stop'; Get-Process | Where-Object { $_.ProcessName -in @('Endfield','XXMI Launcher') } | Select-Object -First 1 -ExpandProperty ProcessName`)).trim();
  if (running) throw Error(i18n.t("backend.efmiVulkan.closeGameFirst", { name: running === 'Endfield' ? i18n.t("backend.efmiVulkan.gameTitle") : running }));
}
module.exports = {
  createEfmiVulkanService,
  assertEndfieldStopped
};
