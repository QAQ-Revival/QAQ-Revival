// Spine 3.8 skeletons for the Mod preview: setup pose, constraints and one
// animation at a time. Written from the Spine 3.8 export format; the data comes
// from the Arknights tools (binary skeletons arrive as Spine JSON) and the atlas
// they read, so the renderer never parses a Mod file itself.

const f32 = Math.fround;
const DEG = f32(Math.PI / 180);
const cosDeg = degrees => f32(Math.cos(f32(f32(degrees) * DEG)));
const sinDeg = degrees => f32(Math.sin(f32(f32(degrees) * DEG)));
// A one-ulp difference on mirrored axes can select the opposite half-turn
// when blending shear. Round at the same matrix boundaries as Spine.
const dot = (a, b, x, y) => f32(f32(a * x) + f32(b * y));
const length2D = (x, y) => f32(Math.sqrt(dot(x, y, x, y)));
const wrapDegrees = value => value - (16384 - Math.trunc(16384.499999999996 - value / 360)) * 360;
const PI = f32(Math.PI);
const wrapRadians = value => value > PI ? value - 2 * PI : value < -PI ? value + 2 * PI : value;

function parseColor(value, fallback = "ffffffff") {
  const hex = String(value || fallback).padEnd(8, "f");
  return [0, 2, 4, 6].map(index => parseInt(hex.slice(index, index + 2), 16) / 255);
}
const pick = (value, fallback) => value === undefined || value === null ? fallback : value;

// Vertex lists of weighted attachments become a bone list and an [x, y, weight] list.
function readVertices(values, vertexCount) {
  if (values.length === vertexCount * 2) return { bones: null, vertices: Float32Array.from(values), worldVerticesLength: vertexCount * 2 };
  const bones = [], vertices = [];
  for (let index = 0; index < values.length;) {
    const count = values[index++];
    bones.push(count);
    for (let end = index + count * 4; index < end; index += 4) {
      bones.push(values[index]);
      vertices.push(values[index + 1], values[index + 2], values[index + 3]);
    }
  }
  return { bones, vertices: Float32Array.from(vertices), worldVerticesLength: vertexCount * 2 };
}

// Spine 3.8 interpolates along ten straight segments, even for very
// steep curves. Solving the cubic exactly gives different poses near a key.
function curveSamples(frame) {
  const curve = frame.curve;
  if (!Array.isArray(curve) && typeof curve !== "number") return null;
  const [x1, y1, x2, y2] = Array.isArray(curve) ? curve : [curve, pick(frame.c2, 0), pick(frame.c3, 1), pick(frame.c4, 1)];
  const points = new Float32Array(18);
  // Forward differences in the same single precision as exported timelines.
  function axis(start, end, offset) {
    const second = f32(f32(-2 * start + end) * f32(0.03));
    const third = f32(f32(f32(f32(start - end) * 3) + 1) * f32(0.006));
    let acceleration = f32(second * 2 + third);
    let velocity = f32(f32(f32(start * f32(0.3)) + second) + f32(third * f32(1 / 6)));
    let value = velocity;
    for (let i = offset; i < points.length; i += 2) {
      points[i] = value;
      velocity = f32(velocity + acceleration);
      acceleration = f32(acceleration + third);
      value = f32(value + velocity);
    }
  }
  axis(x1, x2, 0);
  axis(y1, y2, 1);
  return points;
}
function bezierPercent(points, percent) {
  let x = 0, y = 0;
  for (let i = 0; i < points.length; i += 2) {
    const next = points[i];
    if (next >= percent) return next === x ? y : y + (points[i + 1] - y) * (percent - x) / (next - x);
    x = next;
    y = points[i + 1];
  }
  return y + (1 - y) * (percent - x) / (1 - x);
}
// Some exports append a second run of attachment keys to a timeline.
// Use the same interval search for continuous and discrete keys.
function keyBefore(frames, time) {
  const last = frames.length - 1;
  if (time >= frames[last].time) return last;
  let low = 0, high = last - 1;
  while (low < high) {
    const i = (low + high) >> 1;
    if (frames[i + 1].time <= time) low = i + 1;
    else high = i;
  }
  return low;
}
function sample(frames, time) {
  if (time < frames[0].time) return null;
  const low = keyBefore(frames, time);
  const from = frames[low], to = frames[low + 1];
  if (!to) return { from, to: from, percent: 0 };
  let percent = f32(1 - f32(f32(time - to.time) / (f32(from.time - to.time) || -1)));
  if (from.curve === "stepped") percent = 0;
  else if (from.samples) percent = bezierPercent(from.samples, percent);
  return { from, to, percent };
}
const lerp = (a, b, percent) => f32(a + f32(f32(b - a) * f32(percent)));

