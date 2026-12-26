//! A skeleton at one moment: timelines, the world transform of its bones, and world vertices.

use std::sync::Arc;

use super::{
    constraints,
    data::{
        ConstraintField, ConstraintKind, Inherit, Keys, Mix, PI, Pose, Shape, SkeletonData, Timeline, cos_degrees,
        sin_degrees, single,
    },
};

/// Turns an angle into the half turn around zero, the way Spine rounds it.
pub(super) fn wrap_degrees(value: f64) -> f64 {
    value - (16384. - (16384.499999999996 - value / 360.).trunc()) * 360.
}

/// `a·x + b·y` in single precision.
pub(super) fn dot(a: f64, b: f64, x: f64, y: f64) -> f64 {
    single(single(a * x) + single(b * y))
}

pub(super) fn length(x: f64, y: f64) -> f64 {
    single(dot(x, y, x, y).sqrt())
}

/// Interpolates in single precision.
fn between(from: f64, to: f64, percent: f64) -> f64 {
    single(from + single(single(to - from) * single(percent)))
}

/// A bone's place in the world: `x' = a·x + b·y + world_x`, `y' = c·x + d·y + world_y`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Matrix {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub x: f64,
    pub y: f64,
}

impl Matrix {
    pub fn determinant(&self) -> f64 {
        self.a * self.d - self.b * self.c
    }
}

pub(super) struct Bone {
    pub parent: Option<usize>,
    children: Vec<usize>,
    pub pose: Pose,
    /// The local pose that gives the current matrix, once constraints moved the bone.
    pub applied: Pose,
    pub applied_valid: bool,
    pub world: Matrix,
    active: bool,
    sorted: bool,
}

struct Slot {
    color: [f64; 4],
    dark: Option<[f64; 3]>,
    attachment: Option<usize>,
    /// The buffer holds the points of the attachment.
    deformed: bool,
    deform: Vec<f32>,
}

pub(super) struct Constraint {
    pub mix: Mix,
    active: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Bone(usize),
    Constraint(usize),
}

pub struct Skeleton {
    pub(super) data: Arc<SkeletonData>,
    pub(super) bones: Vec<Bone>,
    slots: Vec<Slot>,
    /// Slots from back to front.
    draw_order: Vec<usize>,
    constraints: Vec<Constraint>,
    /// What to compute, each after what it depends on.
    steps: Vec<Step>,
    /// Bones a constraint moves before their own step.
    reset: Vec<usize>,
    scratch: constraints::Scratch,
}

/// A slot that is drawn now.
#[derive(Clone, Copy)]
pub(super) struct Shown {
    pub slot: usize,
    /// Nothing for a slot that shows nothing now.
    pub attachment: Option<usize>,
    pub color: [f64; 4],
    pub dark: Option<[f64; 3]>,
}

impl Skeleton {
    pub fn new(data: Arc<SkeletonData>) -> Self {
        let mut bones: Vec<Bone> = data
            .bones
            .iter()
            .map(|bone| Bone {
                parent: bone.parent,
                children: Vec::new(),
                pose: bone.pose,
                applied: bone.pose,
                applied_valid: false,
                world: Matrix { a: 1., b: 0., c: 0., d: 1., x: 0., y: 0. },
                active: true,
                sorted: false,
            })
            .collect();
        for (at, bone) in data.bones.iter().enumerate() {
            if let Some(parent) = bone.parent {
                bones[parent].children.push(at);
            }
        }
        let slots = data.slots.iter().map(|slot| Slot {
            color: slot.color,
            dark: slot.dark,
            attachment: slot.attachment,
            deformed: false,
            deform: Vec::new(),
        });
        let constraints = data.constraints.iter().map(|constraint| Constraint { mix: constraint.setup, active: false });
        let mut skeleton = Self {
            bones,
            slots: slots.collect(),
            draw_order: (0..data.slots.len()).collect(),
            constraints: constraints.collect(),
            steps: Vec::new(),
            reset: Vec::new(),
            scratch: constraints::Scratch::default(),
            data,
        };
        skeleton.plan();
        skeleton
    }

