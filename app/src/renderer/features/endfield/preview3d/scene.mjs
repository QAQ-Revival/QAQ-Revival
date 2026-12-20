import { t } from "../../../../shared/i18n/index.mjs";
import { deform, surfaceNormals } from "./variants.mjs";

// EFMR mesh coordinates are Z-up. Use an orthographic camera so switching LOD or
// inspecting small pieces leaves the shape undistorted.
const vertex = `#version 300 es
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=2) in vec2 uv;
uniform vec3 center, scale;
uniform vec2 pan;
uniform vec4 orbit;
out vec2 texcoord;
out vec3 facing, viewPosition;
vec3 rotatePoint(vec3 p) {
  float x = dot(p.xy, orbit.xy);
  float d = dot(p.xy, vec2(orbit.y, -orbit.x));
  return vec3(x, p.z * orbit.z - d * orbit.w, p.z * orbit.w + d * orbit.z);
}
void main() {
  viewPosition = rotatePoint(position - center);
  vec3 p = viewPosition * scale;
  gl_Position = vec4(p.xy + pan, p.z, 1.);
  facing = rotatePoint(normalize(normal));
  texcoord = uv;
}`;
const fragment = `#version 300 es
precision highp float;
uniform sampler2D diffuse, normalMap, cutout, maskMap;
uniform bool textured, lines, useNormal, useCutout, useMask, invertMask;
uniform int channel;
uniform float opacity;
in vec2 texcoord;
in vec3 facing, viewPosition;
out vec4 color;
vec3 mappedNormal(vec3 n) {
  // Derive the tangent frame from the actual (possibly morphed) surface and UV0.
  vec3 dx = dFdx(viewPosition), dy = dFdy(viewPosition);
  vec2 sx = dFdx(texcoord), sy = dFdy(texcoord);
  float determinant = sx.x * sy.y - sx.y * sy.x;
  vec3 tangent = (dx * sy.y - dy * sx.y) * sign(determinant);
  tangent -= n * dot(tangent, n);
  if (dot(tangent,tangent) < 1e-22) return n;
  tangent = normalize(tangent);
  vec3 bitangent = cross(n,tangent) * sign(determinant * dot(cross(dx,dy),n));
  vec2 xy = texture(normalMap,texcoord).rg * 2. - 1.;
  return normalize(tangent * xy.x + bitangent * xy.y + n * sqrt(max(0.,1.-dot(xy,xy))));
}
void main() {
  if (lines) {
    color = vec4(.62,.89,1.,1.);
    return;
  }
  vec3 n = normalize(facing);
  if (useNormal) n = mappedNormal(n);
  if (n.z < 0.) n = -n;
  vec3 base = textured ? texture(diffuse,texcoord).rgb : vec3(.72,.77,.85);
  if (useCutout) {
    ivec2 pixel = ivec2(fract(texcoord) * vec2(textureSize(cutout,0)));
    if (texelFetch(cutout,pixel,0).a < 1.) discard;
  }
  float alpha = opacity;
  if (useMask) {
    float coverage = texture(maskMap,texcoord)[channel];
    alpha *= invertMask ? 1. - coverage : coverage;
  }
  if (alpha <= 0.) discard;
  float light = dot(n, normalize(vec3(-.45,.72,.63)));
  float rim = pow(1. - clamp(n.z,0.,1.), 3.);
  float sheen = pow(max(0.,dot(n, normalize(vec3(-.25,.35,.92)))), 24.);
  vec3 lit = base * (.65 + .40 * max(light,0.) + .09 * n.y);
  color = vec4((lit + rim * vec3(.11,.14,.19) + .065 * sheen) * alpha, alpha);
}`;

export function frame(parts) {
  const low = [Infinity, Infinity, Infinity], high = [-Infinity, -Infinity, -Infinity];
  for (const { bounds } of parts) {
    for (let i = 0; i < 3; i++) {
      low[i] = Math.min(low[i], bounds.min[i]);
      high[i] = Math.max(high[i], bounds.max[i]);
    }
  }
  const size = high.map((v, i) => v - low[i]);
  // Face a flat accessory or decal instead of framing its edge.
  const top = size[2] < size[1] * .05;
  const side = !top && size[0] < size[1] * .05;
  return {
    center: low.map((v, i) => v + size[i] / 2),
    radius: Math.max(1e-6, Math.hypot(...size) / 2),
    width: side ? size[1] : size[0], height: top ? size[1] : size[2],
    yaw: side ? Math.PI / 2 : 0, pitch: top ? Math.PI / 2 : 0, zoom: 1, x: 0, y: 0
  };
}

