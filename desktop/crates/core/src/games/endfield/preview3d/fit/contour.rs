//! The same leg contour is applied to skin and fitted clothing, after the shape keys.
//! Only the numerical tables and coefficients of the known landmark formula are read.

use std::f32::consts::SQRT_2;

#[derive(Debug)]
pub(super) struct Contour {
    reference: Vec<(f32, [f32; 2])>,
    // Each landmark has bilinear coefficients for height, centre x/y and width x/y.
    changes: Vec<[[f32; 3]; 5]>,
    taper: Vec<[f32; 2]>,
    offset: [f32; 2],
    neutral: f32,
    strength: f32,
    stretch: f32,
    bounds: [f32; 4],
    height: [f32; 4],
    fade_x: [f32; 2],
    fade_y: [f32; 2],
    radial: bool,
    center_x: [f32; 4],
    center_y: [f32; 4],
    knee: [f32; 3],
    calf: [f32; 2],
    ankle: [f32; 2],
    upper: [f32; 2],
    pelvis: [f32; 4],
    slim: [f32; 2],
    sagittal: [f32; 2],
    scale_x: [f32; 5],
    scale_y: [f32; 5],
    shift_x: [f32; 2],
    shift_y: [f32; 3],
    medial: [f32; 2],
    inner: [f32; 2],
}

fn number(text: &str) -> Option<f32> {
    text.parse::<f32>().ok().filter(|n| n.abs() <= 4.)
}

/// Each # is one signed literal. Everything separating the literals must match.
fn constants<const N: usize>(text: &str, pattern: &str) -> Option<[f32; N]> {
    let mut pieces = pattern.split('#');
    let mut tail = text.split_once(pieces.next()?)?.1;
    let mut values = [0.; N];
    for value in &mut values {
        let (literal, rest) = tail.split_once(pieces.next()?)?;
        *value = number(literal)?;
        tail = rest;
    }
    Some(values)
}

impl Contour {
    pub(super) fn parse(text: &str) -> Option<Self> {
        let source: String =
            text.lines().flat_map(|line| line.split("//").next().unwrap_or("").split_whitespace()).collect();
        let s = source.as_str();
        if !s.contains("floatzr=z-knot(z,zk,dz);")
            || !s.contains("o.x+=envelope*((p.x-side*cx)*sx+side*shift+side*medial*inner);")
        {
            return None;
        }
        let n = s.split_once("floatZREF[")?.1.split_once(']')?.0.parse::<usize>().ok()?;
        if !(2..=32).contains(&n) {
            return None;
        }
        let table = |name: &str| {
            let start = format!("staticconstfloat{name}[{n}]={{");
            let row = s.split_once(&start)?.1.split_once("};")?.0;
            let values: Vec<_> = row.split(',').take(n + 1).map(number).collect::<Option<_>>()?;
            (values.len() == n).then_some(values)
        };
        let (z, wx, wy) = (table("ZREF")?, table("W0X")?, table("W0Y")?);
        if !z.windows(2).all(|pair| pair[0] < pair[1]) || wx.iter().chain(&wy).any(|w| *w <= 0.) {
            return None;
        }
        let (tx, ty) = (table("TRX")?, table("TRY")?);
        let mut changes = vec![[[0.; 3]; 5]; n];
        for (axis, prefix) in ["Z", "CX", "CY", "WX", "WY"].iter().enumerate() {
            for j in 0..3 {
                let column = table(&format!("{prefix}{}", j + 1))?;
                for (knot, value) in changes.iter_mut().zip(column) {
                    knot[axis][j] = value;
                }
            }
        }
        let radial = s.contains("floatwxr=");
        if radial && !s.contains("envelope*=1-smoothRange(1.6,2.8,sqrt(ex*ex+ey*ey));") {
            return None;
        }
        let last = s.split_once("o.y+=envelope*((p.y-cy)*sy+")?.1;
        let [calf, knee] = constants(last, "(sL*(#*calf#*knee*sagittalMask)")?;
        let [slim] = constants(last, "sU*#*upperSlim*sagittalMask)*Ry);")?;
        Some(Self {
            reference: (0..n).map(|i| (z[i], [wx[i], wy[i]])).collect(),
            changes,
            taper: (0..n).map(|i| [tx[i], ty[i]]).collect(),
            offset: constants(s, "floata=T#,b=X#,ab=a*b;")?,
            neutral: constants::<1>(s, "staticconstfloatTP=#;")?[0],
            strength: constants::<1>(s, "staticconstfloatL0=#;")?[0],
            stretch: constants::<1>(s, "staticconstfloatKS=#;")?[0],
            bounds: constants(s, "if(p.z<=#||p.z>=#||abs(p.x)>=#||abs(p.y)>=#)")?,
            height: constants(s, "floatenvelope=smoothRange(#,#,zr)*(1-smoothRange(#,#,zr));")?,
            fade_x: constants(s, "envelope*=1-smoothRange(#,#,abs(p.x));")?,
            fade_y: constants(s, "abs(p.x));envelope*=1-smoothRange(#,#,abs(p.y));")?,
            radial,
            center_x: constants(s, "floatcx=#+#*smoothRange(#,#,zr)+Dcx;")?,
            center_y: constants(s, "floatcy=#-#*smoothRange(#,#,zr)+Dcy;")?,
            knee: constants(s, "floatkneeSigma=zr<#?#:#*(1+KS*saturate(T));")?,
            calf: constants(s, "floatcalf=exp(-pow((zr-#)/#,2));")?,
            ankle: constants(s, "floatankle=exp(-pow((zr-#)/#,2));")?,
            upper: constants(s, "floatupper=exp(-pow((zr-#)/#,2));")?,
            pelvis: constants(s, "floatpelvisMask=1-smoothRange(#,#,zr)*(1-smoothRange(#,#,abs(p.x)));")?,
            slim: constants(s, "floatupperSlim=upper*smoothRange(#,#,zr)*pelvisMask;")?,
            sagittal: constants(s, "floatsagittalMask=1-smoothRange(#,#,zr);")?,
            scale_x: constants(s, "floatsx=sL*(#*knee#*calf#*ankle#*upper)-sU*#*upperSlim;")?,
            scale_y: constants(s, "floatsy=sL*(#*knee#*calf#*ankle#*knee*sagittalMask)-sU*#*upperSlim;")?,
            shift_x: constants(s, "floatshift=sL*(#*knee#*calf)*Rx;")?,
            shift_y: [calf, knee, if last.contains(")+sU*") { -slim } else { slim }],
            medial: constants(s, "floatmedial=1-smoothRange(#,#,axr);")?,
            inner: constants(s, "floatinner=sL*(#*knee#*calf)*Rx;")?,
        })
    }

