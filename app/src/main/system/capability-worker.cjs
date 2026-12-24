"use strict";

// Package selection and all disk I/O happen here. Only display-safe evidence
// leaves the worker. Do not forward settings, log contents, paths or errors.
const { parentPort, workerData } = require("node:worker_threads");
const { BUILTIN_GAMES } = require("../games/definitions.cjs");
const { inspectInstallation } = require("./diagnostic-report.cjs");

const report = inspectInstallation(workerData);

function describe(gameId, { id, label }, { packages, features = [] }) {
  const local = report.loaders[`${gameId}/${id}`] || report.loaders[id] || {};
  const { enabled = null, version = null, build = null, backend = null, matchesPackage = null } = local;
  const installed = id === "arknights" && ["unreadable", "invalid"].includes(report.components["arknights-tools"].status)
    ? null : local.installed ?? null;
  const rows = features.map(feature => {
    const support = local.capabilities?.find(row => row.id === feature.id)?.supported;
    const state = installed === false ? "missing" : installed !== true ? "unknown" : support === true ? "supported"
      : support !== false ? "unknown" : feature.minimumVersion ? "outdated" : "noProtocol";
    return { ...feature, state };
  });
  const issues = report.findings.filter(item => item.target === id || packages.includes(item.target)).map(item => item.code);
  return {
    id, label, installed, enabled, version, build, backend, matchesPackage, rows, issues: [...new Set(issues)],
    ...(id === "efmr" && {
      runtimeMatchesPackage: local.runtimeMatchesPackage,
      loaderMatchesPackage: local.loaderMatchesPackage
    }),
    core: local.core ? { version: local.core.version, channel: local.core.channel } : null,
    packages: packages.map(name => {
      const { origin, status, version, build } = report.components[name];
      return { name, origin, status, version, build };
    })
  };
}

const games = BUILTIN_GAMES.map(({ id, shortName, loaders }) => {
  const state = report.games.find(game => game.id === id);
  const entries = loaders.flatMap(loader => [describe(id, loader, loader.capabilities),
    ...(loader.capabilities.related || []).map(plugin => describe(id, plugin, plugin))]);
  return { id, name: shortName, currentLoader: state.currentLoader, launchMode: state.launchMode, loaders: entries };
});
parentPort.postMessage({ games, configKnown: report.manager.config === "ok", activeGameId: report.manager.activeGameId });
