//! IK, transform and path constraints, applied to the world transforms of the bones.

use super::{
    data::{
        Attachment, ConstraintData, ConstraintKind, DEGREE, Inherit, Mix, PI, PathData, PathRotate, Pose, Shape,
        Spacing, TransformData, single,
    },
    skeleton::{Matrix, Skeleton, dot, length, wrap_degrees},
};

/// Turns an angle that left the half turn around zero by less than a turn back into it.
fn wrap_radians(value: f64) -> f64 {
    const TURN: f64 = 2. * std::f64::consts::PI;
    if value > PI {
        value - TURN
    } else if value < -PI {
        value + TURN
    } else {
        value
    }
}

/// Buffers of a path constraint, kept from frame to frame.
#[derive(Default)]
pub(super) struct Scratch {
    /// Distance of each bone from the one before.
    spaces: Vec<f64>,
    lengths: Vec<f32>,
    /// x, y and tangent for each bone.
    positions: Vec<f32>,
    /// The path in the world.
    points: Vec<f32>,
    /// The path's length at the end of each curve.
    curves: Vec<f64>,
}

pub(super) fn apply(skeleton: &mut Skeleton, data: &ConstraintData, mix: &Mix, scratch: &mut Scratch) {
    match &data.kind {
        ConstraintKind::Ik { uniform } => {
            let target = skeleton.bones[data.target].world;
            match data.bones[..] {
                // With two bones the second one has no step of its own: even without any strength
                // it has to follow the animated first one.
                [bone] if mix.mix != 0. => {
                    ik_one(skeleton, bone, target.x, target.y, mix.compress, mix.stretch, *uniform, mix.mix);
                }
                [parent, child, ..] => ik_two(skeleton, parent, child, target.x, target.y, mix),
                _ => {}
            }
        }
        ConstraintKind::Transform(transform) if transform.local => transform_local(skeleton, data, transform, mix),
        ConstraintKind::Transform(transform) => transform_world(skeleton, data, transform, mix),
        ConstraintKind::Path(path) => apply_path(skeleton, data, path, mix, scratch),
    }
}

/// Turns one bone to the target.
#[allow(clippy::too_many_arguments)]
fn ik_one(
    skeleton: &mut Skeleton,
    bone: usize,
    target_x: f64,
    target_y: f64,
    compress: bool,
    stretch: bool,
    uniform: bool,
    strength: f64,
) {
    skeleton.ensure_applied(bone);
    let Some(parent) = skeleton.bones[bone].parent else { return };
    let parent = skeleton.bones[parent].world;
    let own = skeleton.bones[bone].world;
    let inherit = skeleton.data.bones[bone].inherit;
    let applied = skeleton.bones[bone].applied;
    let (pa, mut pb, pc, mut pd) = (parent.a, parent.b, parent.c, parent.d);
    let mut turn = -applied.shear_x - applied.rotation;
    let (mut tx, mut ty) = (target_x - own.x, target_y - own.y);
    if inherit != Inherit::OnlyTranslation {
        if inherit == Inherit::NoRotationOrReflection {
            let s = parent.determinant().abs() / (pa * pa + pc * pc);
            pb = -pc * s;
            pd = pa * s;
            turn += pc.atan2(pa) / DEGREE;
        }
        let (x, y, d) = (target_x - parent.x, target_y - parent.y, pa * pd - pb * pc);
        if d == 0. || d.is_nan() {
            return;
        }
        tx = (x * pd - y * pb) / d - applied.x;
        ty = (y * pa - x * pc) / d - applied.y;
    }
    turn += ty.atan2(tx) / DEGREE;
    if applied.scale_x < 0. {
        turn += 180.;
    }
    if turn > 180. {
        turn -= 360.;
    } else if turn < -180. {
        turn += 360.;
    }
    let (mut scale_x, mut scale_y) = (applied.scale_x, applied.scale_y);
    if compress || stretch {
        if matches!(inherit, Inherit::NoScale | Inherit::NoScaleOrReflection) {
            tx = target_x - own.x;
            ty = target_y - own.y;
        }
        let reach = skeleton.data.bones[bone].length * scale_x;
        let distance = (tx * tx + ty * ty).sqrt();
        if ((compress && distance < reach) || (stretch && distance > reach)) && reach > 0.0001 {
            let s = (distance / reach - 1.) * strength + 1.;
            scale_x *= s;
            if uniform {
                scale_y *= s;
            }
        }
    }
    skeleton.update_bone(bone, Pose { rotation: applied.rotation + turn * strength, scale_x, scale_y, ..applied });
}