    pub(super) fn apply(&self, positions: &mut [[f32; 3]], thigh: f32, waist: f32) {
        let (a, b) = (thigh + self.offset[0], waist + self.offset[1]);
        let mut curve = Vec::with_capacity(self.reference.len());
        for (i, &(z, [wx, wy])) in self.reference.iter().enumerate() {
            let [dz, dx, dy, dw, dh] = self.changes[i].map(|[u, v, w]| u * a + v * b + w * (a * b));
            let [tx, ty] = self.taper[i].map(|k| k * (thigh - self.neutral));
            curve.push((z + dz, [dz, dx, dy, 1. + dw / wx, 1. + dh / wy, tx, ty]));
        }
        if !curve.windows(2).all(|p| p[0].0 < p[1].0) {
            return;
        }
        let strength = self.strength + (1. - self.strength) * waist.clamp(0., 1.);
        let slim = smooth([0., 1.], -thigh / 0.2);
        let [low, high, xmax, ymax] = self.bounds;
        let [foot, ankle, hip, top] = self.height;
        let [kx, lower, upper] = self.knee;
        let upper = upper * (1. + self.stretch * thigh.clamp(0., 1.));
        for p in positions {
            let [x, y, z] = *p;
            if z <= low || z >= high || x.abs() >= xmax || y.abs() >= ymax {
                continue;
            }
            let [dz, dx, dy, rx, ry, tx, ty] = sample(&curve, z);
            let zr = z - dz;
            if zr <= foot || zr >= top || rx <= 0. || ry <= 0. {
                continue;
            }
            let [base, delta, from, to] = self.center_x;
            let cx = base + delta * smooth([from, to], zr) + dx;
            let [base, delta, from, to] = self.center_y;
            let cy = base - delta * smooth([from, to], zr) + dy;
            let mut weight = smooth([foot, ankle], zr)
                * (1. - smooth([hip, top], zr))
                * (1. - smooth(self.fade_x, x.abs()))
                * (1. - smooth(self.fade_y, y.abs()));
            if self.radial {
                // Loose garments outside the skin's ellipse keep their silhouette.
                let [wx, wy] = sample(&self.reference, zr);
                let ex = (x.abs() - cx) / (SQRT_2 * wx * rx);
                let ey = (y - cy) / (SQRT_2 * wy * ry);
                weight *= 1. - smooth([1.6, 2.8], (ex * ex + ey * ey).sqrt());
            }
            if weight == 0. {
                continue;
            }
            let bell = |[center, width]: [f32; 2]| (-((zr - center) / width).powi(2)).exp();
            let knee = bell([kx, if zr < kx { lower } else { upper }]);
            let (calf, ankle, thigh) = (bell(self.calf), bell(self.ankle), bell(self.upper));
            let [p0, p1, x0, x1] = self.pelvis;
            let pelvis = 1. - smooth([p0, p1], zr) * (1. - smooth([x0, x1], x.abs()));
            let narrow = slim * thigh * smooth(self.slim, zr) * pelvis;
            let sagittal = 1. - smooth(self.sagittal, zr);
            let side = x / (x * x + x0 * x0).sqrt();
            let scale = |[k, c, a, u, s]: [f32; 5], last: f32| {
                strength * (k * knee + c * calf + a * ankle + u * last) - s * narrow
            };
            let sx = scale(self.scale_x, thigh) + tx;
            let sy = scale(self.scale_y, knee * sagittal) + ty;
            let medial = 1. - smooth(self.medial, (cx - dx) + (x.abs() - cx) / rx);
            let shift = |[k, c]: [f32; 2]| strength * (k * knee + c * calf) * rx;
            let [c, k, u] = self.shift_y;
            let fy = (strength * (c * calf + k * knee * sagittal) - u * narrow * sagittal) * ry;
            let ox =
                x + weight * ((x - side * cx) * sx + side * shift(self.shift_x) + side * medial * shift(self.inner));
            let oy = y + weight * ((y - cy) * sy + fy);
            if ox.is_finite() && oy.is_finite() {
                *p = [ox, oy, z];
            }
        }
    }
}

fn smooth([start, end]: [f32; 2], x: f32) -> f32 {
    let t = ((x - start) / (end - start)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn sample<const N: usize>(curve: &[(f32, [f32; N])], z: f32) -> [f32; N] {
    let i = curve.partition_point(|p| p.0 <= z);
    if i == 0 || i == curve.len() {
        return curve[i.saturating_sub(1)].1;
    }
    let (lo, a) = curve[i - 1];
    let (hi, b) = curve[i];
    let t = smooth([lo, hi], z);
    std::array::from_fn(|j| a[j] + (b[j] - a[j]) * t)
}
