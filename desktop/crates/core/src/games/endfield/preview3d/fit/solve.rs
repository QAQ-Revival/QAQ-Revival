//! Static counterpart of the FollowM, Clearance and ClearanceUnfold passes.
//! Positions are in metres. The fourth word of each runtime vertex is a packed frame, not a coordinate.

#[path = "lift.rs"]
mod lift;

type V = [f32; 3];
const ZERO: V = [0.; 3];

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V, k: f32) -> V {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn mix(a: V, b: V, w: f32) -> V {
    add(a, mul(sub(b, a), w))
}
fn sum([a, b, c]: [V; 3], w: V) -> V {
    add(add(mul(a, w[0]), mul(b, w[1])), mul(c, w[2]))
}
fn valid(a: V) -> bool {
    a.into_iter().all(|x| x.abs() <= 1e6)
}

/// Little-endian words in an already stride-checked record. No alignment requirement.
fn word(row: &[u8], i: usize) -> u32 {
    let at = i * 4;
    u32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]])
}
fn vector(row: &[u8], i: usize) -> V {
    [i, i + 1, i + 2].map(|n| f32::from_bits(word(row, n)))
}
fn triple(row: &[u8]) -> [usize; 3] {
    [0, 1, 2].map(|i| word(row, i) as usize)
}
fn rows<const N: usize>(bytes: &[u8]) -> &[[u8; N]] {
    let (items, tail) = bytes.as_chunks();
    if tail.is_empty() { items } else { &[] }
}
fn span<'a>(list: &'a [[u8; 4]], row: &[u8], field: usize, limit: usize) -> &'a [[u8; 4]] {
    let (start, count) = (word(row, field) as usize, word(row, field + 1) as usize);
    if count > limit {
        return &[];
    }
    list.get(start..start.saturating_add(count)).unwrap_or_default()
}

pub(super) fn follow(out: &mut [V], body: &[V], rest: &[V], controls: &[u8], weight: f32) {
    if controls.len() / 64 == out.len() && weight > 0. {
        bind(out, body, rest, controls, weight.min(1.), false);
    }
}

/// A combined garment can be stored after the body, one barycentric frame per vertex.
pub(super) fn attach(out: &mut [V], bindings: &[u8]) {
    let rows = rows::<48>(bindings);
    let Some(offset) = out.len().checked_sub(rows.len()) else { return };
    let (skin, clothing) = out.split_at_mut(offset);
    for (point, row) in clothing.iter_mut().zip(rows) {
        let ids = triple(row);
        if ids.iter().any(|i| *i >= skin.len()) {
            continue;
        }
        let tri = ids.map(|i| skin[i]);
        let [a, b, c] = tri;
        let e = sub(b, a);
        let n = cross(e, sub(c, a));
        let t = mul(e, dot(e, e).sqrt().max(1e-10).recip());
        let n = mul(n, dot(n, n).sqrt().max(1e-10).recip());
        let p = add(sum(tri, vector(row, 4)), sum([t, cross(n, t), n], vector(row, 8)));
        if valid(p) {
            *point = p;
        }
    }
}

/// Combined exports keep the body at the start of the shared buffer and store a vertex index in bary.w.
pub(super) fn follow_indexed(out: &mut [V], rest: &[V], controls: &[u8]) {
    if rest.len() <= out.len() && controls.len() / 64 <= out.len() {
        let body = out[..rest.len()].to_vec();
        bind(out, &body, rest, controls, 1., true);
    }
}

fn bind(out: &mut [V], body: &[V], rest: &[V], controls: &[u8], weight: f32, indexed: bool) {
    let n = body.len().min(rest.len());
    for (i, row) in rows::<64>(controls).iter().enumerate() {
        let mode = f32::from_bits(word(row, 3));
        if mode <= 0. || !mode.is_finite() {
            continue;
        }
        let id = if indexed { word(row, 7) as usize } else { i };
        let indices = triple(row);
        if id >= out.len() || indices.iter().any(|j| *j >= n) {
            continue;
        }
        let now = indices.map(|j| body[j]);
        let base = indices.map(|j| rest[j]);
        if indexed && (0..3).map(|j| sub(now[j], base[j]).into_iter().map(f32::abs).sum::<f32>()).sum::<f32>() < 1e-5 {
            continue;
        }
        let bary = vector(row, 4);
        let origin = sum(now, bary);
        let shifted = sub(add(vector(row, 12), origin), sum(base, bary));
        let [a, b, c] = now;
        let edge = sub(b, a);
        let normal = cross(edge, sub(c, a));
        let (ee, nn) = (dot(edge, edge), dot(normal, normal));
        let target = if mode < 2. && ee > 1e-18 && nn > 1e-18 {
            let t = mul(edge, ee.sqrt().recip());
            let n = mul(normal, nn.sqrt().recip());
            let local = sum([t, cross(n, t), n], vector(row, 8));
            mix(add(origin, local), shifted, (mode - 1.).max(0.))
        } else {
            shifted
        };
        let pos = mix(out[id], target, weight);
        if valid(pos) {
            out[id] = pos;
        }
    }
}

