import { SpineView, decodePage } from "../preview/spineView.js";

// All modes use the same pair of premultiplied samples. Include alpha-only
// edits as well as colour differences, independently of the checkerboard.
const vertex = `#version 300 es
out vec2 pos;
void main(){
  vec2 p = vec2(gl_VertexID == 1 ? 2. : 0., gl_VertexID == 2 ? 2. : 0.);
  pos = vec2(p.x,1.-p.y);
  gl_Position = vec4(p*2.-1.,0.,1.);
}`;
const fragment = `#version 300 es
precision highp float;
in vec2 pos;
out vec4 color;
uniform sampler2D firstTex, secondTex;
uniform vec2 fitA, fitB, pan;
uniform int mode;
uniform float amount, zoom, gain;
uniform vec3 paper;
uniform float cell;
vec4 pick(sampler2D image, vec2 fit, vec2 p){
  vec2 uv = (p-.5-pan)/zoom/fit+.5;
  if(any(lessThan(uv,vec2(0))) || any(greaterThan(uv,vec2(1))))return vec4(0);
  return texture(image,uv);
}
void main(){
  vec2 p = pos;
  if(mode == 0) p.x = fract(2.*p.x);
  vec4 a = pick(firstTex,fitA,p), b = pick(secondTex,fitB,p);
  vec4 c;
  if(mode == 0) c = pos.x < .5 ? a : b;
  else if(mode == 1) c = mix(a,b,amount);
  else if(mode == 2) c = pos.x < amount ? a : b;
  else {
    vec4 d = abs(a-b);
    float diff = max(max(d.r,d.g),max(d.b,d.a));
    float light = dot(a.rgb,vec3(.2126,.7152,.0722));
    vec3 base = vec3(.072,.078,.098) + light*.32 + a.a*.045;
    float value = clamp((diff-0.5/255.)*gain,0.,1.);
    vec3 heat = mix(vec3(1.,.12,.31),vec3(1.,.90,.27),smoothstep(.36,1.,value));
    color = vec4(mix(base,heat,smoothstep(.0,.4,value)),1.);
    return;
  }
  vec2 grid=floor(gl_FragCoord.xy / cell);
  vec3 bg=paper + vec3(mod(grid.x+grid.y,2.)*.027);
  color=vec4(c.rgb+(1.-c.a)*bg,1.);
}`;

function program(gl) {
  const result = gl.createProgram();
  for (const [type, src] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, src);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(shader));
    gl.attachShader(result, shader);
    gl.deleteShader(shader);
  }
  gl.linkProgram(result);
  if (!gl.getProgramParameter(result, gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(result));
  return result;
}

export async function decode(content, limit = Infinity) {
  const pages = [];
  let sampled = false;
  async function add(bytes, straight, atlas) {
    const blob = new Blob([bytes], { type: "image/png" });
    // Worker output is PNG. Read IHDR before allocating the decoded image.
    const header = new DataView(await blob.slice(0, 24).arrayBuffer());
    const w = header.getUint32(16), h = header.getUint32(20);
    const scale = Math.min(1, limit / Math.max(w, h));
    if (scale < 1) {
      sampled = true;
      // Atlas coordinates still refer to the native image even after resizing.
      if (atlas) { atlas.width ||= w; atlas.height ||= h; }
    }
    const resize = scale < 1 ? { resizeWidth: Math.max(1, Math.round(w * scale)),
      resizeHeight: Math.max(1, Math.round(h * scale)), resizeQuality: "high" } : undefined;
    pages.push(await decodePage(blob, straight, resize));
  }
  try {
    if (content.image) await add(content.image, true);
    else for (const [i, bytes] of content.pages.entries()) {
      const atlas = content.model.atlas.pages[i];
      await add(bytes, atlas.straight, atlas);
    }
    return { pages, sampled, model: content.model, close: () => pages.forEach(page => page.close()) };
  } catch (e) { pages.forEach(page => page.close()); throw e; }
}

export class ComparisonStage {
  constructor(canvas) {
    this.canvas = canvas;
    this.zoom = 1;
    this.offset = [0, 0];
    this.players = [];
    this.textures = [];
    const gl = this.gl = canvas.getContext("webgl2", { alpha: false, antialias: false, preserveDrawingBuffer: true });
    if (!gl) throw Error("WebGL 2");
    this.maxSide = gl.getParameter(gl.MAX_TEXTURE_SIZE);
    this.program = program(gl);
    gl.useProgram(this.program);
    this.u = Object.fromEntries("firstTex secondTex fitA fitB mode amount gain zoom pan paper cell".split(" ")
      .map(name => [name, gl.getUniformLocation(this.program, name)]));
    gl.uniform1i(this.u.firstTex, 0);
    gl.uniform1i(this.u.secondTex, 1);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
    for (let i = 0; i < 2; i++) {
      gl.activeTexture(gl.TEXTURE0 + i);
      const texture = gl.createTexture();
      this.textures.push(texture);
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    }
  }

