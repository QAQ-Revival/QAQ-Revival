"use strict";

const { selectionKey } = require("./resource-groups.cjs");
const i18n = require("../../../shared/i18n/core.cjs");

const validId = id => typeof id === "string" && /^char_\d+_[a-z0-9]+$/.test(id);
const strings = (values, valid) => Array.isArray(values) ? [...new Set(values.filter(valid))].sort() : [];
const invalid = () => Error(i18n.t("arknights.errors.invalidPath"));

function normalize(saved) {
  return {
    enabled: saved?.enabled !== false,
    disabledOperators: strings(saved?.disabledOperators, validId),
    disabledParts: strings(saved?.disabledParts, key => key && selectionKey(key) === key)
  };
}

function permits(policy, key) {
  if (!policy.enabled) return false;
  if (!key) return true;
  const logical = key.split("::", 1)[0];
  const operator = logical.match(/char_\d+_[a-z0-9]+/i)?.[0]?.toLowerCase();
  return !policy.disabledOperators.includes(operator) &&
    !policy.disabledParts.includes(logical) && !policy.disabledParts.includes(key);
}

function updated(policy, { scope, enabled, part }, operators) {
  if (typeof enabled !== "boolean") throw invalid();
  if (scope === "global") return { ...policy, enabled };
  const field = scope === "operator" ? "disabledOperators" : "disabledParts";
  const keys = scope === "operator" ? operators : scope === "part" ? [selectionKey(part)] : [];
  if (!keys.length || keys.some(k => !k)) throw invalid();
  const excluded = new Set(policy[field]);
  for (const key of keys) enabled ? excluded.delete(key) : excluded.add(key);
  return { ...policy, [field]: [...excluded].sort() };
}

function createQuality({ get, save, characterIds }) {
  const read = () => normalize(get());
  function state(args = {}) {
    const operators = args.characterName ? strings(characterIds(args.characterName).map(k => k.toLowerCase()), validId) : [];
    let policy = read();
    if (args.scope) {
      policy = updated(policy, args, operators);
      save(policy);
    }
    return { success: true, ...policy, operators };
  }
  return { read, state };
}

module.exports = { normalize, permits, updated, createQuality };