function edges(indices) {
  const result = new Uint32Array(indices.length * 2);
  for (let i = 0; i < indices.length; i += 3) {
    result[i*2] = result[i*2+5] = indices[i];
    result[i*2+1] = result[i*2+2] = indices[i+1];
    result[i*2+3] = result[i*2+4] = indices[i+2];
  }
  return result;
}

function link(gl) {
  const program = gl.createProgram();
  for (const [type, source] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
    gl.deleteShader(shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    gl.deleteProgram(program);
    throw Error(t("mods.efmr3d.webgl"));
  }
  gl.useProgram(program);
  return program;
}

async function upload(gl, texture, { format, width, height, data }) {
  let bitmap;
  if (format === "png" || format === "jpg") {
    const size = Math.min(1, 2048 / Math.max(width, height));
    bitmap = await createImageBitmap(new Blob([data], { type: format === "png" ? "image/png" : "image/jpeg" }), {
      resizeWidth: Math.max(1, Math.round(width * size)), resizeHeight: Math.max(1, Math.round(height * size)),
      premultiplyAlpha: "none", colorSpaceConversion: "none"
    });
  }
  try {
    if (!gl.isTexture(texture)) return false;
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    if (bitmap) {
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, bitmap);
    } else if (format.startsWith("BC")) {
      const s3tc = gl.getExtension("WEBGL_compressed_texture_s3tc");
      const code = {
        BC1: s3tc?.COMPRESSED_RGBA_S3TC_DXT1_EXT,
        BC2: s3tc?.COMPRESSED_RGBA_S3TC_DXT3_EXT,
        BC3: s3tc?.COMPRESSED_RGBA_S3TC_DXT5_EXT,
        BC4: gl.getExtension("EXT_texture_compression_rgtc")?.COMPRESSED_RED_RGTC1_EXT,
        BC5: gl.getExtension("EXT_texture_compression_rgtc")?.COMPRESSED_RED_GREEN_RGTC2_EXT,
        BC7: gl.getExtension("EXT_texture_compression_bptc")?.COMPRESSED_RGBA_BPTC_UNORM_EXT
      }[format.slice(0, 3)];
      if (!code) return false;
      gl.compressedTexImage2D(gl.TEXTURE_2D, 0, code, width, height, 0, data);
    } else if (format === "R8_UNORM") {
      gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, width, height, 0, gl.RED, gl.UNSIGNED_BYTE, data);
    } else {
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, data);
    }
    return gl.getError() === gl.NO_ERROR;
  } finally { bitmap?.close(); }
}