    /// Orders bones and constraints so that each is computed after what it depends on.
    fn plan(&mut self) {
        let data = self.data.clone();
        let skin = data.default_skin.map(|at| &data.skins[at]);
        let in_skin = |name: &String| skin.is_some_and(|skin| skin.bones.contains(name) || skin.constraints.contains(name));
        for (bone, own) in self.bones.iter_mut().zip(&data.bones) {
            bone.sorted = own.skin_required && !in_skin(&own.name);
            bone.active = !bone.sorted;
        }
        if let Some(skin) = skin {
            for (at, own) in data.bones.iter().enumerate() {
                let mut next = skin.bones.contains(&own.name).then_some(at);
                while let Some(bone) = next {
                    self.bones[bone].sorted = false;
                    self.bones[bone].active = true;
                    next = self.bones[bone].parent;
                }
            }
        }
        let mut order: Vec<usize> = (0..data.constraints.len()).collect();
        order.sort_by(|left, right| data.constraints[*left].order.total_cmp(&data.constraints[*right].order));
        for at in order {
            let constraint = &data.constraints[at];
            let is_path = matches!(constraint.kind, ConstraintKind::Path(_));
            let target = if is_path { data.slots[constraint.target].bone } else { constraint.target };
            let active = self.bones[target].active && (!constraint.skin_required || in_skin(&constraint.name));
            self.constraints[at].active = active;
            let (Some(&first), Some(&last), true) = (constraint.bones.first(), constraint.bones.last(), active) else {
                continue;
            };
            match &constraint.kind {
                ConstraintKind::Ik { .. } => {
                    self.sort_bone(target);
                    self.sort_bone(first);
                    if constraint.bones.len() > 1 && !self.steps.contains(&Step::Bone(last)) {
                        self.reset.push(last);
                    }
                    self.steps.push(Step::Constraint(at));
                    self.sort_reset(first);
                    self.bones[last].sorted = true;
                    continue;
                }
                ConstraintKind::Path(_) => {
                    for skin in &data.skins {
                        for ((slot, _), attachment) in &skin.attachments {
                            if *slot == constraint.target {
                                self.sort_path(*attachment, target);
                            }
                        }
                    }
                    if let Some(attachment) = self.slots[constraint.target].attachment {
                        self.sort_path(attachment, target);
                    }
                    for bone in &constraint.bones {
                        self.sort_bone(*bone);
                    }
                }
                ConstraintKind::Transform(transform) => {
                    self.sort_bone(target);
                    for bone in &constraint.bones {
                        if !transform.local {
                            self.sort_bone(*bone);
                            continue;
                        }
                        if let Some(parent) = self.bones[*bone].parent {
                            self.sort_bone(parent);
                        }
                        if !self.steps.contains(&Step::Bone(*bone)) {
                            self.reset.push(*bone);
                        }
                    }
                }
            }
            self.steps.push(Step::Constraint(at));
            for bone in &constraint.bones {
                self.sort_reset(*bone);
            }
            for bone in &constraint.bones {
                self.bones[*bone].sorted = true;
            }
        }
        for bone in 0..self.bones.len() {
            self.sort_bone(bone);
        }
    }

    fn sort_bone(&mut self, bone: usize) {
        if self.bones[bone].sorted {
            return;
        }
        if let Some(parent) = self.bones[bone].parent {
            self.sort_bone(parent);
        }
        self.bones[bone].sorted = true;
        self.steps.push(Step::Bone(bone));
    }

    /// Lets the bones below `bone` be computed again after it was moved.
    fn sort_reset(&mut self, bone: usize) {
        for at in 0..self.bones[bone].children.len() {
            let child = self.bones[bone].children[at];
            if !self.bones[child].active {
                continue;
            }
            if self.bones[child].sorted {
                self.sort_reset(child);
            }
            self.bones[child].sorted = false;
        }
    }

    fn sort_path(&mut self, attachment: usize, slot_bone: usize) {
        let data = self.data.clone();
        let attachment = &data.attachments[attachment];
        if attachment.shape != Shape::Path {
            return;
        }
        let Some(bones) = &attachment.vertices.bones else { return self.sort_bone(slot_bone) };
        let mut rest = &bones[..];
        while let [count, tail @ ..] = rest {
            let (own, next) = tail.split_at(*count as usize);
            for bone in own {
                self.sort_bone(*bone as usize);
            }
            rest = next;
        }
    }