export class SkeletonData {
  constructor(json, atlas) {
    this.atlas = atlas;
    this.bones = json.bones.map((bone, index) => ({
      index, name: bone.name, parent: null, parentName: bone.parent, length: pick(bone.length, 0),
      x: pick(bone.x, 0), y: pick(bone.y, 0), rotation: pick(bone.rotation, 0), scaleX: pick(bone.scaleX, 1), scaleY: pick(bone.scaleY, 1),
      shearX: pick(bone.shearX, 0), shearY: pick(bone.shearY, 0), transform: bone.transform || "normal", skinRequired: !!bone.skin
    }));
    const boneByName = new Map(this.bones.map(bone => [bone.name, bone]));
    for (const bone of this.bones) if (bone.parentName) bone.parent = boneByName.get(bone.parentName);
    this.slots = (json.slots || []).map((slot, index) => ({
      index, name: slot.name, bone: boneByName.get(slot.bone), color: parseColor(slot.color),
      dark: slot.dark ? parseColor(slot.dark + "ff") : null, attachment: slot.attachment ?? null, blend: slot.blend || "normal"
    }));
    const slotByName = new Map(this.slots.map(slot => [slot.name, slot]));
    const bonesOf = names => (names || []).map(name => boneByName.get(name));
    this.ik = (json.ik || []).map(item => ({
      kind: "ik", name: item.name, order: pick(item.order, 0), skinRequired: !!item.skin, bones: bonesOf(item.bones), target: boneByName.get(item.target),
      mix: pick(item.mix, 1), softness: pick(item.softness, 0), bend: item.bendPositive === false ? -1 : 1,
      compress: !!item.compress, stretch: !!item.stretch, uniform: !!item.uniform
    }));
    this.transform = (json.transform || []).map(item => ({
      kind: "transform", name: item.name, order: pick(item.order, 0), skinRequired: !!item.skin, bones: bonesOf(item.bones), target: boneByName.get(item.target),
      local: !!item.local, relative: !!item.relative, offsetRotation: pick(item.rotation, 0), offsetX: pick(item.x, 0), offsetY: pick(item.y, 0),
      offsetScaleX: pick(item.scaleX, 0), offsetScaleY: pick(item.scaleY, 0), offsetShearY: pick(item.shearY, 0),
      rotateMix: pick(item.rotateMix, 1), translateMix: pick(item.translateMix, 1), scaleMix: pick(item.scaleMix, 1), shearMix: pick(item.shearMix, 1)
    }));
    this.path = (json.path || []).map(item => ({
      kind: "path", name: item.name, order: pick(item.order, 0), skinRequired: !!item.skin, bones: bonesOf(item.bones), target: slotByName.get(item.target),
      positionMode: item.positionMode || "percent", spacingMode: item.spacingMode || "length", rotateMode: item.rotateMode || "tangent",
      offsetRotation: pick(item.rotation, 0), position: pick(item.position, 0), spacing: pick(item.spacing, 0),
      rotateMix: pick(item.rotateMix, 1), translateMix: pick(item.translateMix, 1)
    }));
    if ([...this.slots, ...this.ik, ...this.transform].some(item => !(item.bone || item.target) || item.bones?.some(bone => !bone)) || this.path.some(item => !item.target || item.bones.some(bone => !bone))) throw Error("Invalid skeleton references");
    this.missingRegions = new Set();
    this.skins = (Array.isArray(json.skins) ? json.skins : Object.entries(json.skins || {}).map(([name, attachments]) => ({ name, attachments }))).map(skin => this.readSkin(skin, slotByName));
    this.defaultSkin = this.skins.find(skin => skin.name === "default") || null;
    // A linked mesh may name another linked mesh; resolve until none is left.
    let linked = this.skins.flatMap(skin => [...skin.attachments].filter(([, attachment]) => attachment.type === "linkedmesh"));
    while (linked.length) {
      const waiting = linked.filter(([key, attachment]) => {
        const owner = attachment.parentSkin ? this.skins.find(item => item.name === attachment.parentSkin) : this.defaultSkin;
        const parent = owner?.attachments.get(key.slice(0, key.indexOf("\0") + 1) + attachment.parentName);
        if (parent?.type === "linkedmesh") return true;
        if (parent?.type !== "mesh") throw Error("Linked mesh without parent");
        Object.assign(attachment, { type: "mesh", bones: parent.bones, vertices: parent.vertices, worldVerticesLength: parent.worldVerticesLength, regionUVs: parent.regionUVs, triangles: parent.triangles, deformAttachment: attachment.inheritDeform ? parent.deformAttachment : attachment });
        attachment.uvs = this.meshUVs(attachment);
        return false;
      });
      if (waiting.length === linked.length) throw Error("Linked mesh without parent");
      linked = waiting;
    }
    this.events = json.events || {};
    this.animations = Object.entries(json.animations || {}).map(([name, animation]) => this.readAnimation(name, animation, boneByName, slotByName));
    this.width = pick(json.skeleton?.width, 0);
    this.height = pick(json.skeleton?.height, 0);
  }
  region(name) {
    const region = this.atlas.regions.get(name) || this.atlas.regions.get(name.trim());
    if (!region) this.missingRegions.add(name);
    return region || null;
  }
  meshUVs(mesh) {
    const region = mesh.region, uvs = new Float32Array(mesh.regionUVs.length), source = mesh.regionUVs;
    if (!region) return uvs;
    const { pageWidth, pageHeight } = region;
    if (region.rotate === 90) {
      const u = (region.x - (region.originalHeight - region.offsetY - region.height)) / pageWidth;
      const v = (region.y - (region.originalWidth - region.offsetX - region.width)) / pageHeight;
      const width = region.originalHeight / pageWidth, height = region.originalWidth / pageHeight;
      for (let index = 0; index < uvs.length; index += 2) {
        uvs[index] = u + source[index + 1] * width;
        uvs[index + 1] = v + (1 - source[index]) * height;
      }
      return uvs;
    }
    if (region.rotate === 180) {
      const u = (region.x - (region.originalWidth - region.offsetX - region.width)) / pageWidth, v = (region.y - region.offsetY) / pageHeight;
      const width = region.originalWidth / pageWidth, height = region.originalHeight / pageHeight;
      for (let index = 0; index < uvs.length; index += 2) {
        uvs[index] = u + (1 - source[index]) * width;
        uvs[index + 1] = v + (1 - source[index + 1]) * height;
      }
      return uvs;
    }
    if (region.rotate === 270) {
      const u = (region.x - region.offsetY) / pageWidth, v = (region.y - region.offsetX) / pageHeight;
      const width = region.originalHeight / pageWidth, height = region.originalWidth / pageHeight;
      for (let index = 0; index < uvs.length; index += 2) {
        uvs[index] = u + (1 - source[index + 1]) * width;
        uvs[index + 1] = v + source[index] * height;
      }
      return uvs;
    }
    const u = (region.x - region.offsetX) / pageWidth;
    const v = (region.y - (region.originalHeight - region.offsetY - region.height)) / pageHeight;
    const width = region.originalWidth / pageWidth, height = region.originalHeight / pageHeight;
    for (let index = 0; index < uvs.length; index += 2) {
      uvs[index] = u + source[index] * width;
      uvs[index + 1] = v + source[index + 1] * height;
    }
    return uvs;
  }
  readSkin(skin, slotByName) {
    const attachments = new Map();
    for (const [slotName, entries] of Object.entries(skin.attachments || {})) {
      const slot = slotByName.get(slotName);
      if (!slot) throw Error("Skin names a missing slot");
      for (const [key, value] of Object.entries(entries)) {
        const attachment = this.readAttachment(value, key, slotByName);
        if (attachment) attachments.set(slot.index + "\0" + key, attachment);
      }
    }
    return { name: skin.name, attachments, bones: new Set(skin.bones || []), constraints: new Set([...(skin.ik || []), ...(skin.transform || []), ...(skin.path || [])]) };
  }
  readAttachment(value, key, slotByName) {
    const type = value.type || "region", name = value.name || key, path = value.path || name, color = parseColor(value.color);
    if (type === "region") {
      const attachment = { type, name, color, region: this.region(path), x: pick(value.x, 0), y: pick(value.y, 0), rotation: pick(value.rotation, 0), scaleX: pick(value.scaleX, 1), scaleY: pick(value.scaleY, 1), width: pick(value.width, 32), height: pick(value.height, 32) };
      attachment.offset = regionOffset(attachment);
      attachment.uvs = regionUVs(attachment.region);
      return attachment;
    }
    if (type === "mesh") {
      const regionUVs = Float32Array.from(value.uvs);
      const attachment = { type, name, color, region: this.region(path), regionUVs, triangles: Uint16Array.from(value.triangles), ...readVertices(value.vertices, regionUVs.length / 2) };
      attachment.deformAttachment = attachment;
      attachment.uvs = this.meshUVs(attachment);
      return attachment;
    }
    if (type === "linkedmesh") return { type, name, color, region: this.region(path), parentName: value.parent, parentSkin: value.skin || null, inheritDeform: value.deform !== false };
    if (type === "path") {
      const attachment = { type, name, closed: !!value.closed, constantSpeed: value.constantSpeed !== false, lengths: Float32Array.from(value.lengths || []), ...readVertices(value.vertices, value.vertexCount) };
      attachment.deformAttachment = attachment;
      return attachment;
    }
    if (type === "clipping") {
      const attachment = { type, name, end: slotByName.get(value.end) || null, ...readVertices(value.vertices, value.vertexCount) };
      attachment.deformAttachment = attachment;
      return attachment;
    }
    // Bounding boxes and points do not draw.
    return null;
  }
  readAnimation(name, animation, boneByName, slotByName) {
    const timelines = [];
    let duration = 0;
    const add = (kind, target, frames, extra = {}) => {
      if (!target || !frames?.length) return;
      frames = frames.map(frame => ({ ...frame, time: pick(frame.time, 0), samples: curveSamples(frame) }));
      duration = Math.max(duration, frames.at(-1).time);
      timelines.push({ kind, target, frames, ...extra });
    };
    for (const [slotName, entries] of Object.entries(animation.slots || {})) {
      const slot = slotByName.get(slotName);
      add("attachment", slot, entries.attachment);
      add("color", slot, entries.color?.map(frame => ({ ...frame, color: parseColor(frame.color) })));
      add("twoColor", slot, entries.twoColor?.map(frame => ({ ...frame, light: parseColor(frame.light), dark: parseColor(frame.dark + "ff") })));
    }
    for (const [boneName, entries] of Object.entries(animation.bones || {})) {
      const bone = boneByName.get(boneName);
      add("rotate", bone, entries.rotate?.map(frame => ({ ...frame, angle: pick(frame.angle, 0) })));
      for (const [kind, fallback] of [["translate", 0], ["scale", 1], ["shear", 0]]) add(kind, bone, entries[kind]?.map(frame => ({ ...frame, x: pick(frame.x, fallback), y: pick(frame.y, fallback) })));
    }
    for (const [constraintName, frames] of Object.entries(animation.ik || {})) {
      add("ik", this.ik.find(item => item.name === constraintName), frames.map(frame => ({ ...frame, mix: pick(frame.mix, 1), softness: pick(frame.softness, 0), bend: frame.bendPositive === false ? -1 : 1, compress: !!frame.compress, stretch: !!frame.stretch })));
    }
    for (const [constraintName, frames] of Object.entries(animation.transform || {})) {
      add("transform", this.transform.find(item => item.name === constraintName), frames.map(frame => ({ ...frame, rotateMix: pick(frame.rotateMix, 1), translateMix: pick(frame.translateMix, 1), scaleMix: pick(frame.scaleMix, 1), shearMix: pick(frame.shearMix, 1) })));
    }
    for (const [constraintName, entries] of Object.entries(animation.path || animation.paths || {})) {
      const constraint = this.path.find(item => item.name === constraintName);
      add("pathPosition", constraint, entries.position?.map(frame => ({ ...frame, value: pick(frame.position, 0) })));
      add("pathSpacing", constraint, entries.spacing?.map(frame => ({ ...frame, value: pick(frame.spacing, 0) })));
      add("pathMix", constraint, entries.mix?.map(frame => ({ ...frame, rotateMix: pick(frame.rotateMix, 1), translateMix: pick(frame.translateMix, 1) })));
    }
    for (const [skinName, slots] of Object.entries(animation.deform || {})) {
      const skin = this.skins.find(item => item.name === skinName);
      for (const [slotName, entries] of Object.entries(slots)) {
        const slot = slotByName.get(slotName);
        for (const [key, frames] of Object.entries(entries)) {
          const attachment = slot && skin?.attachments.get(slot.index + "\0" + key);
          if (!attachment?.vertices) continue;
          const weighted = !!attachment.bones, length = weighted ? attachment.vertices.length / 3 * 2 : attachment.vertices.length;
          add("deform", slot, frames.map(frame => {
            const vertices = new Float32Array(length);
            const offset = pick(frame.offset, 0);
            (frame.vertices || []).forEach((value, index) => { if (offset + index < length) vertices[offset + index] = value; });
            if (!weighted) for (let index = 0; index < length; index++) vertices[index] += attachment.vertices[index];
            return { time: frame.time, curve: frame.curve, c2: frame.c2, c3: frame.c3, c4: frame.c4, vertices };
          }), { attachment });
        }
      }
    }
    if (animation.drawOrder || animation.draworder) {
      const count = this.slots.length;
      add("drawOrder", true, (animation.drawOrder || animation.draworder).map(frame => {
        if (!frame.offsets) return { time: frame.time, order: null };
        const order = new Array(count).fill(-1), unchanged = [];
        let original = 0;
        for (const { slot, offset } of frame.offsets) {
          const index = slotByName.get(slot)?.index;
          if (index === undefined) throw Error("Draw order names a missing slot");
          while (original !== index) unchanged.push(original++);
          order[original + offset] = original++;
        }
        while (original < count) unchanged.push(original++);
        for (let index = count - 1; index >= 0; index--) if (order[index] === -1) order[index] = unchanged.pop();
        return { time: frame.time, order };
      }));
    }
    for (const frame of animation.events || []) duration = Math.max(duration, pick(frame.time, 0));
    return { name, timelines, duration };
  }
}