/// Bends two bones so that the end of the second one reaches the target.
fn ik_two(skeleton: &mut Skeleton, parent: usize, child: usize, target_x: f64, target_y: f64, mix: &Mix) {
    let strength = mix.mix;
    let follow = |skeleton: &mut Skeleton| skeleton.update_bone(child, skeleton.bones[child].pose);
    let Some(grandparent) = skeleton.bones[parent].parent.filter(|_| strength != 0.) else { return follow(skeleton) };
    skeleton.ensure_applied(parent);
    skeleton.ensure_applied(child);
    let (own, bent) = (skeleton.bones[parent].applied, skeleton.bones[child].applied);
    let (mut scale_x, mut stretched) = (own.scale_x, own.scale_x);
    let mut scale_y = own.scale_y;
    let mut child_scale = bent.scale_x;
    let (mut flip_parent, mut flip_child, mut side) = (0., 0., 1.);
    if scale_x < 0. {
        scale_x = -scale_x;
        flip_parent = 180.;
        side = -1.;
    }
    if scale_y < 0. {
        scale_y = -scale_y;
        side = -side;
    }
    if child_scale < 0. {
        child_scale = -child_scale;
        flip_child = 180.;
    }
    let world = skeleton.bones[parent].world;
    let uniform = (scale_x - scale_y).abs() <= 0.0001;
    let cy = if uniform { bent.y } else { 0. };
    let (joint_x, joint_y) = if uniform {
        (world.a * bent.x + world.b * cy + world.x, world.c * bent.x + world.d * cy + world.y)
    } else {
        (world.a * bent.x + world.x, world.c * bent.x + world.y)
    };
    let outer = skeleton.bones[grandparent].world;
    let inverse = 1. / outer.determinant();
    // An attachment can collapse its parent on purpose to hide the limb. That frame has no
    // inverse transform.
    if !inverse.is_finite() {
        return follow(skeleton);
    }
    let inside = |x: f64, y: f64| {
        let (x, y) = (x - outer.x, y - outer.y);
        ((x * outer.d - y * outer.b) * inverse - own.x, (y * outer.a - x * outer.c) * inverse - own.y)
    };
    let (dx, dy) = inside(joint_x, joint_y);
    let l1 = (dx * dx + dy * dy).sqrt();
    let mut l2 = skeleton.data.bones[child].length * child_scale;
    if l1 < 0.0001 {
        ik_one(skeleton, parent, target_x, target_y, false, mix.stretch, false, strength);
        skeleton.update_bone(child, Pose { y: cy, rotation: 0., ..bent });
        return;
    }
    let (mut tx, mut ty) = inside(target_x, target_y);
    let mut distance = tx * tx + ty * ty;
    if mix.softness != 0. {
        let softness = mix.softness * (scale_x * (child_scale + 1.) / 2.);
        let far = distance.sqrt();
        let past = far - l1 - l2 * scale_x + softness;
        if past > 0. {
            let p = (past / (softness * 2.)).min(1.) - 1.;
            let p = (past - softness * (1. - p * p)) / far;
            tx -= p * tx;
            ty -= p * ty;
            distance = tx * tx + ty * ty;
        }
    }
    let (first, second) = if uniform {
        l2 *= scale_x;
        let mut cos = (distance - l1 * l1 - l2 * l2) / (2. * l1 * l2);
        if cos < -1. {
            cos = -1.;
        } else if cos > 1. {
            cos = 1.;
            if mix.stretch {
                stretched *= (distance.sqrt() / (l1 + l2) - 1.) * strength + 1.;
            }
        }
        let second = cos.acos() * mix.bend;
        let (a, b) = (l1 + l2 * cos, l2 * second.sin());
        ((ty * a - tx * b).atan2(tx * a + ty * b), second)
    } else {
        ellipse_angles(l1, scale_x * l2, scale_y * l2, [tx, ty], distance, [scale_x, scale_y], mix.bend)
    };
    if !first.is_finite() || !second.is_finite() {
        return follow(skeleton);
    }
    let turned = |angle: f64| {
        if angle > 180. {
            angle - 360.
        } else if angle < -180. {
            angle + 360.
        } else {
            angle
        }
    };
    let offset = cy.atan2(bent.x) * side;
    let turn = turned((first - offset) / DEGREE + flip_parent - own.rotation);
    skeleton.update_bone(
        parent,
        Pose { rotation: own.rotation + turn * strength, scale_x: stretched, shear_x: 0., shear_y: 0., ..own },
    );
    let turn = turned(((second + offset) / DEGREE - bent.shear_x) * side + flip_child - bent.rotation);
    skeleton.update_bone(child, Pose { y: cy, rotation: bent.rotation + turn * strength, ..bent });
}

