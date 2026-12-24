const i18n = require("../../../shared/i18n/core.cjs");
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const {
  peInfo,
  samePath
} = require("./diagnostics.cjs");
const GAME_ID = 'genshin-impact';
const TWIN_EXE = /^[a-z][a-f0-9]{16}\.exe$/;
const sha = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
const shaPath = value => sha(Buffer.from(String(value).toLowerCase(), 'utf8'));
function normalizeSettings(value) {
  const source = value && typeof value === 'object' && !Array.isArray(value) ? value : {};
  return {
    twin: source.twin === true,
    manualStart: source.manualStart === true,
    injectMode: ['default', 'hook', 'direct'].includes(source.injectMode) ? source.injectMode : 'default',
    networkBlock: source.networkBlock === true,
    originalDll: source.originalDll === true,
    customDll: source.customDll === true
  };
}
function anyEnabled(settings, customDllPath) {
  return !!(settings.twin || settings.manualStart || settings.injectMode !== 'default' || settings.networkBlock || settings.originalDll || settings.customDll && typeof customDllPath === 'string' && customDllPath.trim());
}
function smallFile(file, limit = 2 * 1024 * 1024) {
  const stat = fs.statSync(file);
  if (!stat.isFile() || stat.size > limit) throw Error(i18n.t("backend.genshinAnticrash.unsupportedFile"));
  return fs.readFileSync(file);
}
function isDirectory(file) {
  try {
    return !!file && fs.statSync(file).isDirectory();
  } catch {
    return false;
  }
}
function writeAtomic(file, bytes) {
  const temporary = file + '.qaq-' + crypto.randomUUID();
  try {
    fs.writeFileSync(temporary, bytes, {
      flag: 'wx'
    });
    // Status polls can hold the destination open for a few milliseconds; Windows then
    // rejects renaming over it with EPERM. Brief synchronous retries close that window.
    const buffer = new Int32Array(new SharedArrayBuffer(4));
    for (let attempt = 0;; attempt++) {
      try {
        fs.renameSync(temporary, file);
        return;
      } catch (error) {
        if (!['EPERM', 'EACCES', 'EBUSY'].includes(error.code) || attempt >= 5) throw error;
        Atomics.wait(buffer, 0, 0, 50);
      }
    }
  } finally {
    if (fs.existsSync(temporary)) fs.unlinkSync(temporary);
  }
}
function randomTwinName(taken) {
  for (let attempt = 0; attempt < 32; attempt++) {
    const name = 'g' + crypto.randomBytes(8).toString('hex') + '.exe';
    if (TWIN_EXE.test(name) && !taken.includes(name.toLowerCase())) return name;
  }
  throw Error(i18n.t("backend.genshinAnticrash.randomNameUnavailable"));
}
function firewallRuleName(executable) {
  return 'Block ' + path.basename(executable, path.extname(executable)) + '-' + shaPath(executable).slice(0, 6) + path.extname(executable);
}
function createGenshinAntiCrashService({
  getGame,
  stateDir,
  assertStopped = async () => {},
  defaultCustomDllPath = '',
  runNetsh = async () => ({
    ok: false,
    error: i18n.t("backend.genshinAnticrash.firewallCommandUnavailable")
  }),
  isFirewallRulePresent = async () => true,
  isProcessNameRunning = async () => false,
  isElevated = () => true
}) {
  const sessionPath = path.join(stateDir, 'session.json');
  const backupRoot = path.join(stateDir, 'backups');
  let busy = false,
    watcher = null;
  function resolveCustomDllPath(settings) {
    const selected = typeof settings?.customDllPath === 'string' ? settings.customDllPath.trim() : '';
    if (selected) return selected;
    try {
      if (defaultCustomDllPath && fs.statSync(defaultCustomDllPath).isFile()) return defaultCustomDllPath;
    } catch {}
    return '';
  }
  function readSession() {
    try {
      const session = JSON.parse(smallFile(sessionPath, 4 * 1024 * 1024).toString('utf8'));
      if (session?.version !== 1 || typeof session.twinName === 'undefined') return null;
      return session;
    } catch {
      return null;
    }
  }
  function writeSession(session) {
    fs.mkdirSync(stateDir, {
      recursive: true
    });
    writeAtomic(sessionPath, Buffer.from(JSON.stringify(session, null, 2) + '\n', 'utf8'));
  }
  function resolveEnvironment() {
    const game = getGame();
    if (game?.id !== GAME_ID) throw Error(i18n.t("backend.genshinAnticrash.genshinOnly"));
    const gameExe = path.resolve(game.gamePath || '');
    const blockers = [];
    if (!/^(YuanShen|GenshinImpact)\.exe$/i.test(path.basename(gameExe)) || !peInfo(gameExe).valid) blockers.push(i18n.t("backend.genshinAnticrash.chooseValidGame"));
    const gameDir = path.dirname(gameExe);
    const modsDir = path.resolve(game.modFolderPath || '');
    const importerDir = path.basename(modsDir).toLowerCase() === 'mods' ? path.dirname(modsDir) : '';
    return {
      game,
      gameExe,
      gameDir,
      gameExeName: path.basename(gameExe),
      importerDir,
      blockers: [...new Set(blockers)]
    };
  }
  function snapshot() {
    const env = resolveEnvironment();
    const settings = normalizeSettings(env.game.genshinAntiError);
    const customDllPath = resolveCustomDllPath(env.game.genshinAntiError);
    const session = readSession();
    const twinPath = session?.twinName ? path.join(env.gameDir, session.twinName) : '';
    const twinReady = !!session?.twinName && (() => {
      try {
        return sha(smallFile(twinPath, 1024 * 1024 * 1024)) === session.twinSha256;
      } catch {
        return false;
      }
    })();
    const revision = sha(Buffer.from(JSON.stringify({
      paths: [env.gameExe, env.importerDir],
      settings,
      customDllPath,
      session: session && {
        twinName: session.twinName,
        createdAt: session.createdAt,
        rules: session.rules,
        twinReady,
        watcherActive: !!watcher
      }
    })));
    return {
      env,
      settings,
      session,
      revision,
      report: {
        success: true,
        revision,
        settings,
        customDllPath,
        customDllPathIsDefault: !!customDllPath && !(typeof env.game.genshinAntiError?.customDllPath === 'string' && env.game.genshinAntiError.customDllPath.trim()),
        ready: env.blockers.length === 0,
        blockers: env.blockers,
        elevated: isElevated(),
        environment: {
          gameExe: env.gameExe,
          gameExeName: env.gameExeName,
          gameDir: env.gameDir
        },
        session: session && {
          createdAt: session.createdAt,
          twinName: session.twinName || '',
          twinPath,
          twinReady,
          manualStart: session.manualStart === true,
          injectMode: session.injectMode || 'default',
          networkBlock: (session.rules?.length || 0) > 0,
          rules: session.rules || [],
          originalDll: session.originalDll ? {
            path: session.originalDll.path,
            created: session.originalDll.created
          } : null,
          dllSwap: session.dllSwap ? {
            path: session.dllSwap.path,
            source: session.dllSwap.source
          } : null,
          watcherActive: !!watcher
        }
      }
    };
  }
  // Swaps the importer's d3d11.dll for a locally chosen substitute.
  // Use the user's selected file or the optional private component shipped beside the executable.
  function planImporterDll(env, customDllPath, backupDir) {
    if (!env.importerDir) throw Error(i18n.t("backend.genshinAnticrash.customDllRequiresMods"));
    const source = path.resolve(customDllPath);
    if (!peInfo(source).valid) throw Error(i18n.t("backend.genshinAnticrash.invalidCustomDll"));
    const bytes = smallFile(source, 64 * 1024 * 1024);
    const target = path.join(env.importerDir, 'd3d11.dll');
    const current = smallFile(target, 64 * 1024 * 1024);
    const backup = path.join(backupDir, 'd3d11.dll.bak');
    fs.writeFileSync(backup, current, {
      flag: 'wx'
    });
    if (sha(smallFile(backup, 64 * 1024 * 1024)) !== sha(current)) throw Error(i18n.t("backend.genshinAnticrash.originalChecksumFailed"));
    return {
      bytes,
      record: {
        path: target,
        beforeSha256: sha(current),
        afterSha256: sha(bytes),
        backup,
        source
      }
    };
  }
  function restoreImporterDll(record, notes) {
    try {
      const current = smallFile(record.path, 64 * 1024 * 1024);
      const currentSha = sha(current);
      if (currentSha === record.beforeSha256) return true;
      if (currentSha !== record.afterSha256) {
        notes.push(i18n.t("backend.genshinAnticrash.modifiedDllPreserved") + record.path);
        return false;
      }
      const backup = smallFile(record.backup, 64 * 1024 * 1024);
      if (sha(backup) !== record.beforeSha256) {
        notes.push(i18n.t("backend.genshinAnticrash.restoreChecksumFailed") + record.path);
        return false;
      }
      writeAtomic(record.path, backup);
      return sha(smallFile(record.path, 64 * 1024 * 1024)) === record.beforeSha256;
    } catch (error) {
      notes.push(i18n.t("backend.genshinAnticrash.restoreComponentFailed") + error.message);
      return false;
    }
  }
  // XXMI's d3d11.dll (3DMigoto lineage) loads the real D3D11 runtime from a local
  // "original_d3d11.dll" when one sits next to it, instead of resolving System32.
  // We rebuild that local twin from the user's own System32 file.
  function planOriginalDll(env) {
    if (!env.importerDir) throw Error(i18n.t("backend.genshinAnticrash.originalDllRequiresMods"));
    if (!peInfo(path.join(env.importerDir, 'd3d11.dll')).valid) throw Error(i18n.t("backend.genshinAnticrash.gimiDllMissing"));
    const source = path.join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'd3d11.dll');
    const bytes = smallFile(source, 64 * 1024 * 1024);
    if (!peInfo(source).valid) throw Error(i18n.t("backend.genshinAnticrash.systemDllUnreadable"));
    const target = path.join(env.importerDir, 'original_d3d11.dll');
    try {
      // An existing copy is left exactly as found: never overwrite or later delete a
      // file we did not create ourselves, even if it differs from the system runtime.
      const existing = smallFile(target, 64 * 1024 * 1024);
      return {
        record: {
          path: target,
          sha256: sha(existing),
          created: false,
          foreign: sha(existing) !== sha(bytes)
        }
      };
    } catch (error) {
      if (error.code !== 'ENOENT') throw error;
    }
    return {
      bytes,
      record: {
        path: target,
        sha256: sha(bytes),
        created: true
      }
    };
  }
  async function sessionRunning(session) {
    for (const name of [...new Set([session.twinName, session.gameExeName].filter(Boolean))]) {
      try {
        if (await isProcessNameRunning(name)) return true;
      } catch {
        return true;
      }
    }
    return false;
  }
  function removeOriginalDll(record, notes) {
    try {
      const current = smallFile(record.path, 64 * 1024 * 1024);
      if (sha(current) !== record.sha256) {
        notes.push(i18n.t("backend.genshinAnticrash.modifiedOriginalPreserved") + record.path);
        return false;
      }
      fs.unlinkSync(record.path);
      return true;
    } catch (error) {
      if (error.code !== 'ENOENT') {
        notes.push(i18n.t("backend.genshinAnticrash.removeOriginalFailed") + error.message);
        return false;
      }
      return true;
    }
  }
  // What this start needs, for games/importers/service.cjs under `launch`: another program to start, another way to load
  // the runtime, or none started at all.
  async function prepareLaunch(rawSettings) {
    if (busy) throw Error(i18n.t("backend.genshinAnticrash.operationInProgress"));
    busy = true;
    try {
      const settings = normalizeSettings(rawSettings);
      const customDllPath = resolveCustomDllPath(rawSettings);
      const existing = readSession();
      if (existing) {
        if (await sessionRunning(existing)) throw Error(i18n.t("backend.genshinAnticrash.previousGameRunning"));
        const cleaned = await performCleanup({
          force: true,
          quiet: true
        });
        if (!cleaned.cleaned) throw Error(i18n.t("backend.genshinAnticrash.previousCleanupIncomplete") + cleaned.notes.join('；'));
      }
      if (settings.customDll && !customDllPath) throw Error(i18n.t("backend.genshinAnticrash.customDllNotSelected"));
      if (!anyEnabled(settings, customDllPath)) return {
        prepared: false
      };
      if (settings.twin && settings.customDll) throw Error(i18n.t("backend.genshinAnticrash.incompatibleLaunchOptions"));
      const env = resolveEnvironment();
      if (env.blockers.length) throw Error(env.blockers[0]);
      await assertStopped(env);
      let twinName = '',
        twinPath = '',
        twinSha = '',
        twinDataPath = '',
        twinDataTarget = '';
      if (settings.twin) {
        const taken = fs.readdirSync(env.gameDir).map(name => name.toLowerCase());
        twinName = randomTwinName(taken);
        twinPath = path.join(env.gameDir, twinName);
        twinSha = sha(smallFile(env.gameExe, 1024 * 1024 * 1024));
        // The game resolves its data folder from its own executable name (<exe>_Data).
        // A renamed twin would abort with "Data folder not found" unless a matching
        // junction points back at the original data folder.
        twinDataTarget = path.join(env.gameDir, path.basename(env.gameExe, path.extname(env.gameExe)) + '_Data');
        if (!isDirectory(twinDataTarget)) throw Error(i18n.t("backend.genshinAnticrash.gameDataMissingPrefix") + path.basename(twinDataTarget) + i18n.t("backend.genshinAnticrash.gameDataMissingSuffix"));
        twinDataPath = path.join(env.gameDir, path.basename(twinName, path.extname(twinName)) + '_Data');
      }
      // Substitute DLLs, such as the GIML build, may lack the entry the hook needs.
      const injectMode = settings.customDll ? 'direct' : settings.injectMode;
      const id = crypto.randomUUID();
      const sessionBackupDir = path.join(backupRoot, id);
      fs.mkdirSync(sessionBackupDir, {
        recursive: true
      });
      const dllPlan = settings.customDll ? planImporterDll(env, customDllPath, sessionBackupDir) : null;
      const originalPlan = settings.originalDll ? planOriginalDll(env) : null;
      const session = {
        version: 1,
        id,
        createdAt: new Date().toISOString(),
        gameExe: env.gameExe,
        gameDir: env.gameDir,
        gameExeName: env.gameExeName,
        twinName,
        twinPath,
        twinSha256: twinSha,
        twinDataPath,
        twinDataTarget,
        originalDll: originalPlan?.record || null,
        dllSwap: dllPlan?.record || null,
        manualStart: settings.manualStart,
        injectMode,
        rules: []
      };

      // Persist recovery information before the first change outside our backup directory.
      writeSession(session);
      try {
        if (twinPath) {
          fs.copyFileSync(env.gameExe, twinPath, fs.constants.COPYFILE_EXCL);
          if (sha(smallFile(twinPath, 1024 * 1024 * 1024)) !== twinSha) throw Error(i18n.t("backend.genshinAnticrash.gameCopyChecksumFailed"));
        }
        if (twinDataPath) {
          // Directory junctions need no elevation and make <twin>_Data resolve to the original data folder.
          fs.symlinkSync(twinDataTarget, twinDataPath, 'junction');
          if (!isDirectory(twinDataPath)) throw Error(i18n.t("backend.genshinAnticrash.gameDataLinkFailed"));
        }
        if (dllPlan) {
          if (sha(smallFile(session.dllSwap.path, 64 * 1024 * 1024)) !== session.dllSwap.beforeSha256) throw Error(i18n.t("backend.genshinAnticrash.gimiComponentChanged"));
          writeAtomic(session.dllSwap.path, dllPlan.bytes);
          if (sha(smallFile(session.dllSwap.path, 64 * 1024 * 1024)) !== session.dllSwap.afterSha256) throw Error(i18n.t("backend.genshinAnticrash.customDllVerificationFailed"));
        }
        if (originalPlan?.record.created) {
          fs.writeFileSync(session.originalDll.path, originalPlan.bytes, {
            flag: 'wx'
          });
          if (sha(smallFile(session.originalDll.path, 64 * 1024 * 1024)) !== session.originalDll.sha256) throw Error(i18n.t("backend.genshinAnticrash.originalDllCopyFailed"));
        }
        if (settings.networkBlock) {
          for (const executable of [...new Set([twinPath, env.gameExe].filter(Boolean))]) {
            const rule = {
              name: firewallRuleName(executable),
              program: executable
            };
            session.rules.push(rule);
            writeSession(session);
            const result = await runNetsh(['advfirewall', 'firewall', 'add', 'rule', 'name=' + rule.name, 'dir=out', 'action=block', 'program=' + executable, 'enable=yes', 'profile=any']);
            if (!result.ok) throw Error(i18n.t("backend.genshinAnticrash.firewallRuleFailed") + (result.error || rule.name));
          }
        }
      } catch (error) {
        const {
          notes
        } = await performCleanup({
          force: true,
          quiet: true
        });
        throw Error(error.message + (notes.length ? '；' + notes.join('；') : ''));
      }
      const notices = [];
      if (settings.manualStart) notices.push(i18n.t("backend.genshinAnticrash.manualStartNotice") + (twinName ? i18n.t("backend.genshinAnticrash.randomCopyNotice", {
        twinName
      }) : env.gameExeName) + '。');
      if (settings.networkBlock) notices.push(i18n.t("backend.genshinAnticrash.networkBlockedNotice"));
      if (session.originalDll?.foreign) notices.push(i18n.t("backend.genshinAnticrash.existingOriginalNotice"));
      if (session.dllSwap) notices.push(i18n.t("backend.genshinAnticrash.customComponentNotice"));
      return {
        prepared: true,
        twinName,
        gameExeName: env.gameExeName,
        launch: {
          replace: twinPath || null,
          method: injectMode === 'default' ? null : injectMode,
          manual: settings.manualStart
        },
        rules: session.rules,
        notice: notices.join('')
      };
    } finally {
      busy = false;
    }
  }
  async function cleanup({
    force = false,
    quiet = false
  } = {}) {
    if (busy) return {
      success: true,
      cleaned: false,
      notes: [i18n.t("backend.genshinAnticrash.operationInProgress")]
    };
    busy = true;
    try {
      return await performCleanup({
        force,
        quiet
      });
    } finally {
      busy = false;
    }
  }
  async function performCleanup({
    force = false,
    quiet = false
  } = {}) {
    const session = readSession();
    if (!session) return {
      success: true,
      cleaned: true,
      notes: []
    };
    const notes = [];
    const gameDir = session.gameDir;
    const twinPath = session.twinName && gameDir ? path.join(gameDir, session.twinName) : '';
    if (!force && (await sessionRunning(session))) return {
      success: true,
      cleaned: false,
      running: true,
      notes: [i18n.t("backend.genshinAnticrash.cleanupAfterGameExit")]
    };
    stopWatcher();
    let twinRemoved = true;
    if (session.twinName && !twinPath) {
      twinRemoved = false;
      notes.push(i18n.t("backend.genshinAnticrash.cleanupDirectoryMissing") + session.twinName);
    }
    if (twinPath && fs.existsSync(twinPath)) {
      try {
        fs.unlinkSync(twinPath);
      } catch {
        twinRemoved = false;
        notes.push(i18n.t("backend.genshinAnticrash.randomCopyInUse") + twinPath);
      }
    }
    if (session.twinDataPath) {
      try {
        // Inspect the link itself: existsSync follows its target and misses dangling junctions.
        const link = fs.lstatSync(session.twinDataPath, {
          throwIfNoEntry: false
        });
        if (link) {
          // rmdir on a junction deletes the link, never its target.
          if (!link.isSymbolicLink() || !session.twinDataTarget || !samePath(fs.readlinkSync(session.twinDataPath), session.twinDataTarget)) {
            twinRemoved = false;
            notes.push(i18n.t("backend.genshinAnticrash.modifiedDataLinkPreserved") + session.twinDataPath);
          } else fs.rmdirSync(session.twinDataPath);
        }
      } catch (error) {
        twinRemoved = false;
        notes.push(i18n.t("backend.genshinAnticrash.removeDataLinkFailed") + error.message);
      }
    }
    let dllRemoved = true;
    if (session.originalDll?.created) dllRemoved = removeOriginalDll(session.originalDll, notes);
    if (session.dllSwap) dllRemoved = restoreImporterDll(session.dllSwap, notes) && dllRemoved;
    const remainingRules = [];
    for (const rule of session.rules || []) {
      let removed = false;
      try {
        removed = (await runNetsh(['advfirewall', 'firewall', 'delete', 'rule', 'name=' + rule.name])).ok;
        // A crash can leave a journaled add unexecuted, or a completed delete unrecorded.
        if (!removed) removed = (await isFirewallRulePresent(rule.name)) === false;
      } catch {}
      if (!removed) {
        remainingRules.push(rule);
        notes.push(i18n.t("backend.genshinAnticrash.firewallRulePrefix") + rule.name + i18n.t("backend.genshinAnticrash.firewallRuleRemovalFailed"));
      }
    }
    session.rules = remainingRules;
    // A session of an earlier version also changed the XXMI Launcher's configuration.
    let configRestored = true;
    if (session.configPath && fs.existsSync(session.configPath)) {
      try {
        const current = sha(smallFile(session.configPath));
        if (current === session.configAfterHash) writeAtomic(session.configPath, Buffer.from(session.configBeforeBytes, 'base64'));
        else if (current !== session.configBeforeHash) notes.push(i18n.t("backend.genshinAnticrash.launcherConfigKept") + session.configPath);
      } catch (error) {
        configRestored = false;
        notes.push(i18n.t("backend.genshinAnticrash.restoreConfigFailed") + error.message);
      }
    }
    let cleaned = twinRemoved && dllRemoved && configRestored && remainingRules.length === 0;
    try {
      if (cleaned) fs.unlinkSync(sessionPath);else writeSession(session);
    } catch (error) {
      cleaned = false;
      notes.push(i18n.t("backend.genshinAnticrash.recoveryRecordFailed") + error.message);
    }
    if (!quiet && !cleaned && notes.length) notes.push(i18n.t("backend.genshinAnticrash.cleanupRetryNotice"));
    return {
      success: true,
      cleaned,
      notes
    };
  }
  function stopWatcher() {
    if (!watcher) return;
    watcher.stopped = true;
    if (watcher.timer) clearTimeout(watcher.timer);
    watcher = null;
  }
  function watchGameExit(prep) {
    stopWatcher();
    const state = {
      stopped: false,
      timer: null,
      seen: false
    };
    watcher = state;
    const poll = async () => {
      if (state.stopped) return;
      let running = false;
      try {
        running = await isProcessNameRunning(prep.twinName || prep.gameExeName);
      } catch {
        running = state.seen;
      }
      if (state.stopped) return;
      if (!running && state.seen) {
        watcher = null;
        await cleanup({
          force: false
        });
        return;
      }
      if (running) state.seen = true;
      state.timer = setTimeout(poll, 5000);
      state.timer.unref?.();
    };
    state.timer = setTimeout(poll, 10000);
    state.timer.unref?.();
  }
  async function recoverOrphan() {
    const session = readSession();
    if (!session) return;
    let watcherActive = false;
    try {
      watcherActive = !!snapshot().report.session?.watcherActive;
    } catch {
      watcherActive = false;
    }
    if (watcherActive) return;
    if (await sessionRunning(session)) watchGameExit({
      twinName: session.twinName || '',
      gameExeName: session.gameExeName
    });else await cleanup({
      force: false,
      quiet: true
    });
  }
  return {
    get: () => snapshot().report,
    normalizeSettings,
    prepareLaunch,
    cleanup,
    watchGameExit,
    recoverOrphan,
    stopWatcher
  };
}
module.exports = {
  GAME_ID,
  TWIN_EXE,
  normalizeSettings,
  anyEnabled,
  randomTwinName,
  firewallRuleName,
  createGenshinAntiCrashService
};