function regionOffset(attachment) {
  const { region, width, height, scaleX, scaleY } = attachment;
  const regionWidth = region ? region.width : width, regionHeight = region ? region.height : height;
  const originalWidth = region ? region.originalWidth : width, originalHeight = region ? region.originalHeight : height;
  const regionScaleX = width / originalWidth * scaleX, regionScaleY = height / originalHeight * scaleY;
  const localX = -width / 2 * scaleX + (region ? region.offsetX : 0) * regionScaleX;
  const localY = -height / 2 * scaleY + (region ? region.offsetY : 0) * regionScaleY;
  const localX2 = localX + regionWidth * regionScaleX, localY2 = localY + regionHeight * regionScaleY;
  const cos = cosDeg(attachment.rotation), sin = sinDeg(attachment.rotation), x = attachment.x, y = attachment.y;
  const corner = (px, py) => [px * cos - py * sin + x, px * sin + py * cos + y];
  // Bottom left, upper left, upper right, bottom right.
  return Float32Array.from([...corner(localX, localY), ...corner(localX, localY2), ...corner(localX2, localY2), ...corner(localX2, localY)]);
}
// The texture corners of a region attachment, for the vertices of regionOffset. A packer may turn a region by a
// quarter either way, which lays it on its side in the page, or by half.
function regionUVs(region) {
  if (!region) return new Float32Array(8);
  const sideways = region.rotate === 90 || region.rotate === 270;
  const u = region.x / region.pageWidth, v = region.y / region.pageHeight;
  const u2 = (region.x + (sideways ? region.height : region.width)) / region.pageWidth;
  const v2 = (region.y + (sideways ? region.width : region.height)) / region.pageHeight;
  if (region.rotate === 90) return Float32Array.from([u2, v2, u, v2, u, v, u2, v]);
  if (region.rotate === 180) return Float32Array.from([u2, v, u2, v2, u, v2, u, v]);
  if (region.rotate === 270) return Float32Array.from([u, v, u2, v, u2, v2, u, v2]);
  return Float32Array.from([u, v2, u, v, u2, v, u2, v2]);
}

class Bone {
  constructor(data, skeleton, parent) {
    Object.assign(this, { data, skeleton, parent, children: [], active: true, sorted: false });
    this.setToSetupPose();
    this.a = 1; this.b = 0; this.c = 0; this.d = 1; this.worldX = 0; this.worldY = 0;
  }
  setToSetupPose() {
    const data = this.data;
    this.x = data.x; this.y = data.y; this.rotation = data.rotation;
    this.scaleX = data.scaleX; this.scaleY = data.scaleY; this.shearX = data.shearX; this.shearY = data.shearY;
  }
  update() { this.updateWorldTransformWith(this.x, this.y, this.rotation, this.scaleX, this.scaleY, this.shearX, this.shearY); }
  updateWorldTransformWith(x, y, rotation, scaleX, scaleY, shearX, shearY) {
    this.ax = x; this.ay = y; this.arotation = rotation;
    this.ascaleX = scaleX; this.ascaleY = scaleY; this.ashearX = shearX; this.ashearY = shearY; this.appliedValid = true;
    const parent = this.parent;
    if (!parent) {
      const rotationY = f32(rotation + 90) + shearY;
      this.a = cosDeg(rotation + shearX) * scaleX; this.b = cosDeg(rotationY) * scaleY;
      this.c = sinDeg(rotation + shearX) * scaleX; this.d = sinDeg(rotationY) * scaleY;
      this.worldX = x; this.worldY = y;
      return;
    }
    let pa = parent.a, pb = parent.b, pc = parent.c, pd = parent.d;
    this.worldX = f32(dot(pa, pb, x, y) + parent.worldX);
    this.worldY = f32(dot(pc, pd, x, y) + parent.worldY);
    switch (this.data.transform) {
      case "onlyTranslation": {
        const rotationY = f32(rotation + 90) + shearY;
        this.a = cosDeg(rotation + shearX) * scaleX; this.b = cosDeg(rotationY) * scaleY;
        this.c = sinDeg(rotation + shearX) * scaleX; this.d = sinDeg(rotationY) * scaleY;
        return;
      }
      case "noRotationOrReflection": {
        let s = pa * pa + pc * pc, prx;
        if (s > 0.0001) {
          s = Math.abs(pa * pd - pb * pc) / s;
          pb = pc * s; pd = pa * s;
          prx = Math.atan2(pc, pa) / DEG;
        } else {
          pa = 0; pc = 0;
          prx = 90 - Math.atan2(pd, pb) / DEG;
        }
        const rx = rotation + shearX - prx, ry = rotation + shearY - prx + 90;
        const la = cosDeg(rx) * scaleX, lb = cosDeg(ry) * scaleY, lc = sinDeg(rx) * scaleX, ld = sinDeg(ry) * scaleY;
        this.a = pa * la - pb * lc; this.b = pa * lb - pb * ld; this.c = pc * la + pd * lc; this.d = pc * lb + pd * ld;
        return;
      }
      case "noScale":
      case "noScaleOrReflection": {
        const cos = cosDeg(rotation), sin = sinDeg(rotation);
        let za = dot(pa, pb, cos, sin), zc = dot(pc, pd, cos, sin);
        let s = length2D(za, zc);
        if (s > 0.00001) s = f32(1 / s);
        za = f32(za * s); zc = f32(zc * s);
        s = length2D(za, zc);
        if (this.data.transform === "noScale" && pa * pd - pb * pc < 0) s = -s;
        const r = f32(PI / 2 + f32(Math.atan2(zc, za))), zb = f32(f32(Math.cos(r)) * s), zd = f32(f32(Math.sin(r)) * s);
        const la = cosDeg(shearX) * scaleX, lb = cosDeg(90 + shearY) * scaleY, lc = sinDeg(shearX) * scaleX, ld = sinDeg(90 + shearY) * scaleY;
        this.a = dot(za, zb, la, lc); this.b = dot(za, zb, lb, ld); this.c = dot(zc, zd, la, lc); this.d = dot(zc, zd, lb, ld);
        return;
      }
      default: {
        const rotationY = f32(rotation + 90) + shearY;
        const la = f32(cosDeg(rotation + shearX) * scaleX), lb = f32(cosDeg(rotationY) * scaleY), lc = f32(sinDeg(rotation + shearX) * scaleX), ld = f32(sinDeg(rotationY) * scaleY);
        this.a = dot(pa, pb, la, lc); this.b = dot(pa, pb, lb, ld); this.c = dot(pc, pd, la, lc); this.d = dot(pc, pd, lb, ld);
      }
    }
  }
  // The local transform that gives the current world transform.
  updateAppliedTransform() {
    this.appliedValid = true;
    const parent = this.parent;
    if (!parent) {
      Object.assign(this, { ax: this.worldX, ay: this.worldY, arotation: Math.atan2(this.c, this.a) / DEG, ascaleX: Math.hypot(this.a, this.c), ascaleY: Math.hypot(this.b, this.d), ashearX: 0, ashearY: Math.atan2(this.a * this.b + this.c * this.d, this.a * this.d - this.b * this.c) / DEG });
      return;
    }
    const pa = parent.a, pb = parent.b, pc = parent.c, pd = parent.d, pid = 1 / (pa * pd - pb * pc);
    if (!Number.isFinite(pid)) {
      this.ax = this.x; this.ay = this.y; this.arotation = this.rotation;
      this.ascaleX = this.scaleX; this.ascaleY = this.scaleY; this.ashearX = this.shearX; this.ashearY = this.shearY;
      return;
    }
    const dx = this.worldX - parent.worldX, dy = this.worldY - parent.worldY;
    this.ax = dx * pd * pid - dy * pb * pid;
    this.ay = dy * pa * pid - dx * pc * pid;
    const ia = pid * pd, id = pid * pa, ib = pid * pb, ic = pid * pc;
    const ra = ia * this.a - ib * this.c, rb = ia * this.b - ib * this.d, rc = id * this.c - ic * this.a, rd = id * this.d - ic * this.b;
    this.ashearX = 0;
    this.ascaleX = Math.hypot(ra, rc);
    if (this.ascaleX > 0.0001) {
      const det = ra * rd - rb * rc;
      this.ascaleY = det / this.ascaleX;
      this.ashearY = Math.atan2(ra * rb + rc * rd, det) / DEG;
      this.arotation = Math.atan2(rc, ra) / DEG;
    } else {
      this.ascaleX = 0;
      this.ascaleY = Math.hypot(rb, rd);
      this.ashearY = 0;
      this.arotation = 90 - Math.atan2(rd, rb) / DEG;
    }
  }
}