/// The angles of a parent that is stretched, so that its child's end moves along an ellipse with
/// the radii `a` and `b`.
fn ellipse_angles(l1: f64, a: f64, b: f64, target: [f64; 2], distance: f64, scale: [f64; 2], bend: f64) -> (f64, f64) {
    let (aa, bb) = (a * a, b * b);
    let towards = target[1].atan2(target[0]);
    let c = bb * l1 * l1 + aa * distance - aa * bb;
    let (c1, c2) = (-2. * bb * l1, bb - aa);
    let d = c1 * c1 - 4. * c2 * c;
    if d >= 0. {
        let root = if c1 < 0. { -d.sqrt() } else { d.sqrt() };
        let q = -(c1 + root) / 2.;
        let (r0, r1) = (q / c2, c / q);
        let r = if r0.abs() < r1.abs() { r0 } else { r1 };
        if r * r <= distance {
            let y = (distance - r * r).sqrt() * bend;
            return (towards - y.atan2(r), (y / scale[1]).atan2((r - l1) / scale[0]));
        }
    }
    // Out of reach: the nearest or the farthest point of the ellipse.
    let (near, far) = (l1 - a, l1 + a);
    let (mut nearest, mut farthest) = ((std::f64::consts::PI, near, 0., near * near), (0., far, 0., far * far));
    let c = -a * l1 / (aa - bb);
    if (-1. ..=1.).contains(&c) {
        let angle = c.acos();
        let (x, y) = (a * angle.cos() + l1, b * angle.sin());
        let d = x * x + y * y;
        if d < nearest.3 {
            nearest = (angle, x, y, d);
        }
        if d > farthest.3 {
            farthest = (angle, x, y, d);
        }
    }
    let (angle, x, y, _) = if distance <= (nearest.3 + farthest.3) / 2. { nearest } else { farthest };
    (towards - (y * bend).atan2(x), angle * bend)
}

fn transform_local(skeleton: &mut Skeleton, data: &ConstraintData, own: &TransformData, mix: &Mix) {
    skeleton.ensure_applied(data.target);
    let target = skeleton.bones[data.target].applied;
    for &bone in &data.bones {
        skeleton.ensure_applied(bone);
        let mut pose = skeleton.bones[bone].applied;
        if own.relative {
            if mix.rotate != 0. {
                pose.rotation += (target.rotation + own.rotation) * mix.rotate;
            }
            if mix.translate != 0. {
                pose.x += (target.x + own.x) * mix.translate;
                pose.y += (target.y + own.y) * mix.translate;
            }
            if mix.scale != 0. {
                pose.scale_x *= (target.scale_x - 1. + own.scale_x) * mix.scale + 1.;
                pose.scale_y *= (target.scale_y - 1. + own.scale_y) * mix.scale + 1.;
            }
            if mix.shear != 0. {
                pose.shear_y += (target.shear_y + own.shear_y) * mix.shear;
            }
        } else {
            if mix.rotate != 0. {
                pose.rotation += wrap_degrees(target.rotation - pose.rotation + own.rotation) * mix.rotate;
            }
            if mix.translate != 0. {
                pose.x += (target.x - pose.x + own.x) * mix.translate;
                pose.y += (target.y - pose.y + own.y) * mix.translate;
            }
            if mix.scale != 0. {
                if pose.scale_x > 0.00001 {
                    pose.scale_x += (target.scale_x - pose.scale_x + own.scale_x) * mix.scale;
                    pose.scale_x /= skeleton.bones[bone].applied.scale_x;
                }
                if pose.scale_y > 0.00001 {
                    pose.scale_y += (target.scale_y - pose.scale_y + own.scale_y) * mix.scale;
                    pose.scale_y /= skeleton.bones[bone].applied.scale_y;
                }
            }
            if mix.shear != 0. {
                pose.shear_y += wrap_degrees(target.shear_y - pose.shear_y + own.shear_y) * mix.shear;
            }
        }
        skeleton.update_bone(bone, pose);
    }
}