    fn reset_pose(&mut self) {
        let data = &self.data;
        for (bone, own) in self.bones.iter_mut().zip(&data.bones) {
            bone.pose = own.pose;
        }
        for (constraint, own) in self.constraints.iter_mut().zip(&data.constraints) {
            constraint.mix = own.setup;
        }
        for (slot, own) in self.slots.iter_mut().zip(&data.slots) {
            slot.color = own.color;
            slot.dark = own.dark;
            slot.attachment = own.attachment;
            slot.deformed = false;
        }
        for (at, slot) in self.draw_order.iter_mut().enumerate() {
            *slot = at;
        }
    }

    /// The skeleton at `time` of an animation, or as it was built without one.
    pub fn pose(&mut self, animation: Option<usize>, time: f64) {
        self.reset_pose();
        let data = self.data.clone();
        if let Some(animation) = animation {
            let time = single(time);
            for timeline in &data.animations[animation].timelines {
                self.apply(&data, timeline, time);
            }
        }
        for at in 0..self.reset.len() {
            let bone = &mut self.bones[self.reset[at]];
            bone.applied = bone.pose;
            bone.applied_valid = true;
        }
        for at in 0..self.steps.len() {
            match self.steps[at] {
                Step::Bone(bone) => self.update_bone(bone, self.bones[bone].pose),
                Step::Constraint(at) => {
                    let mix = self.constraints[at].mix;
                    let mut scratch = std::mem::take(&mut self.scratch);
                    constraints::apply(self, &data.constraints[at], &mix, &mut scratch);
                    self.scratch = scratch;
                }
            }
        }
    }

    fn apply(&mut self, data: &SkeletonData, timeline: &Timeline, time: f64) {
        match &timeline.keys {
            Keys::Attachment { slot, names } => {
                if let Some(key) = timeline.key_before(time) {
                    self.set_attachment(data, *slot, names[key]);
                }
                return;
            }
            Keys::Order(orders) => {
                if let Some(key) = timeline.key_before(time) {
                    for (at, slot) in self.draw_order.iter_mut().enumerate() {
                        *slot = orders[key].as_ref().map_or(at, |order| order[at]);
                    }
                }
                return;
            }
            _ => {}
        }
        let Some(sample) = timeline.sample(time) else { return };
        let (from, to, percent) = (sample.from, sample.to, sample.percent);
        let mixed = |a: &[f64; 2], b: &[f64; 2], axis: usize| between(a[axis], b[axis], percent);
        match &timeline.keys {
            Keys::Attachment { .. } | Keys::Order(_) => {}
            Keys::Rotate { bone, angles } => {
                // Keys are single precision. At a half turn a subtraction in double precision can
                // choose the other direction around the circle.
                let turn = single(wrap_degrees(single(angles[to] - angles[from])) * percent);
                self.bones[*bone].pose.rotation = single(data.bones[*bone].pose.rotation + single(angles[from] + turn));
            }
            Keys::Translate { bone, values } => {
                let (setup, pose) = (&data.bones[*bone].pose, &mut self.bones[*bone].pose);
                pose.x = single(setup.x + mixed(&values[from], &values[to], 0));
                pose.y = single(setup.y + mixed(&values[from], &values[to], 1));
            }
            Keys::Shear { bone, values } => {
                let (setup, pose) = (&data.bones[*bone].pose, &mut self.bones[*bone].pose);
                pose.shear_x = single(setup.shear_x + mixed(&values[from], &values[to], 0));
                pose.shear_y = single(setup.shear_y + mixed(&values[from], &values[to], 1));
            }
            Keys::Scale { bone, values } => {
                let (setup, pose) = (&data.bones[*bone].pose, &mut self.bones[*bone].pose);
                pose.scale_x = single(setup.scale_x * mixed(&values[from], &values[to], 0));
                pose.scale_y = single(setup.scale_y * mixed(&values[from], &values[to], 1));
            }
            Keys::Color { slot, colors } => {
                self.slots[*slot].color = std::array::from_fn(|at| between(colors[from][at], colors[to][at], percent));
            }
            Keys::TwoColor { slot, colors } => {
                let ((light, dark), (next_light, next_dark)) = (&colors[from], &colors[to]);
                let slot = &mut self.slots[*slot];
                slot.color = std::array::from_fn(|at| between(light[at], next_light[at], percent));
                slot.dark = Some(std::array::from_fn(|at| between(dark[at], next_dark[at], percent)));
            }
            Keys::Deform { slot, attachment, length, vertices } => {
                let slot = &mut self.slots[*slot];
                if slot.attachment.and_then(|own| data.attachments[own].deform_of) != Some(*attachment) {
                    return;
                }
                let (a, b) = (&vertices[from * length..][..*length], &vertices[to * length..][..*length]);
                slot.deform.clear();
                slot.deform.extend(a.iter().zip(b).map(|(a, b)| {
                    let (a, b) = (f64::from(*a), f64::from(*b));
                    (a + (b - a) * percent) as f32
                }));
                slot.deformed = true;
            }
            Keys::Constraint { constraint, field, values } => {
                let (a, b) = (&values[from], &values[to]);
                let mix = &mut self.constraints[*constraint].mix;
                match field {
                    ConstraintField::Ik => {
                        *mix = Mix {
                            mix: between(a.mix, b.mix, percent),
                            softness: between(a.softness, b.softness, percent),
                            ..*a
                        };
                    }
                    ConstraintField::PathPosition => mix.position = between(a.position, b.position, percent),
                    ConstraintField::PathSpacing => mix.spacing = between(a.spacing, b.spacing, percent),
                    ConstraintField::PathMix => {
                        mix.rotate = between(a.rotate, b.rotate, percent);
                        mix.translate = between(a.translate, b.translate, percent);
                    }
                    ConstraintField::Transform => {
                        mix.rotate = between(a.rotate, b.rotate, percent);
                        mix.translate = between(a.translate, b.translate, percent);
                        mix.scale = between(a.scale, b.scale, percent);
                        mix.shear = between(a.shear, b.shear, percent);
                    }
                }
            }
        }
    }