export class Skeleton {
  constructor(data) {
    this.data = data;
    this.bones = [];
    for (const boneData of data.bones) {
      const parent = boneData.parent ? this.bones[boneData.parent.index] : null;
      const bone = new Bone(boneData, this, parent);
      parent?.children.push(bone);
      this.bones.push(bone);
    }
    this.slots = data.slots.map(slotData => ({ data: slotData, bone: this.bones[slotData.bone.index], color: [...slotData.color],
      dark: slotData.dark ? [...slotData.dark] : null, attachment: null, deform: null, deformBuffer: null, positions: null }));
    this.drawOrder = [...this.slots];
    this.constraints = [...data.ik, ...data.transform, ...data.path].map(constraintData => ({
      data: constraintData, bones: constraintData.bones.map(bone => this.bones[bone.index]),
      target: constraintData.kind === "path" ? this.slots[constraintData.target.index] : this.bones[constraintData.target.index]
    }));
    this.constraintOf = new Map(this.constraints.map(constraint => [constraint.data, constraint]));
    this.skin = data.defaultSkin;
    this.setToSetupPose();
    this.updateCache();
  }
  attachment(slotIndex, name) {
    if (name === null || name === undefined) return null;
    const key = slotIndex + "\0" + name;
    return this.skin?.attachments.get(key) || this.data.defaultSkin?.attachments.get(key) || null;
  }
  setAttachment(slot, attachment) {
    if (slot.attachment === attachment) return;
    if (!attachment?.deformAttachment || attachment.deformAttachment !== slot.attachment?.deformAttachment) slot.deform = null;
    slot.attachment = attachment;
  }
  setToSetupPose() {
    for (const bone of this.bones) bone.setToSetupPose();
    for (const constraint of this.constraints) {
      const data = constraint.data;
      Object.assign(constraint, data.kind === "ik" ? { mix: data.mix, softness: data.softness, bend: data.bend, compress: data.compress, stretch: data.stretch }
        : data.kind === "transform" ? { rotateMix: data.rotateMix, translateMix: data.translateMix, scaleMix: data.scaleMix, shearMix: data.shearMix }
          : { position: data.position, spacing: data.spacing, rotateMix: data.rotateMix, translateMix: data.translateMix });
    }
    for (const slot of this.slots) {
      for (let c = 0; c < 4; c++) slot.color[c] = slot.data.color[c];
      if (slot.data.dark) {
        for (let c = 0; c < 3; c++) slot.dark[c] = slot.data.dark[c];
      } else slot.dark = null;
      this.drawOrder[slot.data.index] = slot;
      this.setAttachment(slot, this.attachment(slot.data.index, slot.data.attachment));
      slot.deform = null;
    }
  }
  updateCache() {
    const cache = [], reset = [], skin = this.skin;
    const inSkin = name => skin?.bones.has(name) || skin?.constraints.has(name);
    for (const bone of this.bones) { bone.sorted = bone.data.skinRequired && !inSkin(bone.data.name); bone.active = !bone.sorted; }
    if (skin) for (const bone of this.bones) if (skin.bones.has(bone.data.name)) for (let current = bone; current; current = current.parent) { current.sorted = false; current.active = true; }
    const sortBone = bone => {
      if (bone.sorted) return;
      if (bone.parent) sortBone(bone.parent);
      bone.sorted = true;
      cache.push(bone);
    };
    const sortReset = bones => {
      for (const bone of bones) {
        if (!bone.active) continue;
        if (bone.sorted) sortReset(bone.children);
        bone.sorted = false;
      }
    };
    const sortPathAttachment = (attachment, slotBone) => {
      if (attachment?.type !== "path") return;
      if (!attachment.bones) { sortBone(slotBone); return; }
      for (let index = 0; index < attachment.bones.length;) {
        const count = attachment.bones[index++];
        for (let end = index + count; index < end; index++) sortBone(this.bones[attachment.bones[index]]);
      }
    };
    const constraints = [...this.constraints].sort((a, b) => a.data.order - b.data.order);
    for (const constraint of constraints) {
      const data = constraint.data;
      const targetBone = data.kind === "path" ? constraint.target.bone : constraint.target;
      constraint.active = targetBone.active && (!data.skinRequired || inSkin(data.name));
      if (!constraint.active) continue;
      if (data.kind === "ik") {
        sortBone(constraint.target);
        const parent = constraint.bones[0];
        sortBone(parent);
        if (constraint.bones.length > 1 && !cache.includes(constraint.bones.at(-1))) reset.push(constraint.bones.at(-1));
        cache.push(constraint);
        sortReset(parent.children);
        constraint.bones.at(-1).sorted = true;
        continue;
      }
      if (data.kind === "path") {
        const slot = constraint.target, slotIndex = slot.data.index;
        for (const item of this.data.skins) for (const [key, attachment] of item.attachments) if (key.startsWith(slotIndex + "\0")) sortPathAttachment(attachment, slot.bone);
        sortPathAttachment(slot.attachment, slot.bone);
        for (const bone of constraint.bones) sortBone(bone);
      } else {
        sortBone(constraint.target);
        if (data.local) for (const bone of constraint.bones) { if (bone.parent) sortBone(bone.parent); if (!cache.includes(bone)) reset.push(bone); }
        else for (const bone of constraint.bones) sortBone(bone);
      }
      cache.push(constraint);
      for (const bone of constraint.bones) sortReset(bone.children);
      for (const bone of constraint.bones) bone.sorted = true;
    }
    for (const bone of this.bones) sortBone(bone);
    this.cache = cache;
    this.cacheReset = reset;
  }
  updateWorldTransform() {
    for (const bone of this.cacheReset) Object.assign(bone, { ax: bone.x, ay: bone.y, arotation: bone.rotation, ascaleX: bone.scaleX, ascaleY: bone.scaleY, ashearX: bone.shearX, ashearY: bone.shearY, appliedValid: true });
    for (const item of this.cache) {
      if (item instanceof Bone) item.update();
      else if (item.data.kind === "ik") applyIk(item);
      else if (item.data.kind === "transform") applyTransform(item);
      else applyPath(item, this);
    }
  }
  // The skeleton at `time` of an animation, from its setup pose.
  pose(animation, time) {
    this.setToSetupPose();
    if (animation) for (const timeline of animation.timelines) applyTimeline(this, timeline, f32(time));
    this.updateWorldTransform();
  }
  computeVertices(slot, attachment, start, count, out, offset = 0, stride = 2) {
    const end = offset + (count >> 1) * stride, deform = slot.deform;
    const bones = attachment.bones;
    if (!bones) {
      const vertices = deform || attachment.vertices, bone = slot.bone;
      for (let v = start, w = offset; w < end; v += 2, w += stride) {
        const vx = vertices[v], vy = vertices[v + 1];
        out[w] = vx * bone.a + vy * bone.b + bone.worldX;
        out[w + 1] = vx * bone.c + vy * bone.d + bone.worldY;
      }
      return out;
    }
    let v = 0, skip = 0;
    for (let index = 0; index < start; index += 2) { const n = bones[v]; v += n + 1; skip += n; }
    const vertices = attachment.vertices;
    for (let w = offset, b = skip * 3, f = skip << 1; w < end; w += stride) {
      let wx = 0, wy = 0;
      const n = bones[v++] + v;
      for (; v < n; v++, b += 3, f += 2) {
        const bone = this.bones[bones[v]];
        const vx = vertices[b] + (deform ? deform[f] : 0), vy = vertices[b + 1] + (deform ? deform[f + 1] : 0), weight = vertices[b + 2];
        wx += (vx * bone.a + vy * bone.b + bone.worldX) * weight;
        wy += (vx * bone.c + vy * bone.d + bone.worldY) * weight;
      }
      out[w] = wx; out[w + 1] = wy;
    }
    return out;
  }
  // The world-space corners or vertices an attachment draws with.
  attachmentVertices(slot, reuse = false) {
    const attachment = slot.attachment;
    if (!attachment) return null;
    const size = attachment.type === "region" ? 8 : attachment.worldVerticesLength;
    // The renderer copies each slot into its batch immediately. Other callers
    // can still ask for a snapshot that survives subsequent poses.
    const out = reuse && slot.positions?.length === size ? slot.positions : new Float32Array(size);
    if (reuse) slot.positions = out;
    if (attachment?.type === "region") {
      const bone = slot.bone, offset = attachment.offset;
      for (let index = 0; index < 8; index += 2) {
        out[index] = offset[index] * bone.a + offset[index + 1] * bone.b + bone.worldX;
        out[index + 1] = offset[index] * bone.c + offset[index + 1] * bone.d + bone.worldY;
      }
      return out;
    }
    if (attachment.type === "mesh" || attachment.type === "clipping") return this.computeVertices(slot, attachment, 0, size, out);
    return null;
  }
  bounds() {
    let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
    for (const slot of this.drawOrder) {
      if (!slot.bone.active || (slot.attachment?.type !== "region" && slot.attachment?.type !== "mesh") || !slot.attachment.region) continue;
      const vertices = this.attachmentVertices(slot, true);
      for (let index = 0; index < vertices.length; index += 2) {
        minX = Math.min(minX, vertices[index]); maxX = Math.max(maxX, vertices[index]);
        minY = Math.min(minY, vertices[index + 1]); maxY = Math.max(maxY, vertices[index + 1]);
      }
    }
    return Number.isFinite(minX) ? { x: minX, y: minY, width: maxX - minX, height: maxY - minY } : { x: 0, y: 0, width: 0, height: 0 };
  }
}

