"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { parseArgs } = require("node:util");
const { buildDiagnosticPackage, createRedactor } = require("../app/src/main/system/diagnostics.cjs");
const { inspectInstallation, localPath } = require("../app/src/main/system/diagnostic-report.cjs");

const usage = [
  "用法  node tools/diagnose.cjs --install <安装目录> [选项]",
  "  --data-dir <目录>    加载器数据目录，默认 QAQR_DATA_DIR 或安装目录下的 data",
  "  --user-data <目录>   配置目录，默认 QAQR_USER_DATA 或 %APPDATA%\\QAQ-Revival",
  "  --json               输出单个 JSON 对象",
  "  --export <文件.zip>  另存脱敏诊断包，目标目录须已存在，已有文件不覆盖",
  "  --help               显示此说明",
  "仅检查本地文件。不会联网、启动程序或修改配置。"
].join("\n");
const { features: labels, advice } = require("../app/src/shared/i18n/locales/zh-CN/capabilities.json");
const origin = { bundled: "内置", downloaded: "下载" };
const status = { ok: "可用", invalid: "无效", missing: "缺失", unreadable: "无法读取" };
const comparisons = { versionMismatch: "版本不同", buildMismatch: "构建不同", match: "一致", versionOnly: "仅版本相同", unknown: "未知" };
const flag = (value, yes = "是", no = "否") => value === true ? yes : value === false ? no : "未知";
const version = item => (item?.version || "版本未知") + (item?.build ? " (" + item.build + ")" : "");

// The machine-readable codes stay language independent in the main module.
function addAdvice(report) {
  const findings = report.findings.map(item => {
    const key = item.code === "rendererMismatch" && report.loaders.efmi.backend === "vulkan" ? "rendererVulkan" : item.code;
    return { ...item, advice: advice[key] };
  });
  return { ...report, findings };
}

function formatText({ manager, components, games, loaders, findings }) {
  const lines = [
    "QAQ-Revival 离线诊断（磁盘状态，未检查运行中的游戏或在线更新）",
    "管理器 " + version(manager) + "  程序 " + flag(manager.executable, "存在", "缺失") +
      "  主进程文件 " + flag(manager.main, "存在", "缺失") + "  配置 " + status[manager.config],
    "当前游戏 " + (manager.activeGameId || "未知") + "  终末地启动方式 " + (games.find(game => game.id === "endfield").launchMode || "未知"),
    "", "本地可选组件包"
  ];
  for (const [id, item] of Object.entries(components)) {
    lines.push("  " + id + "  " + (item.origin ? origin[item.origin] + " " + version(item) : status[item.status]));
  }
  lines.push("", "加载器和插件（启用表示配置选择）");
  for (const [id, item] of Object.entries(loaders)) {
    const row = [id.toUpperCase(), item.installed === null ? "安装未知" : flag(item.installed, "已安装", "未安装或不完整"),
      item.enabled === null ? "开关未知" : flag(item.enabled, "启用", "停用"), version(item)];
    if (item.backend || item.mode) row.push(item.backend || item.mode);
    if (item.lastLaunch) row.push("上次启动记录 " + item.lastLaunch);
    if (item.matchesPackage != null && id !== "efmr") row.push("与所选包文件" + flag(item.matchesPackage, "一致", "不同"));
    lines.push("  " + row.join("  "));
    if (id === "efmr") {
      lines.push("    组件包 " + version(components.efmr) + "  磁盘 DLL " + version(item) +
        "  DLL 校验 " + flag(item.runtimeMatchesPackage, "一致", "不同") + "  启动器校验 " + flag(item.loaderMatchesPackage, "一致", "不同"));
      lines.push("    上次日志 " + version(item.lastLog) + "  与磁盘比较 " + comparisons[item.logComparison]);
      if (item.hdrEnabled !== null) lines.push("    原生 HDR 设置 " + flag(item.hdrEnabled, "开", "关"));
    }
    if (item.core) lines.push("    EFMI Core " + version(item.core) + "  " + ({ fork: "修复版", official: "原版" }[item.core.channel] || "来源未知"));
    if (item.installed !== false || item.enabled || item.version) {
      for (const feature of item.capabilities || []) {
        lines.push("    " + labels[feature.id] + "  " + flag(feature.supported, "满足", "不满足") +
          "  " + (feature.minimumVersion ? "最低 " + feature.minimumVersion : feature.protocol));
      }
    }
  }
  lines.push("", "排查建议");
  for (const item of findings) lines.push("  [" + item.target + "] " + item.advice);
  if (!findings.length) lines.push("  已检查的项目中未发现明确错配。");
  return lines.join("\n");
}

function exportReport(report, file) {
  // Keep the maintenance ZIP format. Only derived, allowlisted fields enter
  // the archive. No raw config, free-text logs, file names or launch arguments.
  const { manager, components, games } = report;
  const { buffer } = buildDiagnosticPackage({
    redact: createRedactor(),
    summary: {
      generatedAt: new Date().toISOString(), offline: true, app: { version: manager.version },
      activeGameId: manager.activeGameId, games, components
    },
    sources: [{ name: "diagnosis.json", json: report }]
  });
  fs.writeFileSync(file, buffer, { flag: "wx" });
}

function main(args, env = process.env, print = console.log) {
  const fail = (code, error) => {
    print(args.includes("--json") ? JSON.stringify({ error }) : error);
    return code;
  };
  let options;
  try {
    ({ values: options } = parseArgs({ args, options: {
      install: { type: "string" }, "data-dir": { type: "string" }, "user-data": { type: "string" },
      json: { type: "boolean" }, export: { type: "string" }, help: { type: "boolean", short: "h" }
    } }));
  } catch { return fail(2, "参数无效。请用 --help 查看用法。"); }
  if (options.help) { print(usage); return 0; }
  const resolve = value => localPath(value, process.cwd());
  const installRoot = resolve(options.install);
  if (!installRoot) return fail(2, "请用 --install 指定本地安装目录。");
  const dataRoot = resolve(options["data-dir"] ?? (env.QAQR_DATA_DIR || path.join(installRoot, "data")));
  const userData = resolve(options["user-data"] ?? (env.QAQR_USER_DATA || env.QAQM_USER_DATA || (env.APPDATA && path.join(env.APPDATA, "QAQ-Revival"))));
  if (!dataRoot || !userData) return fail(2, "请用 --data-dir 和 --user-data 指定本地目录。");
  const output = resolve(options.export);
  if (options.export !== undefined && (!output || !/\.zip$/i.test(output) || /(?:^|[\\/])Mods[\\/]/i.test(output)))
    return fail(2, "请指定 Mod 目录以外的本地 .zip 文件。");
  let report;
  try {
    if (!fs.statSync(installRoot).isDirectory()) return fail(1, "无法读取安装目录。");
    report = addAdvice(inspectInstallation({ installRoot, dataRoot, userData }));
  } catch { return fail(1, "无法读取安装目录或生成诊断报告。请核对目录和文件权限。"); }
  if (output) {
    try { exportReport(report, output); }
    catch (error) {
      return fail(1, error.code === "EEXIST" ? "目标已存在，未覆盖。请另选文件名。" : "导出失败。请核对目标目录和写入权限。");
    }
  }
  print(options.json ? JSON.stringify(report, null, 2) : formatText(report) + (output ? "\n\n已导出脱敏诊断包。" : ""));
  return 0;
}

if (require.main === module) process.exitCode = main(process.argv.slice(2));
module.exports = { main, formatText };