/// Welded seams share their list of packed (face << 2 | corner) pairs.
pub(super) fn normals(body: &[V], faces: &[u8], controls: &[u8], corners: &[u8]) -> Vec<V> {
    let (faces, controls, corners) = (rows::<12>(faces), rows::<16>(controls), rows::<4>(corners));
    if controls.is_empty() || controls.len() > body.len() || corners.is_empty() || faces.is_empty() {
        return Vec::new();
    }
    let mut result = vec![ZERO; body.len()];
    for row in controls {
        let Some(output) = result.get_mut(word(row, 0) as usize) else { continue };
        let mut n = ZERO;
        for item in span(corners, row, 1, 128) {
            let packed = u32::from_le_bytes(*item) as usize;
            let Some(face) = faces.get(packed >> 2) else { continue };
            let mut tri = triple(face);
            let corner = packed & 3;
            if corner == 3 || tri.iter().any(|&v| v >= body.len()) {
                continue;
            }
            tri.rotate_left(corner);
            let [a, b, c] = tri.map(|v| body[v]);
            let (ab, ac) = (sub(b, a), sub(c, a));
            let axis = cross(ab, ac);
            let area = dot(axis, axis).sqrt();
            if area > 1e-18 {
                n = add(n, mul(axis, area.atan2(dot(ab, ac)) / area));
            }
        }
        let nn = dot(n, n);
        if nn > 1e-20 && nn.is_finite() {
            *output = mul(n, nn.sqrt().recip());
        }
    }
    result
}