function applyTimeline(skeleton, timeline, time) {
  const frames = timeline.frames;
  if (timeline.kind === "attachment") {
    if (time < frames[0].time) return;
    const index = keyBefore(frames, time);
    const slot = skeleton.slots[timeline.target.index];
    skeleton.setAttachment(slot, skeleton.attachment(slot.data.index, frames[index].name));
    return;
  }
  if (timeline.kind === "drawOrder") {
    if (time < frames[0].time) return;
    const index = keyBefore(frames, time);
    const order = frames[index].order;
    for (let i = 0; i < skeleton.slots.length; i++) skeleton.drawOrder[i] = skeleton.slots[order ? order[i] : i];
    return;
  }
  const at = sample(frames, time);
  if (!at) return;
  const { from, to, percent } = at;
  switch (timeline.kind) {
    case "rotate": {
      const bone = skeleton.bones[timeline.target.index];
      // Binary keys are floats. At a half turn subtraction in double
      // precision can choose the opposite direction around the circle.
      bone.rotation = f32(bone.data.rotation + f32(from.angle + f32(wrapDegrees(f32(to.angle - from.angle)) * percent)));
      return;
    }
    case "translate": case "shear": {
      const bone = skeleton.bones[timeline.target.index], field = timeline.kind === "translate" ? ["x", "y"] : ["shearX", "shearY"];
      bone[field[0]] = f32(bone.data[field[0]] + lerp(from.x, to.x, percent));
      bone[field[1]] = f32(bone.data[field[1]] + lerp(from.y, to.y, percent));
      return;
    }
    case "scale": {
      const bone = skeleton.bones[timeline.target.index];
      bone.scaleX = f32(bone.data.scaleX * lerp(from.x, to.x, percent));
      bone.scaleY = f32(bone.data.scaleY * lerp(from.y, to.y, percent));
      return;
    }
    case "color": {
      const slot = skeleton.slots[timeline.target.index];
      for (let i = 0; i < 4; i++) slot.color[i] = lerp(from.color[i], to.color[i], percent);
      return;
    }
    case "twoColor": {
      const slot = skeleton.slots[timeline.target.index];
      slot.dark ||= [0, 0, 0];
      for (let i = 0; i < 4; i++) slot.color[i] = lerp(from.light[i], to.light[i], percent);
      for (let i = 0; i < 3; i++) slot.dark[i] = lerp(from.dark[i], to.dark[i], percent);
      return;
    }
    case "deform": {
      const slot = skeleton.slots[timeline.target.index];
      if (slot.attachment?.deformAttachment !== timeline.attachment) return;
      const a = from.vertices, b = to.vertices;
      if (slot.deformBuffer?.length !== a.length) slot.deformBuffer = new Float32Array(a.length);
      const out = slot.deformBuffer;
      for (let index = 0; index < a.length; index++) out[index] = a[index] + (b[index] - a[index]) * percent;
      slot.deform = out;
      return;
    }
    case "ik": {
      const constraint = skeleton.constraintOf.get(timeline.target);
      Object.assign(constraint, { mix: lerp(from.mix, to.mix, percent), softness: lerp(from.softness, to.softness, percent), bend: from.bend, compress: from.compress, stretch: from.stretch });
      return;
    }
    case "transform": {
      const constraint = skeleton.constraintOf.get(timeline.target);
      for (const key of ["rotateMix", "translateMix", "scaleMix", "shearMix"]) constraint[key] = lerp(from[key], to[key], percent);
      return;
    }
    case "pathPosition": case "pathSpacing": {
      skeleton.constraintOf.get(timeline.target)[timeline.kind === "pathPosition" ? "position" : "spacing"] = lerp(from.value, to.value, percent);
      return;
    }
    case "pathMix": {
      const constraint = skeleton.constraintOf.get(timeline.target);
      constraint.rotateMix = lerp(from.rotateMix, to.rotateMix, percent);
      constraint.translateMix = lerp(from.translateMix, to.translateMix, percent);
    }
  }
}

