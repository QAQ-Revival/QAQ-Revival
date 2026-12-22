"use strict";

const sensitive = /authorization|cookie|private.?key|api.?key|secret|password|credential|token|session|headers|signature|account|proxy/i;
const identifiers = new Set(["modName", "characterName", "sourceCharacterName", "targetCharacterName", "oldName", "newName", "name", "id", "path", "filePath", "targetPath", "folderPath", "sourcePath", "source", "destination", "modPath", "gameId", "loader", "profile", "mode", "sectionId", "enable", "enabled", "key", "keys", "choice", "bundle", "bundleKeys", "parts", "error", "code", "message", "warnings", "skipped", "reason", "version", "alreadyInState", "success", "autoReloaded", "reloadError", "duplicateOf"]);
function context(value) {
  if (typeof value === "string") return value.split("?")[0].slice(0, 2048);
  if (value == null || typeof value !== "object") return value;
  return Object.fromEntries(Object.entries(value).filter(([field]) => identifiers.has(field))
    .map(([field, v]) => [field, Array.isArray(v) ? v.slice(0, 50).map(context) : context(v)]));
}

function category(channel) {
  if (/^batch:|^add-mod|^import-|^import:|^(mega|attachment|market):.*(download|import|install)/i.test(channel) && !channel.includes(":get-")) return "import";
  if (/^(fix:run|persist-bridge-reset|ini-backup:restore|.*:.*-mod-)/.test(channel)) return "mod";
  if (/^(overlay-)?(toggle|rename|delete|move|set|edit|update|save|apply|remove|disable|enable|add)-.*(mod|character)|^arknights:(use-part|reload-mod|use-versions|create-copy|analyze)|^(preset|presets|mods-root|character-section)[:\-](?!list|get)/.test(channel)) return "mod";
  if (/^(settings:|set-|config:|i18n:set|appearance:import|maintenance:clear)/.test(channel)) return "settings";
  if (/^launch-game|launch-loader|^game:(set-|switch|activate|update|add|delete|remove)|^select-(game|mods|loader)|^arknights:set-/.test(channel)) return "game";
  return null;
}

// Select useful fields rather than serializing entire catalogs, preview
// payloads, account objects or binary data on every IPC.
function observe(channel, args, invoke) {
  const area = category(channel);
  const started = Date.now();
  const note = (value, error) => {
    try {
      const failed = !!error || value?.success === false || !!value?.error;
      if (!failed && !area) return;
      const { logger } = require("./logger.cjs");
      const game = require("../config/store.cjs").currentConfig?.activeGameId;
      const input = context(args[0]);
      const batch = Array.isArray(value?.results) ? value.results : null;
      const counts = batch ? {
        total: batch.length,
        succeeded: batch.filter(r => r?.success).length,
        locked: batch.filter(r => r?.needsPassword).length,
        failed: batch.filter(r => !r?.success && !r?.needsPassword).length,
      } : undefined;
      const status = failed || counts?.failed ? "ERROR" : counts?.locked || value?.canceled || value?.skipped || value?.alreadyInState ? "WARN" : "INFO";
      const reason = error?.message || value?.error;
      const who = [input?.characterName, input?.modName || input?.name || input?.oldName].filter(Boolean).join(" / ");
      const { t } = require("../../shared/i18n/core.cjs");
      const action = {
        "batch:scan-folder": "scan", "batch:scan-paths": "scan", "batch:select-files": "scan",
        "batch:decrypt-all": "analyze", "batch:add-mods": "install",
        "arknights:use-part": "part", "arknights:use-versions": "part", "launch-game": "launch", "game:switch": "switch",
        "toggle-mod": "toggle", "overlay-toggle-mod": "toggle", "delete-mod": "remove", "rename-mod": "rename", "add-mod": "install",
      }[channel];
      const title = [action ? t("settings.logs." + action) : channel, who, counts && t("settings.logs.counts", counts),
        typeof reason === "string" && reason.slice(0, 240)].filter(Boolean).join(" · ");
      logger.event(area || "system", title, {
        game, channel, durationMs: Date.now() - started, counts,
        input: input && (typeof input !== "object" || Object.keys(input).length) ? input : undefined,
        paths: args[0]?.paths?.slice?.(0, 100),
        result: !batch && typeof value === "object" ? context(value) : undefined,
        stack: error?.stack?.slice(0, 8192),
      }, status);
    } catch { /* logging must never change the action's result */ }
  };
  try {
    const result = invoke();
    if (result && typeof result.then === "function") {
      return result.then(value => { note(value); return value; }, error => { note(null, error); throw error; });
    }
    note(result);
    return result;
  } catch (error) {
    note(null, error);
    throw error;
  }
}

function configurationDiff(before, after) {
  const changes = [];
  function compare(a, b, name) {
    if (a === b || changes.length >= 100) return;
    if (a && b && typeof a === "object" && typeof b === "object") {
      for (const field of new Set([...Object.keys(a), ...Object.keys(b)])) {
        if (changes.length >= 100) break;
        if (!sensitive.test(field) && !/^(?:lastChecked|lastSeen|updatedAt|characterUsage)/i.test(field))
          compare(a[field], b[field], name ? name + "." + field : field);
      }
      return;
    }
    const describe = v => typeof v === "object" && v !== null ? (Array.isArray(v) ? v.length + " items" : Object.keys(v).length + " fields") : context(v);
    changes.push({ field: name, from: describe(a), to: describe(b) });
  }
  compare(before, after, "");
  return changes;
}

module.exports = { observe, configurationDiff };
