"use strict";

// Parse only comparisons of scalar switches to small integers and Boolean combinations.
// The result contains plain data. Unknown runtime tests stay unknown even in an else branch.
const variablePattern = /^\$[\\\w\u0080-\uffff]+$/u;
const localName = value => value.slice(1).split("\\").at(-1);
const identifier = (value, scope) => (value.startsWith("$\\") ? value : "$\\" + scope + "\\" + value.slice(1)).toLowerCase();

function parseCondition(source, scope) {
  if (!source || source.length > 8192) return null;
  // We render the base pass only, never the game's outline replay.
  if (/^\$outlinepass\s*&&\s*vb1->stride\s*==\s*\d+$/i.test(source)) return false;
  const tokens = source.match(/\$[\\\w\u0080-\uffff]+|==|!=|>=|<=|&&|\|\||\d+(?:\.0+)?|\S/gu) || [];
  if (tokens.length > 512) return null;
  let index = 0;
  const accept = token => tokens[index] === token && ++index;
  function atom() {
    if (accept("(")) {
      const inner = expression();
      if (!accept(")")) throw Error();
      return inner;
    }
    if (accept("!")) return ["!", atom()];
    const token = tokens[index++];
    if (token === "0" || token === "1") return token === "1";
    if (!variablePattern.test(token)) throw Error();
    const op = tokens[index];
    let comparison = "!=", n = 0;
    if (["==", "!=", ">", ">=", "<", "<="].includes(op)) {
      index++;
      const sign = accept("-") ? -1 : 1;
      const value = tokens[index++];
      if (!/^\d+(?:\.0+)?$/.test(value) || Number(value) > 64) throw Error();
      comparison = op;
      n = sign * Number(value);
    }
    return [comparison, identifier(token, scope), n, localName(token)];
  }
  function conjunction() {
    const terms = [atom()];
    while (accept("&&")) terms.push(atom());
    return terms.length === 1 ? terms[0] : ["&&", ...terms];
  }
  function expression() {
    const terms = [conjunction()];
    while (accept("||")) terms.push(conjunction());
    return terms.length === 1 ? terms[0] : ["||", ...terms];
  }
  try {
    const result = expression();
    return index === tokens.length ? result : null;
  } catch { return null; }
}

function branch(stack, line, scope) {
  const [keyword, source] = line.replace(/^else\s+if\b/i, "elif").split(/\s+(.*)/s);
  const kind = keyword.toLowerCase();
  if (kind === "endif") { stack.pop(); return; }
  const prior = kind === "if" ? [] : stack.pop()?.tests || [null];
  const test = kind === "else" ? true : parseCondition(source, scope);
  const guard = prior.length ? ["&&", ["!", ["||", ...prior]], test] : test;
  stack.push({ guard, test, tests: [...prior, test] });
}

// A simple equality in a conjunction can select one of the existing model/LOD groups.
// Comparing against several values in an OR does not fix the value of that switch.
function fixedValue(node, pattern) {
  if (!Array.isArray(node)) return;
  if (node[0] === "==" && pattern.test(node[3])) return node[2];
  if (node[0] === "&&") {
    for (let i = 1; i < node.length; i++) {
      const result = fixedValue(node[i], pattern);
      if (result !== undefined) return result;
    }
  }
}

// Index buffers are often bound once for all LODs, with a separate VB1 override
// for "if $lod_level > 0". Keep ordinary outfit conditions out of the LOD selector.
function lodTest(node, level) {
  if (typeof node === "boolean") return node;
  if (!Array.isArray(node)) return null;
  const [op, left, n, name] = node;
  if (op === "!") {
    const result = lodTest(left, level);
    return result === null ? null : !result;
  }
  if (op === "||" || op === "&&") {
    const tests = node.slice(1).map(term => lodTest(term, level));
    if (tests.includes(null)) return null;
    return op === "||" ? tests.some(Boolean) : tests.every(Boolean);
  }
  if (!/^lod(?:_level)?$/i.test(name)) return null;
  return { "==": level === n, "!=": level !== n, ">": level > n, "<": level < n, ">=": level >= n, "<=": level <= n }[op];
}

module.exports = { branch, fixedValue, lodTest, variablePattern, identifier, localName };