fn transform_world(skeleton: &mut Skeleton, data: &ConstraintData, own: &TransformData, mix: &Mix) {
    let target = skeleton.bones[data.target].world;
    let (ta, tb, tc, td) = (target.a, target.b, target.c, target.d);
    let reflect = if target.determinant() > 0. { DEGREE } else { -DEGREE };
    let (offset_rotation, offset_shear) = (own.rotation * reflect, own.shear_y * reflect);
    for &bone in &data.bones {
        // The place of a bone that is moved by itself changes with it.
        let target = if bone == data.target { skeleton.bones[bone].world } else { target };
        let bone = &mut skeleton.bones[bone];
        let world = &mut bone.world;
        let mut modified = false;
        if mix.rotate != 0. {
            let Matrix { a, b, c, d, .. } = *world;
            let angle = single(tc.atan2(ta)) - if own.relative { 0. } else { single(c.atan2(a)) };
            let r = single(wrap_radians(single(single(angle) + single(offset_rotation))) * mix.rotate);
            let (cos, sin) = (single(r.cos()), single(r.sin()));
            world.a = dot(cos, -sin, a, c);
            world.b = dot(cos, -sin, b, d);
            world.c = dot(sin, cos, a, c);
            world.d = dot(sin, cos, b, d);
            modified = true;
        }
        if mix.translate != 0. {
            let x = own.x * ta + own.y * tb + target.x;
            let y = own.x * tc + own.y * td + target.y;
            if own.relative {
                world.x += x * mix.translate;
                world.y += y * mix.translate;
            } else {
                world.x += (x - world.x) * mix.translate;
                world.y += (y - world.y) * mix.translate;
            }
            modified = true;
        }
        if mix.scale > 0. {
            let factor = |reach: f64, wanted: f64, offset: f64| {
                if own.relative {
                    (wanted - 1. + offset) * mix.scale + 1.
                } else if reach != 0. {
                    single(single(reach + single((wanted - reach + offset) * mix.scale)) / reach)
                } else {
                    reach
                }
            };
            let s = factor(length(world.a, world.c), length(ta, tc), own.scale_x);
            world.a = single(world.a * s);
            world.c = single(world.c * s);
            let s = factor(length(world.b, world.d), length(tb, td), own.scale_y);
            world.b = single(world.b * s);
            world.d = single(world.d * s);
            modified = true;
        }
        if mix.shear > 0. {
            let Matrix { a, b, c, d, .. } = *world;
            let by = single(d.atan2(b));
            let turn = if own.relative {
                wrap_radians(td.atan2(tb) - tc.atan2(ta)) - std::f64::consts::FRAC_PI_2 + offset_shear
            } else {
                let wanted = single(single(td.atan2(tb)) - single(tc.atan2(ta)));
                let present = single(by - single(c.atan2(a)));
                wrap_radians(single(wanted - present)) + offset_shear
            };
            let r = single(by + turn * mix.shear);
            let s = b.hypot(d);
            world.b = single(single(r.cos()) * s);
            world.d = single(single(r.sin()) * s);
            modified = true;
        }
        if modified {
            bone.applied_valid = false;
        }
    }
}