function applyIk(constraint) {
  const target = constraint.target, bones = constraint.bones;
  // Only the first bone has its own update in the cache. Even at zero
  // mix, ikTwo must update the child from the current animated pose.
  if (bones.length === 1 && constraint.mix === 0) return;
  if (bones.length === 1) ikOne(bones[0], target.worldX, target.worldY, constraint.compress, constraint.stretch, constraint.data.uniform, constraint.mix);
  else ikTwo(bones[0], bones[1], target.worldX, target.worldY, constraint.bend, constraint.stretch, constraint.softness, constraint.mix);
}
function ikOne(bone, targetX, targetY, compress, stretch, uniform, alpha) {
  if (!bone.appliedValid) bone.updateAppliedTransform();
  const parent = bone.parent;
  let pa = parent.a, pb = parent.b, pc = parent.c, pd = parent.d;
  let rotationIK = -bone.ashearX - bone.arotation, tx, ty;
  const mode = bone.data.transform;
  if (mode === "onlyTranslation") {
    tx = targetX - bone.worldX; ty = targetY - bone.worldY;
  } else {
    if (mode === "noRotationOrReflection") {
      const s = Math.abs(pa * pd - pb * pc) / (pa * pa + pc * pc);
      pb = -pc * s; pd = pa * s;
      rotationIK += Math.atan2(pc, pa) / DEG;
    }
    const x = targetX - parent.worldX, y = targetY - parent.worldY, d = pa * pd - pb * pc;
    if (!d) return;
    tx = (x * pd - y * pb) / d - bone.ax;
    ty = (y * pa - x * pc) / d - bone.ay;
  }
  rotationIK += Math.atan2(ty, tx) / DEG;
  if (bone.ascaleX < 0) rotationIK += 180;
  if (rotationIK > 180) rotationIK -= 360; else if (rotationIK < -180) rotationIK += 360;
  let sx = bone.ascaleX, sy = bone.ascaleY;
  if (compress || stretch) {
    if (mode === "noScale" || mode === "noScaleOrReflection") { tx = targetX - bone.worldX; ty = targetY - bone.worldY; }
    const b = bone.data.length * sx, dd = Math.sqrt(tx * tx + ty * ty);
    if (((compress && dd < b) || (stretch && dd > b)) && b > 0.0001) {
      const s = (dd / b - 1) * alpha + 1;
      sx *= s;
      if (uniform) sy *= s;
    }
  }
  bone.updateWorldTransformWith(bone.ax, bone.ay, bone.arotation + rotationIK * alpha, sx, sy, bone.ashearX, bone.ashearY);
}
function ikTwo(parent, child, targetX, targetY, bendDir, stretch, softness, alpha) {
  if (alpha === 0) { child.update(); return; }
  if (!parent.appliedValid) parent.updateAppliedTransform();
  if (!child.appliedValid) child.updateAppliedTransform();
  const px = parent.ax, py = parent.ay;
  let psx = parent.ascaleX, sx = psx, psy = parent.ascaleY, csx = child.ascaleX, os1, os2, s2;
  if (psx < 0) { psx = -psx; os1 = 180; s2 = -1; } else { os1 = 0; s2 = 1; }
  if (psy < 0) { psy = -psy; s2 = -s2; }
  if (csx < 0) { csx = -csx; os2 = 180; } else os2 = 0;
  const cx = child.ax;
  let cy, cwx, cwy, a = parent.a, b = parent.b, c = parent.c, d = parent.d;
  const u = Math.abs(psx - psy) <= 0.0001;
  if (!u) { cy = 0; cwx = a * cx + parent.worldX; cwy = c * cx + parent.worldY; }
  else { cy = child.ay; cwx = a * cx + b * cy + parent.worldX; cwy = c * cx + d * cy + parent.worldY; }
  const pp = parent.parent;
  a = pp.a; b = pp.b; c = pp.c; d = pp.d;
  const id = 1 / (a * d - b * c);
  // An attachment can intentionally collapse its parent to hide the
  // limb. There is no inverse transform on that frame.
  if (!Number.isFinite(id)) { child.update(); return; }
  let x = cwx - pp.worldX, y = cwy - pp.worldY;
  const dx = (x * d - y * b) * id - px, dy = (y * a - x * c) * id - py;
  const l1 = Math.sqrt(dx * dx + dy * dy);
  let l2 = child.data.length * csx, a1, a2;
  if (l1 < 0.0001) {
    ikOne(parent, targetX, targetY, false, stretch, false, alpha);
    child.updateWorldTransformWith(cx, cy, 0, child.ascaleX, child.ascaleY, child.ashearX, child.ashearY);
    return;
  }
  x = targetX - pp.worldX; y = targetY - pp.worldY;
  let tx = (x * d - y * b) * id - px, ty = (y * a - x * c) * id - py;
  let dd = tx * tx + ty * ty;
  if (softness !== 0) {
    softness *= psx * (csx + 1) / 2;
    const td = Math.sqrt(dd), sd = td - l1 - l2 * psx + softness;
    if (sd > 0) {
      let p = Math.min(1, sd / (softness * 2)) - 1;
      p = (sd - softness * (1 - p * p)) / td;
      tx -= p * tx; ty -= p * ty;
      dd = tx * tx + ty * ty;
    }
  }
  outer: if (u) {
    l2 *= psx;
    let cos = (dd - l1 * l1 - l2 * l2) / (2 * l1 * l2);
    if (cos < -1) cos = -1;
    else if (cos > 1) { cos = 1; if (stretch) sx *= (Math.sqrt(dd) / (l1 + l2) - 1) * alpha + 1; }
    a2 = Math.acos(cos) * bendDir;
    a = l1 + l2 * cos; b = l2 * Math.sin(a2);
    a1 = Math.atan2(ty * a - tx * b, tx * a + ty * b);
  } else {
    a = psx * l2; b = psy * l2;
    const aa = a * a, bb = b * b, ta = Math.atan2(ty, tx);
    c = bb * l1 * l1 + aa * dd - aa * bb;
    const c1 = -2 * bb * l1, c2 = bb - aa;
    d = c1 * c1 - 4 * c2 * c;
    if (d >= 0) {
      let q = Math.sqrt(d);
      if (c1 < 0) q = -q;
      q = -(c1 + q) / 2;
      const r0 = q / c2, r1 = c / q, r = Math.abs(r0) < Math.abs(r1) ? r0 : r1;
      if (r * r <= dd) {
        y = Math.sqrt(dd - r * r) * bendDir;
        a1 = ta - Math.atan2(y, r);
        a2 = Math.atan2(y / psy, (r - l1) / psx);
        break outer;
      }
    }
    let minAngle = Math.PI, minX = l1 - a, minDist = minX * minX, minY = 0;
    let maxAngle = 0, maxX = l1 + a, maxDist = maxX * maxX, maxY = 0;
    c = -a * l1 / (aa - bb);
    if (c >= -1 && c <= 1) {
      c = Math.acos(c);
      x = a * Math.cos(c) + l1; y = b * Math.sin(c);
      d = x * x + y * y;
      if (d < minDist) { minAngle = c; minDist = d; minX = x; minY = y; }
      if (d > maxDist) { maxAngle = c; maxDist = d; maxX = x; maxY = y; }
    }
    if (dd <= (minDist + maxDist) / 2) { a1 = ta - Math.atan2(minY * bendDir, minX); a2 = minAngle * bendDir; }
    else { a1 = ta - Math.atan2(maxY * bendDir, maxX); a2 = maxAngle * bendDir; }
  }
  if (!Number.isFinite(a1) || !Number.isFinite(a2)) { child.update(); return; }
  const os = Math.atan2(cy, cx) * s2;
  let rotation = parent.arotation;
  a1 = (a1 - os) / DEG + os1 - rotation;
  if (a1 > 180) a1 -= 360; else if (a1 < -180) a1 += 360;
  parent.updateWorldTransformWith(px, py, rotation + a1 * alpha, sx, parent.ascaleY, 0, 0);
  rotation = child.arotation;
  a2 = ((a2 + os) / DEG - child.ashearX) * s2 + os2 - rotation;
  if (a2 > 180) a2 -= 360; else if (a2 < -180) a2 += 360;
  child.updateWorldTransformWith(cx, cy, rotation + a2 * alpha, child.ascaleX, child.ascaleY, child.ashearX, child.ashearY);
}

