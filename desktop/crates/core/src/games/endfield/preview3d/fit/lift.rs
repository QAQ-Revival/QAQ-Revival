//! A chord of the garment can still cut through the body when all its vertices clear the skin.
//! Use the final unfolded positions for every triangle, before applying any of these extra lifts.
use super::{Surface, V, ZERO, add, cross, dot, mul, span, sub, triple, word};

struct Candidate {
    points: [V; 3],
    low: V,
    high: V,
    layer: bool,
}

impl Candidate {
    fn new(points: [V; 3], layer: bool) -> Self {
        let [a, b, c] = points;
        let low = [0, 1, 2].map(|k| a[k].min(b[k]).min(c[k]));
        let high = [0, 1, 2].map(|k| a[k].max(b[k]).max(c[k]));
        Self { points, low, high, layer }
    }
}

/// Clip a skin edge to the prism of the cloth triangle. The signed height is linear
/// along the edge, so its maximum lies at one of the two clipped ends.
fn edge(a: V, b: V, ha: f32, hb: f32, corner: usize) -> f32 {
    let delta = sub(b, a);
    let (mut lo, mut hi) = (0f32, 1f32);
    for k in 0..3 {
        if a[k].max(b[k]) < -1e-5 {
            return 0.;
        }
        if delta[k] >= 1e-9 {
            lo = lo.max(-a[k] / delta[k]);
        } else if delta[k] <= -1e-9 {
            hi = hi.min(-a[k] / delta[k]);
        }
    }
    if lo > hi + 1e-5 {
        return 0.;
    }
    let t = if hb > ha { hi } else { lo };
    let height = ha + (hb - ha) * t;
    if !(-0.00018..=0.004).contains(&height) {
        return 0.;
    }
    let w = add(a, mul(delta, t)).map(|v| v.clamp(0., 1.));
    (height + 0.00018) * w[corner] / dot(w, w).max(0.33333)
}

fn contact([a, b, c]: [V; 3], rep: V, nearby: &[Candidate], paired: bool, shortest: &mut f32) -> V {
    let d = [a, b, c].map(|v| {
        let e = sub(v, rep);
        dot(e, e)
    });
    let corner = if d[0] <= d[1].min(d[2]) {
        0
    } else if d[1] <= d[2] {
        1
    } else {
        2
    };
    if d[corner] > 1e-8 {
        return ZERO;
    }
    let (e, g) = (sub(b, a), sub(c, a));
    let axis = cross(e, g);
    let area = dot(axis, axis);
    if area < 1e-18 {
        return ZERO;
    }
    let bc = sub(g, e);
    let longest = dot(e, e).max(dot(g, g)).max(dot(bc, bc)).sqrt();
    *shortest = shortest.min(area.sqrt() / longest);
    if !paired && longest < 0.003 {
        return ZERO;
    }
    let n = mul(axis, area.sqrt().recip());
    let x = mul(cross(g, axis), area.recip());
    let y = mul(cross(axis, e), area.recip());
    let low = [0, 1, 2].map(|i| a[i].min(b[i]).min(c[i]) - 0.0042);
    let high = [0, 1, 2].map(|i| a[i].max(b[i]).max(c[i]) + 0.0042);
    let mut amount = 0f32;
    for face in nearby {
        if (0..3).any(|i| face.low[i] > high[i] || face.high[i] < low[i]) {
            continue;
        }
        let p = face.points.map(|v| sub(v, a));
        let [h0, h1, h2] = p.map(|v| dot(v, n));
        if h0.max(h1).max(h2) < -0.00018 || h0.min(h1).min(h2) > 0.004 {
            continue;
        }
        let sn = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        let proj = dot(n, sn);
        let limit = if face.layer { 0.49 } else { 0.25 };
        if proj <= 0. || proj * proj < limit * dot(sn, sn) {
            continue;
        }
        let [u, v, w] = p.map(|pos| {
            let (s, t) = (dot(pos, x), dot(pos, y));
            [1. - s - t, s, t]
        });
        if (0..3).any(|i| u[i].max(v[i]).max(w[i]) < -1e-5) {
            continue;
        }
        let mut local = edge(u, v, h0, h1, corner).max(edge(v, w, h1, h2, corner)).max(edge(w, u, h2, h0, corner));
        if face.layer {
            // An outer triangle can fit wholly inside a larger inner triangle, touching no edge.
            let base = sub(rep, a);
            let d = dot(sub(p[0], base), sn) / proj;
            if d > -0.00018 && d < 0.0035 {
                let hit = add(base, mul(n, d));
                if (0..3).all(|k| dot(cross(sub(p[(k + 1) % 3], p[k]), sub(hit, p[k])), sn) >= 0.) {
                    local = local.max(d + 0.00018);
                }
            }
            local = local.min(0.00175);
        }
        amount = amount.max(local);
    }
    mul(n, amount)
}

