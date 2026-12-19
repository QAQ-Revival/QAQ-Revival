import { t } from "../../../../shared/i18n/index.mjs";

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
out vec3 facing;
vec3 rotatePoint(vec3 p) {
  float x = dot(p.xy, orbit.xy);
  float d = dot(p.xy, vec2(orbit.y, -orbit.x));
  return vec3(x, p.z * orbit.z - d * orbit.w, p.z * orbit.w + d * orbit.z);
}
void main() {
  vec3 p = rotatePoint(position - center) * scale;
  gl_Position = vec4(p.xy + pan, p.z, 1.);
  facing = rotatePoint(normalize(normal));
  texcoord = uv;
}`;
const fragment = `#version 300 es
precision highp float;
uniform sampler2D diffuse;
uniform bool textured, lines;
in vec2 texcoord;
in vec3 facing;
out vec4 color;
void main() {
  if (lines) {
    color = vec4(.62,.89,1.,1.);
    return;
  }
  vec3 n = normalize(facing);
  if (n.z < 0.) n = -n;
  vec3 base = textured ? texture(diffuse,texcoord).rgb : vec3(.72,.77,.85);
  float light = dot(n, normalize(vec3(-.45,.72,.63)));
  float rim = pow(1. - clamp(n.z,0.,1.), 3.);
  float sheen = pow(max(0.,dot(n, normalize(vec3(-.25,.35,.92)))), 24.);
  vec3 lit = base * (.65 + .40 * max(light,0.) + .09 * n.y);
  color = vec4(lit + rim * vec3(.11,.14,.19) + .065 * sheen, 1.);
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
      resizeWidth: Math.max(1, Math.round(width * size)), resizeHeight: Math.max(1, Math.round(height * size))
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
        BC7: gl.getExtension("EXT_texture_compression_bptc")?.COMPRESSED_RGBA_BPTC_UNORM_EXT
      }[format.slice(0, 3)];
      if (!code) return false;
      gl.compressedTexImage2D(gl.TEXTURE_2D, 0, code, width, height, 0, data);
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
  for (const name of ["center", "scale", "pan", "orbit", "textured", "lines"]) {
    uniforms[name] = gl.getUniformLocation(program, name);
  }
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
    [mesh.positions, mesh.normals, mesh.uv].forEach((values, i) => {
      if (!values) return;
      buffer(gl.ARRAY_BUFFER, values);
      gl.vertexAttribPointer(i, i === 2 ? 2 : 3, gl.FLOAT, false, 0, 0);
      gl.enableVertexAttribArray(i);
    });
    const triangles = buffer(gl.ELEMENT_ARRAY_BUFFER, mesh.indices);
    return { array, mesh, triangles };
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
  function draw(camera, { hidden, wire, materials }) {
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
    for (const entry of meshes) {
      const { mesh, array, triangles } = entry;
      gl.bindVertexArray(array);
      if (wire && !entry.lines) entry.lines = buffer(gl.ELEMENT_ARRAY_BUFFER, edges(mesh.indices));
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, wire ? entry.lines : triangles);
      for (const part of mesh.parts) {
        if (hidden.has(part)) continue;
        const map = !wire && materials && maps[part.texture];
        gl.uniform1i(uniforms.textured, !!map);
        gl.bindTexture(gl.TEXTURE_2D, map || white);
        const factor = wire ? 2 : 1;
        gl.drawElements(wire ? gl.LINES : gl.TRIANGLES, part.count * factor, gl.UNSIGNED_INT, part.offset * factor * 4);
      }
    }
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