    /// Deformed points stay when the new attachment shares them.
    fn set_attachment(&mut self, data: &SkeletonData, slot: usize, attachment: Option<usize>) {
        let slot = &mut self.slots[slot];
        if slot.attachment == attachment {
            return;
        }
        let source = |attachment: Option<usize>| attachment.and_then(|at| data.attachments[at].deform_of);
        if source(attachment).is_none() || source(attachment) != source(slot.attachment) {
            slot.deformed = false;
        }
        slot.attachment = attachment;
    }

    /// Places a bone in the world by a local pose.
    pub(super) fn update_bone(&mut self, bone: usize, pose: Pose) {
        let inherit = self.data.bones[bone].inherit;
        let parent = self.bones[bone].parent.map(|parent| self.bones[parent].world);
        let bone = &mut self.bones[bone];
        bone.applied = pose;
        bone.applied_valid = true;
        let Pose { x, y, rotation, scale_x, scale_y, shear_x, shear_y } = pose;
        let own = || {
            // Unturned bones still use Spine's single-precision angle for the second axis.
            let (rx, ry) = (rotation + shear_x, single(rotation + 90.) + shear_y);
            let (a, c) = if rx == 0. { (scale_x, rx * scale_x) }
                else { (cos_degrees(rx) * scale_x, sin_degrees(rx) * scale_x) };
            let (b, d) = if ry == 90. { (cos_degrees(90.) * scale_y, sin_degrees(90.) * scale_y) }
                else { (cos_degrees(ry) * scale_y, sin_degrees(ry) * scale_y) };
            Matrix { a, b, c, d, x, y }
        };
        let Some(parent) = parent else {
            bone.world = own();
            return;
        };
        let world_x = single(dot(parent.a, parent.b, x, y) + parent.x);
        let world_y = single(dot(parent.c, parent.d, x, y) + parent.y);
        let Matrix { a: mut pa, b: mut pb, c: mut pc, d: mut pd, .. } = parent;
        bone.world = match inherit {
            Inherit::OnlyTranslation => Matrix { x: world_x, y: world_y, ..own() },
            Inherit::NoRotationOrReflection => {
                let mut s = pa * pa + pc * pc;
                let turned = if s > 0.0001 {
                    s = parent.determinant().abs() / s;
                    pb = pc * s;
                    pd = pa * s;
                    pc.atan2(pa) / super::data::DEGREE
                } else {
                    pa = 0.;
                    pc = 0.;
                    90. - pd.atan2(pb) / super::data::DEGREE
                };
                let (rx, ry) = (rotation + shear_x - turned, rotation + shear_y - turned + 90.);
                let (la, lb) = (cos_degrees(rx) * scale_x, cos_degrees(ry) * scale_y);
                let (lc, ld) = (sin_degrees(rx) * scale_x, sin_degrees(ry) * scale_y);
                Matrix {
                    a: pa * la - pb * lc,
                    b: pa * lb - pb * ld,
                    c: pc * la + pd * lc,
                    d: pc * lb + pd * ld,
                    x: world_x,
                    y: world_y,
                }
            }
            Inherit::NoScale | Inherit::NoScaleOrReflection => {
                let (cos, sin) = (cos_degrees(rotation), sin_degrees(rotation));
                let (mut za, mut zc) = (dot(pa, pb, cos, sin), dot(pc, pd, cos, sin));
                let mut s = length(za, zc);
                if s > 0.00001 {
                    s = single(1. / s);
                }
                za = single(za * s);
                zc = single(zc * s);
                s = length(za, zc);
                if inherit == Inherit::NoScale && parent.determinant() < 0. {
                    s = -s;
                }
                let r = single(PI / 2. + single(zc.atan2(za)));
                let (zb, zd) = (single(single(r.cos()) * s), single(single(r.sin()) * s));
                let (la, lb) = (cos_degrees(shear_x) * scale_x, cos_degrees(90. + shear_y) * scale_y);
                let (lc, ld) = (sin_degrees(shear_x) * scale_x, sin_degrees(90. + shear_y) * scale_y);
                Matrix {
                    a: dot(za, zb, la, lc),
                    b: dot(za, zb, lb, ld),
                    c: dot(zc, zd, la, lc),
                    d: dot(zc, zd, lb, ld),
                    x: world_x,
                    y: world_y,
                }
            }
            Inherit::Normal => {
                let own = own();
                let (la, lb, lc, ld) = (single(own.a), single(own.b), single(own.c), single(own.d));
                Matrix {
                    a: dot(pa, pb, la, lc),
                    b: dot(pa, pb, lb, ld),
                    c: dot(pc, pd, la, lc),
                    d: dot(pc, pd, lb, ld),
                    x: world_x,
                    y: world_y,
                }
            }
        };
    }