/// Closest point in a nondegenerate triangle and its barycentric coordinates, including edges and corners.
fn closest(p: V, [a, b, c]: [V; 3]) -> (V, V) {
    let (ab, ac) = (sub(b, a), sub(c, a));
    let project = |q: V| (dot(ab, q), dot(ac, q));
    let (d1, d2) = project(sub(p, a));
    if d1 <= 0. && d2 <= 0. {
        return (a, [1., 0., 0.]);
    }
    let (d3, d4) = project(sub(p, b));
    if d3 >= 0. && d4 <= d3 {
        return (b, [0., 1., 0.]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0. && d1 >= 0. && d3 <= 0. {
        let v = d1 / (d1 - d3);
        return (add(a, mul(ab, v)), [1. - v, v, 0.]);
    }
    let (d5, d6) = project(sub(p, c));
    if d6 >= 0. && d5 <= d6 {
        return (c, [0., 0., 1.]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0. && d2 >= 0. && d6 <= 0. {
        let w = d2 / (d2 - d6);
        return (add(a, mul(ac, w)), [1. - w, 0., w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0. && d4 >= d3 && d5 >= d6 {
        let w = (d4 - d3) / (d4 - d3 + d5 - d6);
        return (mix(b, c, w), [0., 1. - w, w]);
    }
    let inv = (va + vb + vc).recip();
    let (v, w) = (vb * inv, vc * inv);
    (add(add(a, mul(ab, v)), mul(ac, w)), [1. - v - w, v, w])
}

struct Surface<'a> {
    body: &'a [V],
    normals: &'a [V],
    faces: &'a [[u8; 12]],
}

impl Surface<'_> {
    /// The nearest face determines the signed distance. A visible face must also be within
    /// 10 mm of that distance. Track both minima during the same pass over the candidate list.
    fn push(&self, start: V, gap: f32, candidates: &[[u8; 4]]) -> V {
        let mut p = start;
        let count = self.body.len().min(self.normals.len());
        for _ in 0..3 {
            let mut best = f32::INFINITY;
            let mut visible = f32::INFINITY;
            let mut hit = None;
            for item in candidates {
                let code = u32::from_le_bytes(*item);
                let Some(face) = self.faces.get((code & 0x7fff_ffff) as usize) else { continue };
                let ids = triple(face);
                if ids.iter().any(|&i| i >= count) {
                    continue;
                }
                let tri = ids.map(|i| self.body[i]);
                let [a, b, c] = tri;
                let n = cross(sub(b, a), sub(c, a));
                if dot(n, n) < 1e-20 {
                    continue;
                }
                let (q, bary) = closest(p, tri);
                let delta = sub(p, q);
                let d = dot(delta, delta);
                if code >> 31 != 0 {
                    visible = visible.min(d);
                }
                if d < best {
                    best = d;
                    hit = Some((ids, bary, delta));
                }
            }
            let Some((ids, bary, delta)) = hit else { break };
            let distance = best.sqrt();
            if visible > (distance + 0.010).powi(2) {
                break;
            }
            let normal = sum(ids.map(|i| self.normals[i]), bary);
            let nn = dot(normal, normal);
            if nn < 1e-20 {
                break;
            }
            let side = if dot(delta, normal) >= 0. { 1. } else { -1. };
            let amount = gap - distance * side;
            if amount < 1e-7 {
                break;
            }
            let dir = if distance > 1e-6 { mul(delta, side / distance) } else { mul(normal, nn.sqrt().recip()) };
            p = add(p, mul(dir, amount));
        }
        sub(p, start)
    }
}

pub(super) fn clearance(
    out: &mut [V],
    body: &[V],
    normals: &[V],
    faces: &[u8],
    controls: &[u8],
    candidates: &[u8],
    unfold: Option<Unfold<'_>>,
) {
    let surface = Surface { body, normals, faces: rows(faces) };
    let (controls, candidates) = (rows::<32>(controls), rows::<4>(candidates));
    if controls.is_empty()
        || controls.len() > out.len()
        || normals.is_empty()
        || surface.faces.is_empty()
        || candidates.is_empty()
    {
        return;
    }
    // The table intentionally reuses probes and candidate spans. Bound the total work as
    // well as individual rows, so overlapping spans in a broken table cannot multiply it.
    if controls.iter().map(|c| u64::from(word(c, 2))).sum::<u64>() > 16_000_000 {
        return;
    }
    let snapshot = out.to_vec();
    let mut cache = vec![None; out.len()];
    let mut moved = false;
    for row in controls {
        let [i, first, count] = triple(row);
        let gap = f32::from_bits(word(row, 3));
        let probe = word(row, 4) as usize;
        if i >= out.len() || probe >= out.len() || !(0.0..=1.).contains(&gap) {
            continue;
        }
        let key = (first, count, gap.to_bits());
        let push = match cache[probe] {
            Some((last, d)) if last == key => d,
            _ => {
                let d = surface.push(snapshot[probe], gap, span(candidates, row, 1, 1024));
                cache[probe] = Some((key, d));
                d
            }
        };
        let pos = add(snapshot[i], push);
        if valid(pos) && pos != snapshot[i] {
            out[i] = pos;
            moved = true;
        }
    }
    if let Some(graph) = unfold.filter(|graph| moved || graph.lift) {
        let contacts = graph.lift.then(|| lift::Lift::new(surface, controls, candidates));
        graph.apply(out, &snapshot, contacts);
    }
}

pub(super) struct Unfold<'a> {
    pub lift: bool,
    pub nodes: &'a [u8],
    pub incidence: &'a [u8],
    pub triangles: &'a [u8],
    pub node_of_vertex: &'a [u8],
    pub members: &'a [u8],
}

/// Only triangles whose normal collapsed or turned by more than 60 degrees vote to smooth a fold.
fn vote(before: [V; 3], shifts: [V; 3]) -> Option<V> {
    let axis = |[a, b, c]: [V; 3]| cross(sub(b, a), sub(c, a));
    let n = axis(before);
    let m = axis([0, 1, 2].map(|i| add(before[i], shifts[i])));
    let (s, t) = (dot(n, n).sqrt(), dot(m, m).sqrt());
    (s >= 1e-12 && (t < 1e-12 || dot(n, m) < 0.5 * s * t))
        .then(|| mul(add(add(shifts[0], shifts[1]), shifts[2]), 1. / 3.))
}

/// A constrained node cannot lose clearance in its original push direction.
/// Tight base layers allow at most 1 mm of additional lift.
fn constrain(mut d: V, start: V, flags: u32) -> V {
    if flags & 1 != 0 {
        let len = dot(start, start).sqrt();
        if len > 1e-7 {
            let axis = mul(start, len.recip());
            d = add(d, mul(axis, (len - dot(d, axis)).max(0.)));
        }
    }
    if flags & 2 != 0 {
        let diff = sub(d, start);
        let len = dot(diff, diff).sqrt();
        if len > 0.001 {
            d = add(start, mul(diff, 0.001 / len));
        }
    }
    d
}

impl Unfold<'_> {
    fn apply(self, out: &mut [V], snapshot: &[V], contacts: Option<lift::Lift<'_>>) {
        let nodes = rows::<32>(self.nodes);
        let incidence = rows::<4>(self.incidence);
        let faces = rows::<12>(self.triangles);
        let owner = rows::<4>(self.node_of_vertex);
        let members = rows::<4>(self.members);
        if nodes.is_empty()
            || nodes.len() > out.len().min(512_000)
            || faces.len() > incidence.len()
            || incidence.len() > 3_000_000
            || owner.len() != out.len()
            || members.is_empty()
        {
            return;
        }
        let incident = |id: usize| span(incidence, &nodes[id], 1, 128).iter().map(|x| u32::from_le_bytes(*x) as usize);
        let mut touched = vec![false; nodes.len()];
        let first: Vec<_> = nodes
            .iter()
            .map(|node| {
                let v = word(node, 0) as usize;
                if v < out.len() { sub(out[v], snapshot[v]) } else { ZERO }
            })
            .collect();
        let mut shifts = first.clone();
        let mut active: Vec<usize> = (0..nodes.len()).filter(|&i| first[i] != ZERO).collect();
        let mut votes = vec![None; faces.len()];
        let mut checked = vec![0u8; faces.len()];
        let mut scheduled = vec![0u8; nodes.len()];
        let mut pending = Vec::new();
        for step in 1..=32 {
            if active.is_empty() {
                break;
            }
            // Votes use the previous iteration's displacements. Only faces touching a moved node
            // need recomputing. The other votes remain valid for later iterations.
            for id in active.drain(..) {
                for f in incident(id) {
                    if f >= faces.len() || checked[f] == step {
                        continue;
                    }
                    checked[f] = step;
                    let tri = triple(&faces[f]);
                    if tri.iter().any(|&v| v >= out.len()) {
                        continue;
                    }
                    let ids = tri.map(|v| u32::from_le_bytes(owner[v]) as usize);
                    let old = votes[f];
                    let new = vote(tri.map(|v| snapshot[v]), ids.map(|i| shifts.get(i).copied().unwrap_or(ZERO)));
                    if old.is_none() && new.is_none() {
                        continue;
                    }
                    votes[f] = new;
                    for i in ids {
                        if i < nodes.len() && scheduled[i] != step {
                            scheduled[i] = step;
                            pending.push(i);
                        }
                    }
                }
            }
            for i in pending.drain(..) {
                let mut total = ZERO;
                let mut count = 0;
                for mean in incident(i).filter_map(|f| votes.get(f).copied().flatten()) {
                    total = add(total, mean);
                    count += 1;
                }
                if count == 0 {
                    continue;
                }
                let d = mix(shifts[i], mul(total, 1. / count as f32), 0.5);
                let next = constrain(d, first[i], word(&nodes[i], 5));
                touched[i] = true;
                if next != shifts[i] && valid(next) {
                    shifts[i] = next;
                    active.push(i);
                }
            }
        }
        if let Some(mut lift) = contacts {
            // Every contact reads the same unfolded positions. A lift must neither change
            // another node's contact nor feed back into the smoothing constraints.
            let after: Vec<_> = snapshot
                .iter()
                .zip(owner)
                .map(|(&p, id)| {
                    let node = u32::from_le_bytes(*id) as usize;
                    add(p, shifts.get(node).copied().unwrap_or(ZERO))
                })
                .collect();
            for (i, node) in nodes.iter().enumerate() {
                let extra = lift.offset(node, &after, incidence, faces);
                if touched[i] || dot(extra, extra) >= 1e-16 {
                    shifts[i] = add(shifts[i], extra);
                    touched[i] = true;
                }
            }
        }
        for (i, node) in nodes.iter().enumerate().filter(|(i, _)| touched[*i]) {
            for m in span(members, node, 3, 128) {
                let v = u32::from_le_bytes(*m) as usize;
                if v < out.len() && u32::from_le_bytes(owner[v]) as usize == i {
                    let pos = add(snapshot[v], shifts[i]);
                    if valid(pos) {
                        out[v] = pos;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn words(data: &[u32]) -> Vec<u8> {
        data.iter().flat_map(|v| v.to_le_bytes()).collect()
    }
    const FLAT: [V; 3] = [ZERO, [1., 0., 0.], [0., 1., 0.]];

    #[test]
    fn a_surface_offset_rotates_but_a_translation_does_not() {
        let now = [ZERO, [1., 0., 0.], [0., 0., 1.]];
        let row = |mode: f32, id| {
            words(&[
                0,
                1,
                2,
                mode.to_bits(),
                1f32.to_bits(),
                0,
                0,
                id,
                0,
                0,
                1f32.to_bits(),
                0,
                0,
                0,
                1f32.to_bits(),
                0,
            ])
        };
        let mut out = [ZERO; 3];
        follow(&mut out, &now, &FLAT, &[row(1., 0), row(1.5, 0), row(2., 0)].concat(), 0.5);
        assert_eq!(out, [[0., -0.5, 0.], [0., -0.25, 0.25], [0., 0., 0.5]]);
        let mut combined = [now[0], now[1], now[2], ZERO];
        follow_indexed(&mut combined, &FLAT, &row(1., 3));
        assert_eq!(combined[3], [0., -1., 0.]);
    }

    #[test]
    fn followers_keep_thickness_and_hidden_faces_alone_cannot_push() {
        let faces = words(&[0, 1, 2]);
        let controls = words(&[0, 0, 1, 0, 1, 1, 1, 0, 2, 2, 1, 0]);
        let n = normals(&FLAT, &faces, &controls, &words(&[0, 1, 2]));
        assert_eq!(n, [[0., 0., 1.]; 3]);
        let gap = 0.002f32.to_bits();
        let push = words(&[0, 0, 1, gap, 0, 0, 0, 0, 1, 0, 1, gap, 0, 0, 0, 0, 2, 1, 1, gap, 2, 0, 0, 0]);
        let mut out = [[0.2, 0.3, -0.008], [0.2, 0.3, -0.012], [0.2, 0.3, -0.006]];
        clearance(&mut out, &FLAT, &n, &faces, &push, &words(&[1 << 31, 0]), None);
        assert!((out[0][2] - 0.002).abs() < 1e-6 && (out[1][2] + 0.002).abs() < 1e-6);
        assert_eq!(out[2][2], -0.006);
    }

    #[test]
    fn unfolding_preserves_the_push_and_caps_tight_neighbours() {
        let nodes = words(&[0, 0, 1, 0, 1, 1, 0, 0, 1, 1, 1, 1, 1, 2, 0, 0, 2, 2, 1, 2, 1, 0, 0, 0]);
        let tri = words(&[0, 1, 2]);
        let links = words(&[0, 0, 0]);
        let graph = Unfold {
            lift: false,
            nodes: &nodes,
            incidence: &links,
            triangles: &tri,
            node_of_vertex: &tri,
            members: &tri,
        };
        let mut out = FLAT;
        out[0][2] = 2.;
        graph.apply(&mut out, &FLAT, None);
        assert_eq!(out[0][2], 2.);
        assert!((out[1][2] - 0.001).abs() < 1e-6);
        assert!(out[2][2] > 0.1);
    }

    #[test]
    fn a_visible_edge_can_lift_the_cloth_even_when_all_vertices_clear() {
        let test = |lift: bool, offset: f32| {
            let mut out = FLAT;
            let body = [[0.2 + offset, 0.2, 0.001], [0.5 + offset, 0.2, 0.001], [0.2 + offset, 0.5, 0.001]];
            let tri = words(&[0, 1, 2]);
            let nodes = words(&[0, 0, 1, 0, 1, 1, 0, 0]);
            let links = words(&[0]);
            let map = words(&[0, u32::MAX, u32::MAX]);
            let graph = Unfold {
                lift,
                nodes: &nodes,
                incidence: &links,
                triangles: &tri,
                node_of_vertex: &map,
                members: &links,
            };
            let ctrl = words(&[0, 0, 1, 0, 0, 0, 0, 0]);
            // At vertex zero the nearest visible point is well to its right. Its normal
            // already places the vertex outside. Only the triangle interior can trigger lift.
            let normals = [[-1., 0., 0.]; 3];
            clearance(&mut out, &body, &normals, &tri, &ctrl, &words(&[1 << 31]), Some(graph));
            out
        };
        assert_eq!(test(false, 0.), FLAT);
        assert_eq!(test(true, 1.), FLAT);
        let raised = test(true, 0.);
        assert!((raised[0][2] - 0.00118 * 0.6 / 0.44).abs() < 1e-7);
        assert_eq!(&raised[1..], &FLAT[1..]);
    }
}
