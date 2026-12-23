// Draws a posed Spine skeleton with WebGL 2: two-color tint, slot blend modes and
// clipping (through the stencil buffer). Convert straight-alpha pages before mipmap
// generation so transparent padding cannot bleed into a neighbouring sprite. Like Spine,
// it draws without multisampling, which would let the background through between parts.
import { Skeleton, SkeletonData, createAtlas } from "./spine.js";

const VERTEX = `#version 300 es
in vec2 a_position; in vec2 a_uv; in vec4 a_light; in vec3 a_dark;
in vec4 a_bounds;
flat out vec4 v_bounds;
uniform vec4 u_view;
out vec2 v_uv; out vec4 v_light; out vec3 v_dark;
void main() {
  gl_Position = vec4((a_position - u_view.xy) * u_view.zw, 0.0, 1.0);
  v_uv = a_uv; v_light = a_light; v_dark = a_dark;
  v_bounds = a_bounds;
}`;
const FRAGMENT = `#version 300 es
precision highp float;
in vec2 v_uv; in vec4 v_light; in vec3 v_dark;
flat in vec4 v_bounds;
uniform sampler2D u_texture;
uniform bool u_straight;
out vec4 color;
void main() {
  // Mesh UVs can extend beyond trimmed sprites. Never pick up the next
  // attachment, even with tightly repacked or physically enlarged pages.
  vec2 uv = clamp(v_uv, v_bounds.xy, v_bounds.zw);
  vec4 texel = textureGrad(u_texture, uv, dFdx(v_uv), dFdy(v_uv));
  if (any(greaterThan(abs(uv - v_uv) * vec2(textureSize(u_texture, 0)), vec2(1.0)))) texel = vec4(0.0);
  if (u_straight) texel.rgb *= texel.a;
  color = vec4((texel.a - texel.rgb) * v_dark + texel.rgb * v_light.rgb, texel.a * v_light.a);
}`;
const STRIDE = 15;
const QUAD = [0, 1, 2, 2, 3, 0];

function compile(gl, type, source) {
  const shader = gl.createShader(type);
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(shader) || "Shader compile failed");
  return shader;
}

const premultiplied = new WeakSet();
export async function loadImage(url, straight = false) {
  const response = await fetch(url);
  if (!response.ok) throw Error(`HTTP ${response.status}`);
  return decodePage(await response.blob(), straight);
}

export async function decodePage(blob, straight = false, resize) {
  const image = await createImageBitmap(blob, {
    premultiplyAlpha: straight ? "premultiply" : "none", colorSpaceConversion: "none", ...resize,
  });
  if (straight) premultiplied.add(image);
  return image;
}

// The setup pose comes first in the list. Start on a moving pose when the
// model has one, using the same choice for the player and its library card.
export function animationChoices(animations, role) {
  const battle = role === "battle" || role === "front" || role === "back";
  const chibi = battle || role === "build";
  const preferred = chibi ? [battle ? "idle" : "relax", "default"] : ["idle", "default", "relax", "loop"];
  const named = name => animations.find(item => item.name.toLowerCase() === name);
  const pose = chibi && named("default");
  const ordered = pose ? [pose, ...animations.filter(item => item !== pose)] : animations;
  const choices = preferred.map(named).filter(Boolean);
  const initial = choices.find(item => item.duration > 0) || choices[0] || animations[0];
  return { ordered, initial };
}