pub(super) struct Lift<'a> {
    surface: Surface<'a>,
    controls: &'a [[u8; 32]],
    candidates: &'a [[u8; 4]],
    nearby: Vec<Candidate>,
    remaining: usize,
}

impl<'a> Lift<'a> {
    pub(super) fn new(surface: Surface<'a>, controls: &'a [[u8; 32]], candidates: &'a [[u8; 4]]) -> Self {
        Self { surface, controls, candidates, nearby: Vec::new(), remaining: 16_000_000 }
    }

    pub(super) fn offset(&mut self, node: &[u8; 32], after: &[V], incidence: &[[u8; 4]], faces: &[[u8; 12]]) -> V {
        let rep = word(node, 0);
        let flags = word(node, 5);
        if flags & 1 == 0 || rep as usize >= after.len() {
            return ZERO;
        }
        // Only an outer control's own node can contribute, never its lining or its followers.
        let i = self.controls.partition_point(|c| word(c, 0) < rep);
        let Some(c) = self.controls.get(i) else { return ZERO };
        if word(c, 0) != rep || word(c, 4) != rep {
            return ZERO;
        }
        let candidates = span(self.candidates, c, 1, 1024);
        let incident = span(incidence, node, 1, 128);
        if candidates.len() != word(c, 2) as usize {
            return ZERO;
        }
        // The last two words of a paired node describe a patch of inner garment triangles.
        // These are literal vertex triples appended after the normal triangle IDs.
        let start = word(node, 6) as usize;
        let count = word(node, 7) as usize;
        let patch =
            if count <= 128 { incidence.get(start..start.saturating_add(3 * count)).unwrap_or_default() } else { &[] };
        let work = incident.len() * (candidates.len() + patch.len() / 3);
        if work == 0 || work > self.remaining {
            return ZERO;
        }
        self.remaining -= work;
        // Each adjacent cloth face uses the same small set of visible skin candidates.
        self.nearby.clear();
        for item in candidates {
            let code = u32::from_le_bytes(*item);
            if code >> 31 == 0 {
                continue;
            }
            let Some(face) = self.surface.faces.get((code & 0x7fff_ffff) as usize) else { continue };
            let ids = triple(face);
            if ids.iter().any(|&v| v >= self.surface.body.len()) {
                continue;
            }
            self.nearby.push(Candidate::new(ids.map(|v| self.surface.body[v]), false));
        }
        for triple in patch.as_chunks::<3>().0 {
            let ids = triple.map(|x| u32::from_le_bytes(x) as usize);
            if ids.iter().all(|&v| v < after.len()) {
                self.nearby.push(Candidate::new(ids.map(|v| after[v]), true));
            }
        }
        if self.nearby.is_empty() {
            return ZERO;
        }
        let mut sum = ZERO;
        let mut peak2 = 0f32;
        let mut shortest = 1f32;
        for item in incident {
            let Some(face) = faces.get(u32::from_le_bytes(*item) as usize) else { continue };
            let ids = triple(face);
            if ids.iter().any(|&v| v >= after.len()) {
                continue;
            }
            let v =
                contact(ids.map(|id| after[id]), after[rep as usize], &self.nearby, !patch.is_empty(), &mut shortest);
            sum = add(sum, v);
            peak2 = peak2.max(dot(v, v));
        }
        let len2 = dot(sum, sum);
        let cap = if flags & 2 != 0 { 0.00085f32 } else { 0.0025 };
        let cap = cap.min(0.31 * shortest);
        if len2 > 1e-14 { mul(sum, peak2.sqrt().min(cap) / len2.sqrt()) } else { ZERO }
    }
}