    /// Finds the local pose that gives the bone's current place, when a constraint moved it.
    pub(super) fn ensure_applied(&mut self, bone: usize) {
        use super::data::DEGREE;
        if self.bones[bone].applied_valid {
            return;
        }
        let parent = self.bones[bone].parent.map(|parent| self.bones[parent].world);
        let bone = &mut self.bones[bone];
        bone.applied_valid = true;
        let own = bone.world;
        let Some(parent) = parent else {
            bone.applied = Pose {
                x: own.x,
                y: own.y,
                rotation: own.c.atan2(own.a) / DEGREE,
                scale_x: own.a.hypot(own.c),
                scale_y: own.b.hypot(own.d),
                shear_x: 0.,
                shear_y: (own.a * own.b + own.c * own.d).atan2(own.determinant()) / DEGREE,
            };
            return;
        };
        let inverse = 1. / parent.determinant();
        if !inverse.is_finite() {
            bone.applied = bone.pose;
            return;
        }
        let (dx, dy) = (own.x - parent.x, own.y - parent.y);
        let (ia, ib, ic, id) = (inverse * parent.d, inverse * parent.b, inverse * parent.c, inverse * parent.a);
        let (ra, rb) = (ia * own.a - ib * own.c, ia * own.b - ib * own.d);
        let (rc, rd) = (id * own.c - ic * own.a, id * own.d - ic * own.b);
        let mut pose = Pose {
            x: dx * parent.d * inverse - dy * parent.b * inverse,
            y: dy * parent.a * inverse - dx * parent.c * inverse,
            scale_x: ra.hypot(rc),
            ..Pose::default()
        };
        if pose.scale_x > 0.0001 {
            let determinant = ra * rd - rb * rc;
            pose.scale_y = determinant / pose.scale_x;
            pose.shear_y = (ra * rb + rc * rd).atan2(determinant) / DEGREE;
            pose.rotation = rc.atan2(ra) / DEGREE;
        } else {
            pose.scale_x = 0.;
            pose.scale_y = rb.hypot(rd);
            pose.rotation = 90. - rd.atan2(rb) / DEGREE;
        }
        bone.applied = pose;
    }