function applyTransform(constraint) {
  const data = constraint.data, target = constraint.target;
  const { rotateMix, translateMix, scaleMix, shearMix } = constraint;
  if (data.local) {
    if (!target.appliedValid) target.updateAppliedTransform();
    for (const bone of constraint.bones) {
      if (!bone.appliedValid) bone.updateAppliedTransform();
      let rotation = bone.arotation, x = bone.ax, y = bone.ay, scaleX = bone.ascaleX, scaleY = bone.ascaleY, shearY = bone.ashearY;
      if (data.relative) {
        if (rotateMix !== 0) rotation += (target.arotation + data.offsetRotation) * rotateMix;
        if (translateMix !== 0) { x += (target.ax + data.offsetX) * translateMix; y += (target.ay + data.offsetY) * translateMix; }
        if (scaleMix !== 0) { scaleX *= (target.ascaleX - 1 + data.offsetScaleX) * scaleMix + 1; scaleY *= (target.ascaleY - 1 + data.offsetScaleY) * scaleMix + 1; }
        if (shearMix !== 0) shearY += (target.ashearY + data.offsetShearY) * shearMix;
      } else {
        if (rotateMix !== 0) rotation += wrapDegrees(target.arotation - rotation + data.offsetRotation) * rotateMix;
        if (translateMix !== 0) { x += (target.ax - x + data.offsetX) * translateMix; y += (target.ay - y + data.offsetY) * translateMix; }
        if (scaleMix !== 0) {
          if (scaleX > 0.00001) scaleX = (scaleX + (target.ascaleX - scaleX + data.offsetScaleX) * scaleMix) / scaleX;
          if (scaleY > 0.00001) scaleY = (scaleY + (target.ascaleY - scaleY + data.offsetScaleY) * scaleMix) / scaleY;
        }
        if (shearMix !== 0) shearY += wrapDegrees(target.ashearY - shearY + data.offsetShearY) * shearMix;
      }
      bone.updateWorldTransformWith(x, y, rotation, scaleX, scaleY, bone.ashearX, shearY);
    }
    return;
  }
  const ta = target.a, tb = target.b, tc = target.c, td = target.d;
  const reflect = ta * td - tb * tc > 0 ? DEG : -DEG;
  const offsetRotation = data.offsetRotation * reflect, offsetShearY = data.offsetShearY * reflect;
  for (const bone of constraint.bones) {
    let modified = false;
    if (rotateMix !== 0) {
      const a = bone.a, b = bone.b, c = bone.c, d = bone.d;
      const angle = f32(Math.atan2(tc, ta)) - (data.relative ? 0 : f32(Math.atan2(c, a)));
      const r = f32(wrapRadians(f32(f32(angle) + f32(offsetRotation))) * rotateMix);
      const cos = f32(Math.cos(r)), sin = f32(Math.sin(r));
      bone.a = dot(cos, -sin, a, c); bone.b = dot(cos, -sin, b, d); bone.c = dot(sin, cos, a, c); bone.d = dot(sin, cos, b, d);
      modified = true;
    }
    if (translateMix !== 0) {
      const x = data.offsetX * ta + data.offsetY * tb + target.worldX, y = data.offsetX * tc + data.offsetY * td + target.worldY;
      if (data.relative) { bone.worldX += x * translateMix; bone.worldY += y * translateMix; }
      else { bone.worldX += (x - bone.worldX) * translateMix; bone.worldY += (y - bone.worldY) * translateMix; }
      modified = true;
    }
    if (scaleMix > 0) {
      if (data.relative) {
        let s = (length2D(ta, tc) - 1 + data.offsetScaleX) * scaleMix + 1;
        bone.a = f32(bone.a * s); bone.c = f32(bone.c * s);
        s = (length2D(tb, td) - 1 + data.offsetScaleY) * scaleMix + 1;
        bone.b = f32(bone.b * s); bone.d = f32(bone.d * s);
      } else {
        let s = length2D(bone.a, bone.c);
        if (s !== 0) s = f32(f32(s + f32((length2D(ta, tc) - s + data.offsetScaleX) * scaleMix)) / s);
        bone.a = f32(bone.a * s); bone.c = f32(bone.c * s);
        s = length2D(bone.b, bone.d);
        if (s !== 0) s = f32(f32(s + f32((length2D(tb, td) - s + data.offsetScaleY) * scaleMix)) / s);
        bone.b = f32(bone.b * s); bone.d = f32(bone.d * s);
      }
      modified = true;
    }
    if (shearMix > 0) {
      const b = bone.b, d = bone.d, by = f32(Math.atan2(d, b));
      let r;
      if (data.relative) r = by + (wrapRadians(Math.atan2(td, tb) - Math.atan2(tc, ta)) - Math.PI / 2 + offsetShearY) * shearMix;
      else {
        const targetShear = f32(f32(Math.atan2(td, tb)) - f32(Math.atan2(tc, ta)));
        const ownShear = f32(by - f32(Math.atan2(bone.c, bone.a)));
        r = by + (wrapRadians(f32(targetShear - ownShear)) + offsetShearY) * shearMix;
      }
      const s = Math.hypot(b, d);
      bone.b = f32(f32(Math.cos(f32(r))) * s); bone.d = f32(f32(Math.sin(f32(r))) * s);
      modified = true;
    }
    if (modified) bone.appliedValid = false;
  }
}