/// Lays bones along a path.
fn apply_path(skeleton: &mut Skeleton, data: &ConstraintData, own: &PathData, mix: &Mix, scratch: &mut Scratch) {
    let model = skeleton.data.clone();
    let Some(attachment) = skeleton.slot_attachment(data.target) else { return };
    let path = &model.attachments[attachment];
    let rotates = mix.rotate > 0.;
    // Two knots with their handles are the least a path has.
    if path.shape != Shape::Path || path.vertices.length < 12 || (mix.translate <= 0. && !rotates) {
        return;
    }
    let percent_spacing = own.spacing == Spacing::Percent;
    let tangents = own.rotate == PathRotate::Tangent;
    let scales = own.rotate == PathRotate::ChainScale;
    let count = data.bones.len() + usize::from(!tangents);
    scratch.spaces.clear();
    scratch.spaces.resize(count, 0.);
    scratch.lengths.clear();
    scratch.lengths.resize(data.bones.len(), 0.);
    if scales || !percent_spacing {
        for (at, bone) in data.bones.iter().enumerate().take(count - 1) {
            let setup = model.bones[*bone].length;
            if setup < 0.00001 {
                continue;
            }
            let world = skeleton.bones[*bone].world;
            let reach = (setup * world.a).hypot(setup * world.c);
            scratch.lengths[at] = reach as f32;
            scratch.spaces[at + 1] = match own.spacing {
                Spacing::Percent => mix.spacing,
                Spacing::Length => (setup + mix.spacing) * reach / setup,
                Spacing::Fixed => mix.spacing * reach / setup,
            };
        }
    } else {
        scratch.spaces[1..].fill(mix.spacing);
    }
    path_positions(skeleton, data.target, attachment, path, own, mix.position, tangents, scratch);
    let positions = &scratch.positions;
    let position = |at: usize| f64::from(positions[at]);
    let (mut bone_x, mut bone_y) = (position(0), position(1));
    let mut offset = own.rotation;
    let tip = offset == 0. && own.rotate == PathRotate::Chain;
    if offset != 0. {
        let bone = skeleton.bones[model.slots[data.target].bone].world;
        offset *= if bone.determinant() > 0. { DEGREE } else { -DEGREE };
    }
    for (at, bone) in data.bones.iter().enumerate() {
        let reach = model.bones[*bone].length;
        let bone = &mut skeleton.bones[*bone];
        let world = &mut bone.world;
        world.x += (bone_x - world.x) * mix.translate;
        world.y += (bone_y - world.y) * mix.translate;
        let p = at * 3 + 3;
        let (x, y) = (position(p), position(p + 1));
        let (dx, dy) = (x - bone_x, y - bone_y);
        let own_length = f64::from(scratch.lengths[at]);
        if scales && own_length >= 0.00001 {
            let s = ((dx * dx + dy * dy).sqrt() / own_length - 1.) * mix.rotate + 1.;
            world.a *= s;
            world.c *= s;
        }
        (bone_x, bone_y) = (x, y);
        if rotates {
            let Matrix { a, b, c, d, .. } = *world;
            let mut r = if tangents {
                position(p - 1)
            } else if scratch.spaces[at + 1] < 0.00001 {
                position(p + 2)
            } else {
                dy.atan2(dx)
            };
            r -= c.atan2(a);
            if tip {
                let (cos, sin) = (r.cos(), r.sin());
                bone_x += (reach * (cos * a - sin * c) - dx) * mix.rotate;
                bone_y += (reach * (sin * a + cos * c) - dy) * mix.rotate;
            } else {
                r += offset;
            }
            let r = wrap_radians(r) * mix.rotate;
            let (cos, sin) = (r.cos(), r.sin());
            world.a = cos * a - sin * c;
            world.b = cos * b - sin * d;
            world.c = sin * a + cos * c;
            world.d = sin * b + cos * d;
        }
        bone.applied_valid = false;
    }
}

/// A piece of the path: where it starts and ends and its two handles, as x and y.
type CubicCurve = [f64; 8];

fn read_curve(points: &[f32]) -> CubicCurve {
    std::array::from_fn(|at| f64::from(points[at]))
}

/// The point at `p` of a curve with the direction there.
fn on_curve(p: f64, curve: &CubicCurve, tangent: bool, out: &mut [f32]) {
    let [x1, y1, cx1, cy1, cx2, cy2, x2, y2] = *curve;
    let start = || (cy1 - y1).atan2(cx1 - x1);
    // Negative spacing folds the chain back onto itself. A point before the curve uses the
    // direction at its start and never extrapolates it.
    if p < 0.00001 || p.is_nan() {
        out[..3].copy_from_slice(&[x1, y1, start()].map(|value| value as f32));
        return;
    }
    let (tt, u) = (p * p, 1. - p);
    let (ttt, uu, ut) = (tt * p, u * u, u * p);
    let (uuu, ut3) = (uu * u, ut * 3.);
    let (uut3, utt3) = (u * ut3, ut3 * p);
    let x = x1 * uuu + cx1 * uut3 + cx2 * utt3 + x2 * ttt;
    let y = y1 * uuu + cy1 * uut3 + cy2 * utt3 + y2 * ttt;
    out[0] = x as f32;
    out[1] = y as f32;
    if tangent {
        let direction = if p < 0.001 {
            start()
        } else {
            (y - (y1 * uu + cy1 * ut * 2. + cy2 * tt)).atan2(x - (x1 * uu + cx1 * ut * 2. + cx2 * tt))
        };
        out[2] = direction as f32;
    }
}