export class SpineView {
  constructor(canvas) {
    this.canvas = canvas;
    const gl = canvas.getContext("webgl2", { stencil: true, premultipliedAlpha: true, alpha: true, antialias: false, preserveDrawingBuffer: true });
    if (!gl) throw Error("WebGL 2 is not available");
    this.gl = gl;
    const program = gl.createProgram();
    gl.attachShader(program, compile(gl, gl.VERTEX_SHADER, VERTEX));
    gl.attachShader(program, compile(gl, gl.FRAGMENT_SHADER, FRAGMENT));
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(program) || "Shader link failed");
    this.program = program;
    this.view = gl.getUniformLocation(program, "u_view");
    this.straightLocation = gl.getUniformLocation(program, "u_straight");
    this.vao = gl.createVertexArray();
    gl.bindVertexArray(this.vao);
    this.vertexBuffer = gl.createBuffer();
    this.indexBuffer = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, this.vertexBuffer);
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, this.indexBuffer);
    let offset = 0;
    for (const [name, size] of [["a_position", 2], ["a_uv", 2], ["a_light", 4], ["a_dark", 3], ["a_bounds", 4]]) {
      const location = gl.getAttribLocation(program, name);
      gl.enableVertexAttribArray(location);
      gl.vertexAttribPointer(location, size, gl.FLOAT, false, STRIDE * 4, offset * 4);
      offset += size;
    }
    this.vertices = new Float32Array(STRIDE * 4096);
    this.indices = new Uint32Array(8192);
    this.vertexCount = 0;
    this.indexCount = 0;
    this.textures = [];
    this.camera = { x: 0, y: 0, zoom: 1 };
    this.time = 0;
    this.speed = 1;
    this.playing = true;
  }
  // model: the tools' description; pages: decoded page images in atlas order.
  load(model, pages, role = model.role) {
    const gl = this.gl;
    for (const texture of this.textures) gl.deleteTexture(texture);
    this.textures = pages.map(image => {
      const texture = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image);
      gl.generateMipmap(gl.TEXTURE_2D);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      return texture;
    });
    // Raw inputs supplied directly to the view still use the shader conversion.
    this.straight = model.atlas.pages.map((page, i) => page.straight === true && !premultiplied.has(pages[i]));
    const atlas = createAtlas({ pages: model.atlas.pages.map((page, index) => ({ ...page, imageWidth: pages[index]?.width, imageHeight: pages[index]?.height })), regions: model.atlas.regions });
    if (["front", "back", "battle", "build"].includes(role)) {
      for (const r of atlas.regions.values()) {
        const page = pages[r.page];
        if (!page || !r.width || !r.height) continue;
        const rotated = r.rotate === 90 || r.rotate === 270;
        const w = (rotated ? r.height : r.width) / r.pageWidth;
        const h = (rotated ? r.width : r.height) / r.pageHeight;
        const x = r.x / r.pageWidth, y = r.y / r.pageHeight;
        const dx = Math.min(w, 1 / page.width) / 2, dy = Math.min(h, 1 / page.height) / 2;
        r.sampleBounds = [x + dx, y + dy, x + w - dx, y + h - dy];
      }
    }
    this.data = new SkeletonData(model.skeleton, atlas);
    // What the game's camera shows of a dynamic illustration (minX, minY, maxX, maxY), when the bundle says.
    this.frame = Array.isArray(model.view) && model.view.length === 4 ? model.view : null;
    this.skeleton = new Skeleton(this.data);
    const { ordered, initial } = animationChoices(this.data.animations, role);
    this.animations = ordered;
    this.setAnimation(initial?.name || null);
    return { animations: this.animations.map(item => ({ name: item.name, duration: item.duration })), missingRegions: [...this.data.missingRegions] };
  }
  setAnimation(name) {
    this.animation = this.animations.find(item => item.name === name) || null;
    this.time = 0;
    this.fit();
  }
  // Frame the whole animation: the union of its poses at a few moments.
  fit() {
    if (this.frame) {
      const [minX, minY, maxX, maxY] = this.frame;
      this.bounds = { x: minX, y: minY, width: maxX - minX, height: maxY - minY };
      this.resetCamera();
      return;
    }
    const skeleton = this.skeleton, animation = this.animation;
    let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
    const steps = animation?.duration > 0 ? 8 : 1;
    for (let step = 0; step < steps; step++) {
      skeleton.pose(animation, animation ? animation.duration * step / steps : 0);
      const box = skeleton.bounds();
      if (!box.width && !box.height) continue;
      minX = Math.min(minX, box.x); minY = Math.min(minY, box.y);
      maxX = Math.max(maxX, box.x + box.width); maxY = Math.max(maxY, box.y + box.height);
    }
    this.bounds = Number.isFinite(minX) ? { x: minX, y: minY, width: maxX - minX, height: maxY - minY } : { x: -100, y: -100, width: 200, height: 200 };
    this.resetCamera();
  }
  // The zoom that shows the whole framing in the canvas.
  fitZoom() {
    const { width, height } = this.size();
    const box = this.bounds;
    return Math.min(width / Math.max(box.width, 1), height / Math.max(box.height, 1)) * (this.frame ? 1 : 0.92);
  }
  resetCamera() {
    const box = this.bounds;
    this.fitted = this.fitZoom();
    this.camera = { x: box.x + box.width / 2, y: box.y + box.height / 2, zoom: this.fitted };
  }
  // A new canvas size keeps what is in view: the same centre, zoomed as much relative to the fit.
  resized() {
    const relative = this.camera.zoom / (this.fitted || this.camera.zoom);
    this.fitted = this.fitZoom();
    this.camera.zoom = Math.min(Math.max(this.fitted * relative, 0.01), 100);
  }
  // What a remount or a move to full screen carries over.
  snapshot() {
    return { animation: this.animation?.name || null, time: this.time, playing: this.playing, camera: { x: this.camera.x, y: this.camera.y, relative: this.camera.zoom / (this.fitted || this.camera.zoom) } };
  }
  restore(state) {
    if (state.animation && state.animation !== this.animation?.name) this.setAnimation(state.animation);
    this.time = Math.min(Math.max(state.time, 0), this.animation?.duration || 0);
    this.playing = state.playing;
    this.fitted = this.fitZoom();
    this.camera = { x: state.camera.x, y: state.camera.y, zoom: Math.min(Math.max(this.fitted * state.camera.relative, 0.01), 100) };
  }
  seek(time) {
    if (this.animation) this.time = Math.min(Math.max(time, 0), this.animation.duration);
  }
  size() {
    return { width: this.canvas.width || 1, height: this.canvas.height || 1 };
  }
  // Pixels of the canvas element, scaled by the device pixel ratio.
  panBy(dx, dy) {
    this.camera.x -= dx / this.camera.zoom;
    this.camera.y += dy / this.camera.zoom;
  }
  zoomAt(factor, px, py) {
    if (!Number.isFinite(factor) || !Number.isFinite(px) || !Number.isFinite(py) || factor <= 0) return;
    const { width, height } = this.size();
    const worldX = this.camera.x + (px - width / 2) / this.camera.zoom, worldY = this.camera.y - (py - height / 2) / this.camera.zoom;
    this.camera.zoom = Math.min(Math.max(this.camera.zoom * factor, 0.01), 100);
    this.camera.x = worldX - (px - width / 2) / this.camera.zoom;
    this.camera.y = worldY + (py - height / 2) / this.camera.zoom;
  }
  advance(seconds) {
    if (this.playing && this.animation?.duration > 0) this.time = (this.time + seconds * this.speed) % this.animation.duration;
  }
  render() {
    const gl = this.gl, skeleton = this.skeleton;
    const { width, height } = this.size();
    gl.viewport(0, 0, width, height);
    gl.clearColor(0, 0, 0, 0);
    gl.clearStencil(0);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.STENCIL_BUFFER_BIT);
    if (!skeleton) return;
    skeleton.pose(this.animation, this.time);
    gl.useProgram(this.program);
    gl.bindVertexArray(this.vao);
    gl.uniform4f(this.view, this.camera.x, this.camera.y, this.camera.zoom * 2 / width, this.camera.zoom * 2 / height);
    gl.enable(gl.BLEND);
    this.page = -1;
    this.blend = "";
    let clip = null;
    const endClip = slot => {
      if (!clip || (slot && clip.end !== slot.data)) return;
      this.flush();
      gl.disable(gl.STENCIL_TEST);
      clip = null;
    };
    for (const slot of skeleton.drawOrder) {
      const attachment = slot.attachment;
      if (!slot.bone.active || !attachment) { endClip(slot); continue; }
      if (attachment.type === "clipping") {
        if (!clip) {
          clip = attachment;
          this.flush();
          this.writeClip(skeleton.attachmentVertices(slot, true));
        }
        endClip(slot);
        continue;
      }
      if ((attachment.type === "region" || attachment.type === "mesh") && attachment.region) {
        const color = slot.color, tint = attachment.color;
        const alpha = color[3] * tint[3];
        if (alpha > 0) {
          const light = [color[0] * tint[0] * alpha, color[1] * tint[1] * alpha, color[2] * tint[2] * alpha, alpha];
          const dark = slot.dark ? [slot.dark[0] * alpha, slot.dark[1] * alpha, slot.dark[2] * alpha] : [0, 0, 0];
          const triangles = attachment.type === "region" ? QUAD : attachment.triangles;
          this.push(attachment.region.page, slot.data.blend, skeleton.attachmentVertices(slot, true), attachment.uvs, triangles, light, dark, attachment.region.sampleBounds);
        }
      }
      endClip(slot);
    }
    this.flush();
    if (clip) gl.disable(gl.STENCIL_TEST);
  }
  writeClip(polygon) {
    const gl = this.gl;
    gl.enable(gl.STENCIL_TEST);
    gl.clear(gl.STENCIL_BUFFER_BIT);
    gl.colorMask(false, false, false, false);
    gl.stencilFunc(gl.ALWAYS, 0, 1);
    gl.stencilOp(gl.KEEP, gl.KEEP, gl.INVERT);
    // A fan over any simple polygon covers its inside an odd number of times.
    const count = polygon.length / 2, triangles = [];
    for (let index = 1; index < count - 1; index++) triangles.push(0, index, index + 1);
    this.push(Math.max(this.page, 0), "normal", polygon, new Float32Array(polygon.length), triangles, [0, 0, 0, 0], [0, 0, 0]);
    this.flush();
    gl.colorMask(true, true, true, true);
    gl.stencilFunc(gl.EQUAL, 1, 1);
    gl.stencilOp(gl.KEEP, gl.KEEP, gl.KEEP);
  }
  push(page, blend, positions, uvs, triangles, light, dark, bounds) {
    if (page !== this.page || blend !== this.blend) {
      this.flush();
      this.page = page;
      this.blend = blend;
    }
    const count = positions.length / 2;
    if ((this.vertexCount + count) * STRIDE > this.vertices.length) {
      const grown = new Float32Array(Math.max(this.vertices.length * 2, (this.vertexCount + count) * STRIDE));
      grown.set(this.vertices);
      this.vertices = grown;
    }
    if (this.indexCount + triangles.length > this.indices.length) {
      const grown = new Uint32Array(Math.max(this.indices.length * 2, this.indexCount + triangles.length));
      grown.set(this.indices);
      this.indices = grown;
    }
    const base = this.vertexCount;
    let offset = base * STRIDE;
    const vertices = this.vertices;
    for (let index = 0; index < count; index++, offset += STRIDE) {
      vertices[offset] = positions[index * 2];
      vertices[offset + 1] = positions[index * 2 + 1];
      vertices[offset + 2] = uvs[index * 2];
      vertices[offset + 3] = uvs[index * 2 + 1];
      vertices[offset + 4] = light[0]; vertices[offset + 5] = light[1]; vertices[offset + 6] = light[2]; vertices[offset + 7] = light[3];
      vertices[offset + 8] = dark[0]; vertices[offset + 9] = dark[1]; vertices[offset + 10] = dark[2];
      vertices[offset + 11] = bounds?.[0] ?? -1; vertices[offset + 12] = bounds?.[1] ?? -1;
      vertices[offset + 13] = bounds?.[2] ?? 2; vertices[offset + 14] = bounds?.[3] ?? 2;
    }
    for (const index of triangles) this.indices[this.indexCount++] = base + index;
    this.vertexCount += count;
  }
  flush() {
    if (!this.indexCount) return;
    const gl = this.gl;
    const texture = this.textures[this.page];
    if (texture) {
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.uniform1i(this.straightLocation, this.straight[this.page] ? 1 : 0);
      switch (this.blend) {
        case "additive": gl.blendFunc(gl.ONE, gl.ONE); break;
        case "multiply": gl.blendFunc(gl.DST_COLOR, gl.ONE_MINUS_SRC_ALPHA); break;
        case "screen": gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_COLOR); break;
        default: gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      }
      gl.bufferData(gl.ARRAY_BUFFER, this.vertices.subarray(0, this.vertexCount * STRIDE), gl.STREAM_DRAW);
      gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, this.indices.subarray(0, this.indexCount), gl.STREAM_DRAW);
      gl.drawElements(gl.TRIANGLES, this.indexCount, gl.UNSIGNED_INT, 0);
    }
    this.vertexCount = 0;
    this.indexCount = 0;
  }
  dispose() {
    const gl = this.gl;
    for (const texture of this.textures) gl.deleteTexture(texture);
    this.textures = [];
    gl.deleteBuffer(this.vertexBuffer);
    gl.deleteBuffer(this.indexBuffer);
    gl.deleteVertexArray(this.vao);
    gl.deleteProgram(this.program);
  }
}