function applyPath(constraint, skeleton) {
  const attachment = constraint.target.attachment;
  if (attachment?.type !== "path") return;
  const { rotateMix, translateMix } = constraint, translate = translateMix > 0, rotate = rotateMix > 0;
  if (!translate && !rotate) return;
  const data = constraint.data, bones = constraint.bones, boneCount = bones.length;
  const percentSpacing = data.spacingMode === "percent", tangents = data.rotateMode === "tangent", scale = data.rotateMode === "chainScale";
  const spacesCount = tangents ? boneCount : boneCount + 1, spaces = new Float64Array(spacesCount), lengths = scale ? new Float32Array(boneCount) : null;
  const spacing = constraint.spacing;
  if (scale || !percentSpacing) {
    const lengthSpacing = data.spacingMode === "length";
    for (let index = 0; index < spacesCount - 1;) {
      const bone = bones[index], setupLength = bone.data.length;
      if (setupLength < 0.00001) { if (scale) lengths[index] = 0; spaces[++index] = 0; continue; }
      const length = Math.hypot(setupLength * bone.a, setupLength * bone.c);
      if (scale) lengths[index] = length;
      spaces[++index] = percentSpacing ? spacing : (lengthSpacing ? setupLength + spacing : spacing) * length / setupLength;
    }
  } else spaces.fill(spacing, 1);
  const positions = pathPositions(constraint, skeleton, attachment, spacesCount, spaces, tangents, data.positionMode === "percent", percentSpacing);
  let boneX = positions[0], boneY = positions[1], offsetRotation = data.offsetRotation, tip;
  if (offsetRotation === 0) tip = data.rotateMode === "chain";
  else {
    tip = false;
    const bone = constraint.target.bone;
    offsetRotation *= bone.a * bone.d - bone.b * bone.c > 0 ? DEG : -DEG;
  }
  for (let index = 0, p = 3; index < boneCount; index++, p += 3) {
    const bone = bones[index];
    bone.worldX += (boneX - bone.worldX) * translateMix;
    bone.worldY += (boneY - bone.worldY) * translateMix;
    const x = positions[p], y = positions[p + 1], dx = x - boneX, dy = y - boneY;
    if (scale && lengths[index] >= 0.00001) {
      const s = (Math.sqrt(dx * dx + dy * dy) / lengths[index] - 1) * rotateMix + 1;
      bone.a *= s; bone.c *= s;
    }
    boneX = x; boneY = y;
    if (rotate) {
      const a = bone.a, b = bone.b, c = bone.c, d = bone.d;
      let r = tangents ? positions[p - 1] : spaces[index + 1] < 0.00001 ? positions[p + 2] : Math.atan2(dy, dx);
      r -= Math.atan2(c, a);
      if (tip) {
        const cos = Math.cos(r), sin = Math.sin(r), length = bone.data.length;
        boneX += (length * (cos * a - sin * c) - dx) * rotateMix;
        boneY += (length * (sin * a + cos * c) - dy) * rotateMix;
      } else r += offsetRotation;
      r = wrapRadians(r) * rotateMix;
      const cos = Math.cos(r), sin = Math.sin(r);
      bone.a = cos * a - sin * c; bone.b = cos * b - sin * d; bone.c = sin * a + cos * c; bone.d = sin * b + cos * d;
    }
    bone.appliedValid = false;
  }
}
function curvePosition(p, x1, y1, cx1, cy1, cx2, cy2, x2, y2, out, o, tangents) {
  // Negative spacing folds the chain back onto itself. A point before
  // this curve must use its start tangent, never extrapolate the cubic.
  if (p < 0.00001 || Number.isNaN(p)) { out[o] = x1; out[o + 1] = y1; out[o + 2] = Math.atan2(cy1 - y1, cx1 - x1); return; }
  const tt = p * p, ttt = tt * p, u = 1 - p, uu = u * u, uuu = uu * u, ut = u * p, ut3 = ut * 3, uut3 = u * ut3, utt3 = ut3 * p;
  const x = x1 * uuu + cx1 * uut3 + cx2 * utt3 + x2 * ttt, y = y1 * uuu + cy1 * uut3 + cy2 * utt3 + y2 * ttt;
  out[o] = x; out[o + 1] = y;
  if (tangents) out[o + 2] = p < 0.001 ? Math.atan2(cy1 - y1, cx1 - x1) : Math.atan2(y - (y1 * uu + cy1 * ut * 2 + cy2 * tt), x - (x1 * uu + cx1 * ut * 2 + cx2 * tt));
}
function beforePosition(p, temp, i, out, o) {
  const x1 = temp[i], y1 = temp[i + 1], r = Math.atan2(temp[i + 3] - y1, temp[i + 2] - x1);
  out[o] = x1 + p * Math.cos(r); out[o + 1] = y1 + p * Math.sin(r); out[o + 2] = r;
}
function afterPosition(p, temp, i, out, o) {
  const x1 = temp[i + 2], y1 = temp[i + 3], r = Math.atan2(y1 - temp[i + 1], x1 - temp[i]);
  out[o] = x1 + p * Math.cos(r); out[o + 1] = y1 + p * Math.sin(r); out[o + 2] = r;
}
function pathPositions(constraint, skeleton, path, spacesCount, spaces, tangents, percentPosition, percentSpacing) {
  const target = constraint.target, out = new Float32Array(spacesCount * 3 + 2), closed = path.closed;
  let position = constraint.position, verticesLength = path.worldVerticesLength, curveCount = verticesLength / 6, prevCurve = -1;
  const world = (start, count, array, offset) => skeleton.computeVertices(target, path, start, count, array, offset, 2);
  if (!path.constantSpeed) {
    const lengths = path.lengths;
    curveCount -= closed ? 1 : 2;
    const pathLength = lengths[curveCount];
    if (percentPosition) position *= pathLength;
    if (percentSpacing) for (let index = 1; index < spacesCount; index++) spaces[index] *= pathLength;
    const temp = new Float32Array(8);
    for (let index = 0, o = 0, curve = 0; index < spacesCount; index++, o += 3) {
      const space = spaces[index];
      position += space;
      let p = position;
      if (closed) { p %= pathLength; if (p < 0) p += pathLength; curve = 0; }
      else if (p < 0) { if (prevCurve !== -2) { prevCurve = -2; world(2, 4, temp, 0); } beforePosition(p, temp, 0, out, o); continue; }
      else if (p > pathLength) { if (prevCurve !== -3) { prevCurve = -3; world(verticesLength - 6, 4, temp, 0); } afterPosition(p - pathLength, temp, 0, out, o); continue; }
      for (;; curve++) {
        const length = lengths[curve];
        if (p > length) continue;
        if (curve === 0) p /= length;
        else { const prev = lengths[curve - 1]; p = (p - prev) / (length - prev); }
        break;
      }
      if (curve !== prevCurve) {
        prevCurve = curve;
        if (closed && curve === curveCount) { world(verticesLength - 4, 4, temp, 0); world(0, 4, temp, 4); }
        else world(curve * 6 + 2, 8, temp, 0);
      }
      curvePosition(p, temp[0], temp[1], temp[2], temp[3], temp[4], temp[5], temp[6], temp[7], out, o, tangents || (index > 0 && space < 0.00001));
    }
    return out;
  }
  let points;
  if (closed) {
    verticesLength += 2;
    points = new Float32Array(verticesLength);
    world(2, verticesLength - 4, points, 0);
    world(0, 2, points, verticesLength - 4);
    points[verticesLength - 2] = points[0];
    points[verticesLength - 1] = points[1];
  } else {
    curveCount--;
    verticesLength -= 4;
    points = new Float32Array(verticesLength);
    world(2, verticesLength, points, 0);
  }
  // Keep the distance tables at the same precision as their running totals.
  // Rounding the last entry down lets a 100% sample run past the table,
  // producing NaN and snapping the constrained bone back to the path start.
  const curves = new Float64Array(curveCount);
  let pathLength = 0, x1 = points[0], y1 = points[1], cx1 = 0, cy1 = 0, cx2 = 0, cy2 = 0, x2 = 0, y2 = 0;
  for (let index = 0, w = 2; index < curveCount; index++, w += 6) {
    cx1 = points[w]; cy1 = points[w + 1]; cx2 = points[w + 2]; cy2 = points[w + 3]; x2 = points[w + 4]; y2 = points[w + 5];
    const tmpx = (x1 - cx1 * 2 + cx2) * 0.1875, tmpy = (y1 - cy1 * 2 + cy2) * 0.1875;
    const dddfx = ((cx1 - cx2) * 3 - x1 + x2) * 0.09375, dddfy = ((cy1 - cy2) * 3 - y1 + y2) * 0.09375;
    let ddfx = tmpx * 2 + dddfx, ddfy = tmpy * 2 + dddfy;
    let dfx = (cx1 - x1) * 0.75 + tmpx + dddfx * 0.16666667, dfy = (cy1 - y1) * 0.75 + tmpy + dddfy * 0.16666667;
    pathLength += Math.sqrt(dfx * dfx + dfy * dfy);
    dfx += ddfx; dfy += ddfy; ddfx += dddfx; ddfy += dddfy;
    pathLength += Math.sqrt(dfx * dfx + dfy * dfy);
    dfx += ddfx; dfy += ddfy;
    pathLength += Math.sqrt(dfx * dfx + dfy * dfy);
    dfx += ddfx + dddfx; dfy += ddfy + dddfy;
    pathLength += Math.sqrt(dfx * dfx + dfy * dfy);
    curves[index] = pathLength;
    x1 = x2; y1 = y2;
  }
  if (percentPosition) position *= pathLength;
  else position *= pathLength / path.lengths[curveCount - 1];
  if (percentSpacing) for (let index = 1; index < spacesCount; index++) spaces[index] *= pathLength;
  const segments = new Float64Array(10);
  let curveLength = 0;
  for (let index = 0, o = 0, curve = 0, segment = 0; index < spacesCount; index++, o += 3) {
    const space = spaces[index];
    position += space;
    let p = position;
    if (closed) { p %= pathLength; if (p < 0) p += pathLength; curve = 0; }
    else if (p < 0) { beforePosition(p, points, 0, out, o); continue; }
    else if (p > pathLength) { afterPosition(p - pathLength, points, verticesLength - 4, out, o); continue; }
    for (;; curve++) {
      const length = curves[curve];
      if (p > length) continue;
      if (curve === 0) p /= length;
      else { const prev = curves[curve - 1]; p = (p - prev) / (length - prev); }
      break;
    }
    if (curve !== prevCurve) {
      prevCurve = curve;
      const w = curve * 6;
      x1 = points[w]; y1 = points[w + 1]; cx1 = points[w + 2]; cy1 = points[w + 3]; cx2 = points[w + 4]; cy2 = points[w + 5]; x2 = points[w + 6]; y2 = points[w + 7];
      const tmpx = (x1 - cx1 * 2 + cx2) * 0.03, tmpy = (y1 - cy1 * 2 + cy2) * 0.03;
      const dddfx = ((cx1 - cx2) * 3 - x1 + x2) * 0.006, dddfy = ((cy1 - cy2) * 3 - y1 + y2) * 0.006;
      let ddfx = tmpx * 2 + dddfx, ddfy = tmpy * 2 + dddfy;
      let dfx = (cx1 - x1) * 0.3 + tmpx + dddfx * 0.16666667, dfy = (cy1 - y1) * 0.3 + tmpy + dddfy * 0.16666667;
      curveLength = Math.sqrt(dfx * dfx + dfy * dfy);
      segments[0] = curveLength;
      for (let step = 1; step < 8; step++) {
        dfx += ddfx; dfy += ddfy; ddfx += dddfx; ddfy += dddfy;
        curveLength += Math.sqrt(dfx * dfx + dfy * dfy);
        segments[step] = curveLength;
      }
      dfx += ddfx; dfy += ddfy;
      curveLength += Math.sqrt(dfx * dfx + dfy * dfy);
      segments[8] = curveLength;
      dfx += ddfx + dddfx; dfy += ddfy + dddfy;
      curveLength += Math.sqrt(dfx * dfx + dfy * dfy);
      segments[9] = curveLength;
      segment = 0;
    }
    p *= curveLength;
    for (;; segment++) {
      const length = segments[segment];
      if (p > length) continue;
      if (segment === 0) p /= length;
      else { const prev = segments[segment - 1]; p = segment + (p - prev) / (length - prev); }
      break;
    }
    curvePosition(p * 0.1, x1, y1, cx1, cy1, cx2, cy2, x2, y2, out, o, tangents || (index > 0 && space < 0.00001));
  }
  return out;
}

// Pages and regions as the tools describe an atlas, with each region's page size.
export function createAtlas(description) {
  const regions = new Map();
  for (const region of description.regions) {
    const page = description.pages[region.page];
    if (!page) continue;
    regions.set(region.name, { ...region, pageWidth: page.width || page.imageWidth, pageHeight: page.height || page.imageHeight });
  }
  return { pages: description.pages, regions };
}