  load(assets) {
    const gl = this.gl;
    this.ready = false;
    this.animated = !!assets[0].model;
    if (this.animated !== !!assets[1].model) throw Error("Mismatched preview types");
    this.sizes = assets.map(({ pages, model }, i) => {
      if (model) {
        const view = this.players[i] ||= new SpineView(document.createElement("canvas"));
        view.load(model, pages);
      } else {
        gl.activeTexture(gl.TEXTURE0 + i);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, pages[0]);
        gl.generateMipmap(gl.TEXTURE_2D);
      }
      const context = model ? this.players[i].gl : gl;
      const failure = context.getError();
      if (failure !== context.NO_ERROR) throw new RangeError("WebGL texture upload failed (" + failure + ")");
      gl.activeTexture(gl.TEXTURE0 + i);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, model ? gl.LINEAR : gl.LINEAR_MIPMAP_LINEAR);
      return [pages[0].width, pages[0].height];
    });
    this.ready = true;
    const sampled = assets.some(asset => asset.sampled);
    if (!this.animated) return { names: [], initial: "", sampled };
    const [a,b] = this.players;
    const names = a.animations.map(anim => anim.name).filter(name => b.animations.some(anim => anim.name === name));
    return { names, initial: names.includes(a.animation?.name) ? a.animation.name : names[0] || "", sampled };
  }

  animate(name) {
    if (!this.animated) return 0;
    for (const player of this.players) player.setAnimation(name);
    const boxes = this.players.map(p => p.bounds);
    const x = Math.min(...boxes.map(b => b.x)), y = Math.min(...boxes.map(b => b.y));
    const w = Math.max(...boxes.map(b => b.x + b.width)) - x;
    const h = Math.max(...boxes.map(b => b.y + b.height)) - y;
    this.bounds = { x: x + w/2, y: y + h/2, w: Math.max(1,w), h: Math.max(1,h) };
    return Math.max(...this.players.map(p => p.animation?.duration || 0));
  }

  draw(mode, amount, gain, time, dark) {
    if (!this.ready) return;
    const gl = this.gl, c = this.canvas, u = this.u;
    const dpr = Math.min(window.devicePixelRatio || 1, 2, 4096 / Math.max(1,c.clientWidth,c.clientHeight));
    const width = Math.max(2, Math.round(c.clientWidth * dpr / 2) * 2);
    const height = Math.max(1, Math.round(c.clientHeight * dpr));
    if (c.width !== width || c.height !== height) { c.width = width; c.height = height; }
    const pane = mode === 0 ? width / 2 : width;
    gl.viewport(0, 0, width, height);
    gl.uniform1i(u.mode, mode);
    gl.uniform1f(u.amount, amount);
    gl.uniform1f(u.gain, gain);
    gl.uniform1f(u.cell, 14*dpr);
    gl.uniform3fv(u.paper, dark ? [.12,.12,.155] : [.926,.923,.937]);
    gl.uniform1f(u.zoom, this.animated ? 1 : this.zoom);
    gl.uniform2fv(u.pan, this.animated ? [0,0] : this.offset);
    for (let i = 0; i < 2; i++) {
      const fit = i ? u.fitB : u.fitA;
      if (!this.animated) {
        const [w,h] = this.sizes[i], scale = Math.min(pane/w, height/h);
        gl.uniform2f(fit, w*scale/pane, h*scale/height);
        continue;
      }
      const player = this.players[i], box = this.bounds;
      const zoom = .92*this.zoom*Math.min(pane/box.w,height/box.h);
      if (player.canvas.width !== pane) player.canvas.width = pane;
      if (player.canvas.height !== height) player.canvas.height = height;
      player.camera = { x: box.x - this.offset[0]*pane/zoom, y: box.y + this.offset[1]*height/zoom, zoom };
      player.time = time * (player.animation?.duration || 0);
      player.render();
      gl.activeTexture(gl.TEXTURE0 + i);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, player.canvas);
      gl.uniform2f(fit, 1, 1);
    }
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  zoomAt(scale, x, y) {
    const next = Math.max(.25, Math.min(32, this.zoom * scale));
    this.offset = [x, y].map((p,i) => p - (p - this.offset[i])*next/this.zoom);
    this.zoom = next;
  }

  reset() { this.zoom = 1; this.offset = [0,0]; }
  dispose() {
    this.players.forEach(v => v.dispose());
    this.textures.forEach(tex => this.gl.deleteTexture(tex));
    this.gl.deleteProgram(this.program);
  }
}
