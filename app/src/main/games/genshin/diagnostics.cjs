const i18n = require("../../../shared/i18n/core.cjs");
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const hash = value => crypto.createHash('sha256').update(value).digest('hex');
const absolute = value => typeof value === 'string' && path.isAbsolute(value) ? path.resolve(value) : '';
function samePath(a, b) {
  const key = value => {
    if (!value) return '';
    try {
      value = fs.realpathSync(value);
    } catch {
      value = path.resolve(value);
    }
    return process.platform === 'win32' ? value.toLowerCase() : value;
  };
  return !!a && !!b && key(a) === key(b);
}
function isDirectory(file) {
  try {
    return !!file && fs.statSync(file).isDirectory();
  } catch {
    return false;
  }
}
function smallFile(file, limit = 2 * 1024 * 1024) {
  const stat = fs.statSync(file);
  if (!stat.isFile() || stat.size > limit) throw Error(i18n.t("backend.genshinAnticrash.unsupportedFile"));
  return fs.readFileSync(file);
}
function peInfo(file) {
  let fd;
  try {
    const stat = fs.statSync(file);
    if (!stat.isFile() || stat.size < 64) return {
      valid: false,
      reason: i18n.t("backend.genshinDiagnostics.programMissing")
    };
    fd = fs.openSync(file, 'r');
    const dos = Buffer.alloc(64);
    fs.readSync(fd, dos, 0, dos.length, 0);
    const offset = dos.readUInt32LE(60);
    if (dos.toString('ascii', 0, 2) !== 'MZ' || offset > stat.size - 24) return {
      valid: false,
      reason: i18n.t("backend.genshinDiagnostics.invalidProgramHeader")
    };
    const header = Buffer.alloc(24);
    fs.readSync(fd, header, 0, header.length, offset);
    const sections = header.readUInt16LE(6),
      optionalSize = header.readUInt16LE(20);
    if (header.toString('ascii', 0, 4) !== 'PE\0\0' || !sections || sections > 96 || optionalSize < 2 || optionalSize > 4096 || offset + 24 + optionalSize + sections * 40 > stat.size) return {
      valid: false,
      reason: i18n.t("backend.genshinDiagnostics.programIncomplete")
    };
    const optional = Buffer.alloc(2);
    fs.readSync(fd, optional, 0, 2, offset + 24);
    const x64 = header.readUInt16LE(4) === 0x8664 && optional.readUInt16LE(0) === 0x20b;
    const table = Buffer.alloc(sections * 40);
    fs.readSync(fd, table, 0, table.length, offset + 24 + optionalSize);
    for (let i = 0; i < sections; i++) if (table.readUInt32LE(i * 40 + 20) + table.readUInt32LE(i * 40 + 16) > stat.size) return {
      valid: false,
      reason: i18n.t("backend.genshinDiagnostics.programDataTruncated")
    };
    return {
      valid: x64,
      reason: x64 ? i18n.t("backend.genshinDiagnostics.validX64Program") : i18n.t("backend.genshinDiagnostics.architectureMismatch"),
      size: stat.size
    };
  } catch {
    return {
      valid: false,
      reason: i18n.t("backend.genshinDiagnostics.fileUnreadable")
    };
  } finally {
    if (fd !== undefined) fs.closeSync(fd);
  }
}
function readLogHints(file) {
  let fd;
  try {
    const stat = fs.statSync(file);
    if (!stat.isFile()) return null;
    const length = Math.min(stat.size, 256 * 1024),
      start = stat.size - length;
    fd = fs.openSync(file, 'r');
    const bytes = Buffer.alloc(length);
    fs.readSync(fd, bytes, 0, length, start);
    const lines = bytes.toString('utf8').split(/\r?\n/).slice(start ? 1 : 0);
    const rules = [['game-code', /\b(?:10612(?:[-\s]+4001)?|15[-\s]+4001)\b/i, i18n.t("backend.genshinDiagnostics.gameErrorLogTitle"), i18n.t("backend.genshinDiagnostics.gameErrorLogAdvice")], ['missing-file', /not found|no such file|file.*missing|找不到|不存在/i, i18n.t("backend.genshinDiagnostics.missingPathLogTitle"), i18n.t("backend.genshinDiagnostics.missingPathLogAdvice")], ['access', /access.*denied|permission.*denied|拒绝访问|权限不足/i, i18n.t("backend.genshinDiagnostics.permissionLogTitle"), i18n.t("backend.genshinDiagnostics.permissionLogAdvice")], ['library', /(?:failed|error|无法|失败).*(?:dll|library|component)|(?:dll|library).*(?:failed|error|失败)/i, i18n.t("backend.genshinDiagnostics.componentLogTitle"), i18n.t("backend.genshinDiagnostics.componentLogAdvice")]];
    const counts = new Map();
    for (const line of lines) {
      for (const [id, pattern, title, advice] of rules) if (pattern.test(line)) {
        const previous = counts.get(id);
        counts.set(id, {
          id,
          title,
          advice,
          count: (previous?.count || 0) + 1
        });
      }
    }
    return {
      name: path.basename(file),
      modifiedAt: stat.mtime.toISOString(),
      tailOnly: stat.size > length,
      hints: [...counts.values()]
    };
  } catch {
    return null;
  } finally {
    if (fd !== undefined) fs.closeSync(fd);
  }
}
function createGenshinDiagnostics({
  getGame,
  tokenizeArgs
}) {
  function snapshot(includeLogs = true) {
    const game = getGame();
    if (game?.id !== 'genshin-impact') throw Error(i18n.t("backend.genshinDiagnostics.genshinOnly"));
    const checks = [],
      stamps = [];
    const check = (id, title, level, message, file = '') => checks.push({
      id,
      title,
      level,
      message,
      path: file
    });
    const stamp = file => {
      try {
        const stat = fs.statSync(file);
        stamps.push([file, stat.size, stat.mtimeMs]);
      } catch {
        stamps.push([file, null]);
      }
    };
    const gameExe = absolute(game.gamePath),
      mods = absolute(game.modFolderPath);
    const gameDir = gameExe ? path.dirname(gameExe) : '';
    const gameInfo = peInfo(gameExe);
    const validGame = /^(YuanShen|GenshinImpact)\.exe$/i.test(path.basename(gameExe)) && gameInfo.valid;
    check('game', i18n.t("backend.genshinDiagnostics.gameExecutableTitle"), validGame ? 'ok' : 'error', validGame ? gameInfo.reason : i18n.t("backend.genshinDiagnostics.gameExecutableAdvice"), gameExe);
    const validMods = isDirectory(mods) && path.basename(mods).toLowerCase() === 'mods';
    check('mods', i18n.t("backend.genshinDiagnostics.modsDirectoryTitle"), validMods ? 'ok' : 'error', validMods ? i18n.t("backend.genshinDiagnostics.modsDirectoryExists") : i18n.t("backend.genshinDiagnostics.modsDirectoryAdvice"), mods);
    const importerRoot = validMods ? path.dirname(mods) : '';
    const textComponent = file => {
      try {
        return smallFile(file).length > 0;
      } catch {
        return false;
      }
    };
    if (importerRoot) {
      for (const [id, title, relative] of [['ini', i18n.t("backend.genshinDiagnostics.mainConfig"), 'd3dx.ini'], ['core', i18n.t("backend.genshinDiagnostics.coreConfig"), 'Core/GIMI/main.ini']]) {
        const file = path.join(importerRoot, relative);
        const exists = textComponent(file);
        stamp(file);
        check(id, title, exists ? 'ok' : 'error', exists ? i18n.t("backend.genshinDiagnostics.configReadable") : i18n.t("backend.genshinDiagnostics.componentMissing"), file);
      }
      const dll = path.join(importerRoot, 'd3d11.dll'),
        info = peInfo(dll);
      stamp(dll);
      check('dll', i18n.t("backend.genshinDiagnostics.graphicsComponentTitle"), info.valid ? 'ok' : 'error', info.valid ? i18n.t("backend.genshinDiagnostics.graphicsComponentValid") : info.reason + i18n.t("backend.genshinDiagnostics.graphicsComponentAdvice"), dll);
    } else check('gimi', i18n.t("backend.genshinDiagnostics.gimiDirectoryTitle"), 'error', i18n.t("backend.genshinDiagnostics.gimiDirectoryMissing"));
    const args = tokenizeArgs(String(game.launchArgs || ''));
    if (args.some(arg => /^(?:-force-d3d12|-dx12|--dx12|-d3d12|-vulkan|-force-vulkan)$/i.test(arg))) check('graphics-args', i18n.t("backend.genshinDiagnostics.graphicsApiTitle"), 'warning', i18n.t("backend.genshinDiagnostics.graphicsApiAdvice"));
    if (validGame) for (const name of ['d3d11.dll', 'dxgi.dll', 'dinput8.dll']) {
      const file = path.join(gameDir, name);
      if (fs.existsSync(file)) check('extra-' + name, i18n.t("backend.genshinDiagnostics.extraComponentTitlePrefix") + name, 'warning', i18n.t("backend.genshinDiagnostics.extraComponentAdvice"), file);
    }
    if (game.adjustGameSettings === false) check('graphics-config', i18n.t("backend.genshinDiagnostics.gameGraphicsTitle"), 'info', i18n.t("backend.genshinDiagnostics.dynamicResolutionAdvice"));
    [gameExe, mods].filter(Boolean).forEach(stamp);
    const revision = hash(Buffer.from(JSON.stringify({
      game: [gameExe, mods, game.launchArgs || ''],
      stamps
    })));
    const logs = includeLogs ? [importerRoot && readLogHints(path.join(importerRoot, 'd3d11_log.txt'))].filter(Boolean) : [];
    return {
      report: {
        success: true,
        checkedAt: new Date().toISOString(),
        revision,
        preflightEnabled: game.genshinPreflightEnabled === true,
        launchArgs: String(game.launchArgs || ''),
        checks,
        logs,
        summary: {
          errors: checks.filter(item => item.level === 'error').length,
          warnings: checks.filter(item => item.level === 'warning').length,
          passed: checks.filter(item => item.level === 'ok').length
        }
      }
    };
  }
  function exportReport() {
    const report = snapshot().report;
    return {
      schemaVersion: 1,
      game: 'genshin-impact',
      checkedAt: report.checkedAt,
      summary: report.summary,
      checks: report.checks.map(({
        id,
        title,
        level,
        message
      }) => ({
        id,
        title,
        level,
        message
      })),
      logs: report.logs,
      scope: 'Local path, file structure and configuration checks only. No raw logs, account details or absolute paths are included.'
    };
  }
  return {
    check: options => snapshot(options?.includeLogs !== false).report,
    exportReport
  };
}
module.exports = {
  createGenshinDiagnostics,
  peInfo,
  readLogHints,
  samePath
};