    /// The slots from back to front.
    pub(super) fn shown(&self) -> impl Iterator<Item = Shown> {
        self.draw_order.iter().map(|&slot| {
            let own = &self.slots[slot];
            let attachment = own.attachment.filter(|_| self.bones[self.data.slots[slot].bone].active);
            Shown { slot, attachment, color: own.color, dark: own.dark }
        })
    }

    pub(super) fn slot_attachment(&self, slot: usize) -> Option<usize> {
        self.slots[slot].attachment
    }

    /// Writes world coordinates of `out.len() / 2` points of the slot's attachment, from the one
    /// at coordinate `start` on.
    pub(super) fn world_vertices(&self, slot: usize, attachment: usize, start: usize, out: &mut [f32]) {
        let slot_data = &self.data.slots[slot];
        let vertices = &self.data.attachments[attachment].vertices;
        let deform = self.slots[slot].deformed.then_some(self.slots[slot].deform.as_slice());
        let Some(bones) = &vertices.bones else {
            let bone = self.bones[slot_data.bone].world;
            let points = &deform.unwrap_or(&vertices.values)[start..];
            for (out, point) in out.chunks_exact_mut(2).zip(points.chunks_exact(2)) {
                let (x, y) = (f64::from(point[0]), f64::from(point[1]));
                out[0] = (x * bone.a + y * bone.b + bone.x) as f32;
                out[1] = (x * bone.c + y * bone.d + bone.y) as f32;
            }
            return;
        };
        let (mut at, mut skipped) = (0, 0);
        for _ in 0..start / 2 {
            let count = bones[at] as usize;
            at += count + 1;
            skipped += count;
        }
        let mut values = vertices.values[skipped * 3..].chunks_exact(3);
        let mut moves = deform.map(|deform| deform[skipped * 2..].chunks_exact(2));
        for out in out.chunks_exact_mut(2) {
            let count = bones[at] as usize;
            let (mut world_x, mut world_y) = (0., 0.);
            for (bone, value) in bones[at + 1..=at + count].iter().zip(&mut values) {
                let bone = self.bones[*bone as usize].world;
                let (mut x, mut y) = (f64::from(value[0]), f64::from(value[1]));
                if let Some(moved) = moves.as_mut().and_then(Iterator::next) {
                    x += f64::from(moved[0]);
                    y += f64::from(moved[1]);
                }
                let weight = f64::from(value[2]);
                world_x += (x * bone.a + y * bone.b + bone.x) * weight;
                world_y += (x * bone.c + y * bone.d + bone.y) * weight;
            }
            at += count + 1;
            out[0] = world_x as f32;
            out[1] = world_y as f32;
        }
    }

    /// The four corners of a flat region. Keep these on the stack when posing and framing.
    pub(super) fn region(&self, slot: usize, corners: &[f32; 8]) -> [[f32; 2]; 4] {
        let bone = self.bones[self.data.slots[slot].bone].world;
        std::array::from_fn(|at| {
            let (x, y) = (f64::from(corners[at * 2]), f64::from(corners[at * 2 + 1]));
            [(x * bone.a + y * bone.b + bone.x) as f32, (x * bone.c + y * bone.d + bone.y) as f32]
        })
    }

    /// The outline an attachment is drawn with now.
    pub(super) fn attachment_vertices(&self, slot: usize, attachment: usize, out: &mut Vec<f32>) {
        let own = &self.data.attachments[attachment];
        if own.shape == Shape::Region {
            out.clear();
            out.extend_from_slice(self.region(slot, &own.corners).as_flattened());
        } else {
            out.resize(own.vertices.length, 0.);
            self.world_vertices(slot, attachment, 0, out);
        }
    }
}