export function createScene(canvas, data) {
  const gl = canvas.getContext("webgl2", { antialias: true, alpha: true });
  if (!gl || gl.isContextLost()) throw Error(t("mods.efmr3d.webgl"));
  const program = link(gl);
  const uniforms = {};
  for (const name of ["center", "scale", "pan", "orbit", "textured", "lines", "useNormal", "useCutout", "useMask", "channel", "invertMask", "opacity"]) {
    uniforms[name] = gl.getUniformLocation(program, name);
  }
  ["diffuse", "normalMap", "cutout", "maskMap"].forEach((name, i) => gl.uniform1i(gl.getUniformLocation(program, name), i));
  const buffers = [], textures = [], arrays = [];
  let disposed = false;
  function buffer(target, values) {
    const id = gl.createBuffer();
    buffers.push(id);
    gl.bindBuffer(target, id);
    gl.bufferData(target, values, gl.STATIC_DRAW);
    return id;
  }
  function newTexture() {
    const id = gl.createTexture();
    textures.push(id);
    gl.bindTexture(gl.TEXTURE_2D, id);
    return id;
  }
  const white = newTexture();
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([255,255,255,255]));
  const meshes = data.meshes.map(mesh => {
    const array = gl.createVertexArray();
    arrays.push(array);
    gl.bindVertexArray(array);
    const attributes = [mesh.positions, mesh.normals, mesh.uv].map((values, i) => {
      if (!values) return;
      const id = buffer(gl.ARRAY_BUFFER, values);
      gl.vertexAttribPointer(i, i === 2 ? 2 : 3, gl.FLOAT, false, 0, 0);
      gl.enableVertexAttribArray(i);
      return id;
    });
    const triangles = buffer(gl.ELEMENT_ARRAY_BUFFER, mesh.indices);
    return { array, mesh, triangles, attributes, positions: mesh.positions, normals: mesh.normals };
  });
  gl.enable(gl.DEPTH_TEST);
  gl.depthFunc(gl.LEQUAL);
  const maps = [];
  async function loadTextures() {
    const warnings = [];
    for (const item of data.textures) {
      if (disposed) break;
      const id = newTexture();
      const ok = await upload(gl, id, item).catch(() => false);
      maps.push(ok ? id : null);
      if (!ok) warnings.push(t("mods.efmr3d.textureFailed", { file: item.name }));
    }
    return warnings;
  }
  function draw(camera, { hidden, wire, materials, weights, normals = true }) {
    if (disposed) return;
    const { yaw, pitch, x, y, zoom, center, radius, width, height } = camera;
    const aspect = canvas.width / canvas.height;
    const scale = 1.8 * zoom / Math.max(height, width / aspect, radius * .4);
    gl.viewport(0, 0, canvas.width, canvas.height);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.uniform3fv(uniforms.center, center);
    gl.uniform3f(uniforms.scale, scale/aspect, scale, -.85/radius);
    gl.uniform2f(uniforms.pan, x, y);
    gl.uniform4f(uniforms.orbit, Math.cos(yaw), Math.sin(yaw), Math.cos(pitch), Math.sin(pitch));
    gl.uniform1i(uniforms.lines, wire);
    const transparent = [];
    function drawPart(entry, part) {
      gl.bindVertexArray(entry.array);
      function bind(unit, id, flag) {
        const map = !wire && materials && maps[id];
        gl.activeTexture(gl.TEXTURE0 + unit);
        gl.bindTexture(gl.TEXTURE_2D, map || white);
        gl.uniform1i(uniforms[flag], !!map);
      }
      bind(0, part.texture, "textured");
      bind(1, normals ? part.normal : -1, "useNormal");
      bind(2, part.cutout, "useCutout");
      bind(3, part.mask, "useMask");
      gl.uniform1i(uniforms.channel, part.channel ?? 3);
      gl.uniform1i(uniforms.invertMask, !!part.invert);
      gl.uniform1f(uniforms.opacity, part.opacity);
      const factor = wire ? 2 : 1;
      gl.drawElements(wire ? gl.LINES : gl.TRIANGLES, part.count * factor, gl.UNSIGNED_INT, part.offset * factor * 4);
    }
    for (const entry of meshes) {
      const { mesh, array, triangles } = entry;
      gl.bindVertexArray(array);
      if (weights !== entry.weights || hidden !== entry.hidden) {
        const positions = weights !== entry.weights ? deform(mesh, weights || {}) : entry.positions;
        const updated = surfaceNormals(mesh, positions, hidden);
        for (const [i, values] of [positions, updated].entries()) {
          if (values === (i === 0 ? entry.positions : entry.normals)) continue;
          gl.bindBuffer(gl.ARRAY_BUFFER, entry.attributes[i]);
          gl.bufferSubData(gl.ARRAY_BUFFER, 0, values);
        }
        Object.assign(entry, { weights, hidden, positions, normals: updated });
      }
      if (wire && !entry.lines) entry.lines = buffer(gl.ELEMENT_ARRAY_BUFFER, edges(mesh.indices));
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, wire ? entry.lines : triangles);
      for (const part of mesh.parts) {
        if (hidden.has(part)) continue;
        if (!wire && (part.opacity < 1 || part.mask >= 0)) {
          const { min, max } = part.bounds;
          const d = (min[0]+max[0]) * Math.sin(yaw) - (min[1]+max[1]) * Math.cos(yaw);
          transparent.push({ entry, part, depth: d * Math.cos(pitch) + (min[2]+max[2]) * Math.sin(pitch) });
        } else drawPart(entry, part);
      }
    }
    if (transparent.length) {
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      gl.depthMask(false);
      for (const { entry, part } of transparent.sort((a,b) => a.depth - b.depth)) drawPart(entry, part);
      gl.depthMask(true);
      gl.disable(gl.BLEND);
    }
    gl.activeTexture(gl.TEXTURE0);
    if (gl.isContextLost() || gl.getError() !== gl.NO_ERROR) throw Error(t("mods.efmr3d.webgl"));
  }
  function dispose() {
    disposed = true;
    for (const array of arrays) gl.deleteVertexArray(array);
    for (const buffer of buffers) gl.deleteBuffer(buffer);
    for (const texture of textures) gl.deleteTexture(texture);
    gl.useProgram(null);
    gl.deleteProgram(program);
  }
  return { loadTextures, draw, dispose };
}
