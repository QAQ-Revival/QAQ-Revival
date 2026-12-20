// Keep unknown conditions distinct from false: negating an unsupported test must
// not turn on the corresponding else branch. No input here is JavaScript source.
function test(node, values, part) {
  if (!Array.isArray(node)) return node;
  const [op, id, n, name] = node;
  if (op === "!") {
    const result = test(id, values, part);
    return result == null ? null : !result;
  }
  if (op === "&&" || op === "||") {
    const all = op === "&&";
    let unknown = false;
    for (let i = 1; i < node.length; i++) {
      const result = test(node[i], values, part);
      if (result === !all) return !all;
      if (result == null) unknown = true;
    }
    return unknown ? null : all;
  }
  const value = fixed(part, name) ?? values[id];
  if (value == null) return null;
  switch (op) {
    case "==": return value === n;
    case "!=": return value !== n;
    case ">=": return value >= n;
    case "<=": return value <= n;
    case ">": return value > n;
    case "<": return value < n;
    default: return null;
  }
}
function fixed(part, name) {
  if (/^lod(?:_level)?$/i.test(name)) return part.lod;
  if (/^outfit$/i.test(name)) return part.outfit;
}
export const enabled = (part, values) => part.guard === undefined ? true : test(part.guard, values, part);

export const original = { choices: {}, weights: {} };

// Comparing temporarily changes what is displayed, never the edits used by
// Return and Reset. Those actions must also work when every part is hidden.
export function previewEdits(edits, defaults, comparing, visibilityChanged) {
  const modified = Object.entries(edits.choices).some(([id, value]) => value !== defaults[id]) ||
    Object.values(edits.weights).some(Boolean);
  return {
    displayed: comparing ? original : edits,
    canReset: comparing || modified || visibilityChanged
  };
}

export function modelControls(data) {
  const switches = new Map(), shapes = new Map();
  const parts = data.meshes.flatMap(mesh => mesh.parts);
  const seen = new Set();
  function collect(node, part) {
    if (!Array.isArray(node) || seen.has(node)) return;
    seen.add(node);
    const [op, id, n, name] = node;
    if (op === "&&" || op === "||" || op === "!") {
      for (let i = 1; i < node.length; i++) collect(node[i], part);
      return;
    }
    if (fixed(part, name) != null) return;
    if (!switches.has(id)) switches.set(id, { id, name, options: new Set([0, 1]) });
    const { options } = switches.get(id);
    options.add(n);
    if (op === ">" || op === "<=") options.add(n + 1);
    if ((op === "<" || op === ">=") && n !== 0) options.add(n - 1);
  }
  for (const part of parts) collect(part.guard, part);
  for (const mesh of data.meshes) {
    for (const { id, name } of mesh.shapes || []) shapes.set(id, { id, name });
  }
  const defaults = {};
  for (const control of switches.values()) {
    const { id, name, options } = control;
    // Persisted bridge state lives outside the package. Pick a repeatable first outfit
    // without touching it, leaving mask/shape flags off unless explicitly declared.
    const initial = /^drawing_/i.test(name) ? 1 : data.defaults?.[id] ??
      (/^SubGroup.*Active$|maskactive$|^RouteBodyToSkin$|^breast(?:small|large)$/i.test(name) ? 0 : 1);
    options.add(initial);
    control.options = [...options].sort((a, b) => a-b);
    defaults[id] = initial;
  }
  if (!parts.some(part => enabled(part, defaults))) {
    outer: for (const { id, options } of switches.values()) {
      const previous = defaults[id];
      for (const option of options) {
        defaults[id] = option;
        if (parts.some(part => enabled(part, defaults))) break outer;
      }
      defaults[id] = previous;
    }
  }
  return { switches: [...switches.values()], shapes: [...shapes.values()], defaults, parts };
}

// Rebuild from the immutable bind pose on every change, just as EFMR sums all
// weighted differences relative to the same base. A zero pose reuses the original.
export function deform(mesh, weights) {
  let positions = mesh.positions;
  for (const { id, delta } of mesh.shapes || []) {
    const value = weights[id];
    if (!Number.isFinite(value) || !value) continue;
    if (positions === mesh.positions) positions = positions.slice();
    for (let i = 0; i < positions.length; i++) positions[i] += delta[i] * value;
  }
  return positions;
}

export function surfaceNormals(mesh, positions, hidden) {
  if (positions === mesh.positions && !mesh.parts.some(part => hidden.has(part))) return mesh.normals;
  const normals = new Float32Array(positions.length);
  const { indices } = mesh;
  for (const part of mesh.parts) {
    if (hidden.has(part)) continue;
    for (let i = part.offset; i < part.offset + part.count; i += 3) {
      const a = 3 * indices[i], b = 3 * indices[i+1], c = 3 * indices[i+2];
      const x = positions[b] - positions[a], y = positions[b+1] - positions[a+1], z = positions[b+2] - positions[a+2];
      const u = positions[c] - positions[a], v = positions[c+1] - positions[a+1], w = positions[c+2] - positions[a+2];
      const nx = y*w - z*v, ny = z*u - x*w, nz = x*v - y*u;
      for (let j = i; j < i + 3; j++) {
        const p = indices[j] * 3;
        normals[p] += nx;
        normals[p+1] += ny;
        normals[p+2] += nz;
      }
    }
  }
  return normals;
}