/// A point `p` along the straight line that goes on from the start of the path.
fn before_path(p: f64, points: &[f32], out: &mut [f32]) {
    let [x1, y1, x2, y2] = std::array::from_fn(|at| f64::from(points[at]));
    let r = (y2 - y1).atan2(x2 - x1);
    out[..3].copy_from_slice(&[x1 + p * r.cos(), y1 + p * r.sin(), r].map(|value| value as f32));
}

/// A point `p` along the straight line that goes on from the end of the path.
fn after_path(p: f64, points: &[f32], out: &mut [f32]) {
    let [x0, y0, x1, y1] = std::array::from_fn(|at| f64::from(points[at]));
    let r = (y1 - y0).atan2(x1 - x0);
    out[..3].copy_from_slice(&[x1 + p * r.cos(), y1 + p * r.sin(), r].map(|value| value as f32));
}

/// Finds the piece `p` falls in, at or after `at`, by the distances at which pieces end. Returns
/// how far into it `p` is, from 0 to 1.
fn find_piece(p: f64, ends: impl Fn(usize) -> Option<f64>, at: &mut usize) -> f64 {
    loop {
        match ends(*at) {
            Some(end) if p > end => *at += 1,
            Some(end) => {
                let start = at.checked_sub(1).and_then(&ends).unwrap_or(0.);
                return if *at == 0 { p / end } else { (p - start) / (end - start) };
            }
            // Only a path without a length leaves its last piece.
            None => {
                *at = at.saturating_sub(1);
                return f64::NAN;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn path_positions(
    skeleton: &Skeleton,
    slot: usize,
    attachment: usize,
    path: &Attachment,
    own: &PathData,
    mut position: f64,
    tangents: bool,
    scratch: &mut Scratch,
) {
    let Scratch { spaces, positions, points, curves, .. } = scratch;
    let count = spaces.len();
    positions.clear();
    positions.resize(count * 3 + 2, 0.);
    let closed = path.closed;
    let mut length = path.vertices.length;
    let mut curve_count = length / 6;
    let percent_spacing = own.spacing == Spacing::Percent;
    let world = |start: usize, out: &mut [f32]| skeleton.world_vertices(slot, attachment, start, out);
    let wanted = |space: f64, at: usize| tangents || (at > 0 && space < 0.00001);
    if !path.constant_speed {
        curve_count -= if closed { 1 } else { 2 };
        let total = f64::from(path.lengths.get(curve_count).copied().unwrap_or_default());
        if own.percent_position {
            position *= total;
        }
        if percent_spacing {
            spaces[1..].iter_mut().for_each(|space| *space *= total);
        }
        /// What the points were read for.
        #[derive(PartialEq)]
        enum Held {
            Nothing,
            Before,
            After,
            Curve(usize),
        }
        let mut held = Held::Nothing;
        let mut curve = 0;
        points.clear();
        points.resize(8, 0.);
        for (at, space) in spaces.iter().enumerate() {
            let out = &mut positions[at * 3..];
            position += space;
            let mut p = position;
            if closed {
                p %= total;
                if p < 0. {
                    p += total;
                }
                curve = 0;
            } else if p < 0. {
                if held != Held::Before {
                    held = Held::Before;
                    world(2, &mut points[..4]);
                }
                before_path(p, points, out);
                continue;
            } else if p > total {
                if held != Held::After {
                    held = Held::After;
                    world(length - 6, &mut points[..4]);
                }
                after_path(p - total, points, out);
                continue;
            }
            let p = find_piece(p, |at| path.lengths.get(at).map(|end| f64::from(*end)), &mut curve);
            if held != Held::Curve(curve) {
                held = Held::Curve(curve);
                if closed && curve == curve_count {
                    world(length - 4, &mut points[..4]);
                    world(0, &mut points[4..8]);
                } else {
                    world(curve * 6 + 2, &mut points[..8]);
                }
            }
            on_curve(p, &read_curve(points), wanted(*space, at), out);
        }
        return;
    }
    if closed {
        length += 2;
        points.clear();
        points.resize(length, 0.);
        world(2, &mut points[..length - 4]);
        world(0, &mut points[length - 4..length - 2]);
        points[length - 2] = points[0];
        points[length - 1] = points[1];
    } else {
        curve_count -= 1;
        length -= 4;
        points.clear();
        points.resize(length, 0.);
        world(2, points);
    }
    // The distances keep the precision of their running total. Rounding the last one down lets a
    // sample at 100% run past the table.
    let mut total = 0.;
    curves.clear();
    for at in 0..curve_count {
        let [x1, y1, cx1, cy1, cx2, cy2, x2, y2] = read_curve(&points[at * 6..]);
        let (tmpx, tmpy) = ((x1 - cx1 * 2. + cx2) * 0.1875, (y1 - cy1 * 2. + cy2) * 0.1875);
        let dddfx = ((cx1 - cx2) * 3. - x1 + x2) * 0.09375;
        let dddfy = ((cy1 - cy2) * 3. - y1 + y2) * 0.09375;
        let (mut ddfx, mut ddfy) = (tmpx * 2. + dddfx, tmpy * 2. + dddfy);
        let mut dfx = (cx1 - x1) * 0.75 + tmpx + dddfx * 0.16666667;
        let mut dfy = (cy1 - y1) * 0.75 + tmpy + dddfy * 0.16666667;
        total += (dfx * dfx + dfy * dfy).sqrt();
        dfx += ddfx;
        dfy += ddfy;
        ddfx += dddfx;
        ddfy += dddfy;
        total += (dfx * dfx + dfy * dfy).sqrt();
        dfx += ddfx;
        dfy += ddfy;
        total += (dfx * dfx + dfy * dfy).sqrt();
        dfx += ddfx + dddfx;
        dfy += ddfy + dddfy;
        total += (dfx * dfx + dfy * dfy).sqrt();
        curves.push(total);
    }
    position *= if own.percent_position {
        total
    } else {
        total / curve_count.checked_sub(1).and_then(|at| path.lengths.get(at)).map_or(f64::NAN, |end| f64::from(*end))
    };
    if percent_spacing {
        spaces[1..].iter_mut().for_each(|space| *space *= total);
    }
    let mut segments = [0f64; 10];
    let mut curve_length = 0.;
    let mut own_curve = [0.; 8];
    let (mut curve, mut held, mut segment) = (0, None, 0);
    for (at, space) in spaces.iter().enumerate() {
        let out = &mut positions[at * 3..];
        position += space;
        let mut p = position;
        if closed {
            p %= total;
            if p < 0. {
                p += total;
            }
            curve = 0;
        } else if p < 0. {
            before_path(p, points, out);
            continue;
        } else if p > total {
            after_path(p - total, &points[length - 4..], out);
            continue;
        }
        let p = find_piece(p, |at| curves.get(at).copied(), &mut curve);
        if held != Some(curve) {
            held = Some(curve);
            own_curve = read_curve(&points[curve * 6..]);
            curve_length = measure(&own_curve, &mut segments);
            segment = 0;
        }
        let p = p * curve_length;
        let inside = find_piece(p, |at| segments.get(at).copied(), &mut segment);
        // The first segment counts from the start of the curve.
        let p = if segment == 0 { inside } else { segment as f64 + inside };
        on_curve(p * 0.1, &own_curve, wanted(*space, at), out);
    }
}

/// The length of a curve and of its first tenth, its first two tenths and so on.
fn measure(curve: &CubicCurve, segments: &mut [f64; 10]) -> f64 {
    let [x1, y1, cx1, cy1, cx2, cy2, x2, y2] = *curve;
    let (tmpx, tmpy) = ((x1 - cx1 * 2. + cx2) * 0.03, (y1 - cy1 * 2. + cy2) * 0.03);
    let dddfx = ((cx1 - cx2) * 3. - x1 + x2) * 0.006;
    let dddfy = ((cy1 - cy2) * 3. - y1 + y2) * 0.006;
    let (mut ddfx, mut ddfy) = (tmpx * 2. + dddfx, tmpy * 2. + dddfy);
    let mut dfx = (cx1 - x1) * 0.3 + tmpx + dddfx * 0.16666667;
    let mut dfy = (cy1 - y1) * 0.3 + tmpy + dddfy * 0.16666667;
    let mut total = 0.;
    for (at, segment) in segments.iter_mut().enumerate() {
        match at {
            0 => {}
            9 => {
                dfx += ddfx + dddfx;
                dfy += ddfy + dddfy;
            }
            _ => {
                dfx += ddfx;
                dfy += ddfy;
            }
        }
        if (1..8).contains(&at) {
            ddfx += dddfx;
            ddfy += dddfy;
        }
        total += (dfx * dfx + dfy * dfy).sqrt();
        *segment = total;
    }
    total
}
