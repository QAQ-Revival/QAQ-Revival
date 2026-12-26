//! Dense shape tables store one run of float4 differences per vertex. Keep only
//! the five body controls and the neutral correction, without the frame channel.

use std::path::{Path, PathBuf};

#[derive(Debug)]
pub(super) struct Dense {
    bias: [f32; 5],
    rows: Vec<[[f32; 3]; 6]>,
    surface_only: Option<Vec<u8>>,
}

fn numbered(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The reader accepts declared files of this Mod only. Hash-named meshes need
/// an explicit pairing from ResourceBaseN and ResourceDeltasN.
fn companion(base: &Path, stem: &str) -> Option<PathBuf> {
    let dir = base.parent()?;
    if let Some(id) = stem.strip_suffix("_vb0").filter(|id| numbered(id, "component")) {
        let outer = dir.parent()?;
        if outer.file_name()?.eq_ignore_ascii_case("Target") {
            return Some(dir.join(format!("{id}_ShapeDeltas.buf")));
        }
        return Some(outer.join("buffers").join(format!("{id}Morphs.buf")));
    }
    if let Some(id) = stem.strip_suffix("position").filter(|id| numbered(id, "c")) {
        return Some(dir.join(format!("{id}ShapeDeltas.buf")));
    }
    if stem == "bodybase" {
        return Some(dir.join("BodyDeltas.buf"));
    }
    if stem == "bodyposition" {
        return Some(dir.join("BodyMorphs.buf"));
    }
    if !dir.file_name()?.eq_ignore_ascii_case("buffers") {
        return None;
    }
    if numbered(stem, "base") {
        return Some(dir.join(format!("Morphs{}.buf", &stem[4..])));
    }
    Some(dir.join(format!("{}Morphs.buf", stem.strip_suffix("base")?)))
}

impl Dense {
    pub(super) fn new(
        base: &Path,
        count: usize,
        read: &mut impl FnMut(&Path) -> Option<Vec<u8>>,
        bias: [f32; 5],
        morph: Option<&Path>,
    ) -> Option<Self> {
        let stem = base.file_stem()?.to_str()?.to_ascii_lowercase();
        let mut file = morph.map(Path::to_owned).or_else(|| companion(base, &stem))?;
        let data = read(&file).or_else(|| {
            if morph.is_some() || !numbered(&stem, "base") {
                return None;
            }
            file.set_file_name(format!("Morph{}.buf", &stem[4..]));
            read(&file)
        })?;
        let bytes_per_key = count.checked_mul(16)?;
        let keys = data.len().checked_div(bytes_per_key)?;
        if data.len() % bytes_per_key != 0 {
            return None;
        }
        let name = file.file_stem()?.to_str()?.to_ascii_lowercase();
        let mut skip = None;
        let mut origin = [0.; 5];
        let mut neutral = None;
        let mut columns = [0, 1, 2, 3, 4];
        match keys {
            7 if name.ends_with("_shapedeltas") => {
                let id = stem.strip_suffix("_vb0")?;
                let mask = read(&file.with_file_name(format!("{id}_SurfaceOnly.buf")))?;
                if mask.len() != count * 4 {
                    return None;
                }
                skip = Some(mask);
                origin = bias;
            }
            9 if name.ends_with("shapedeltas") => origin = bias,
            // The flat-chest column precedes the leg key in this export.
            8 if numbered(&name, "morph") && stem.ends_with("-position") => {
                columns = [0, 1, 3, 4, 5];
                neutral = Some(7);
            }
            // Garments with an extra leading correction use the same basis as
            // the component meshes. A bare Base + Morphs pair is ambiguous at 12.
            10 | 12
                if name.ends_with("morphs")
                    && (numbered(stem.trim_end_matches("_vb0"), "component")
                        || stem.ends_with("_base")
                        || matches!(stem.as_str(), "tbase" | "pbase")) =>
            {
                columns = [1, 2, 3, 4, 5];
                neutral = Some(0);
            }
            18 if name.ends_with("morphs") => origin[0] = 0.3,
            8 if name.ends_with("morphs")
                && (stem.ends_with("_base") || base.parent()?.parent()?.file_name()?.eq_ignore_ascii_case("Body")) => {}
            9 if name == "morphs" || numbered(&name, "morphs") => {}
            11 if numbered(&name, "morph") || name == "bodydeltas" || name == "morphs" => {}
            12 if name == "bodymorphs" => {}
            _ => return None,
        }
        let stride = 16 * keys;
        let mut rows = Vec::with_capacity(count);
        for (i, row) in data.chunks_exact(stride).enumerate() {
            let mut values = [[0.; 3]; 6];
            if !skip.as_ref().is_some_and(|mask| mask[i * 4..i * 4 + 4] != [0; 4]) {
                for (value, column) in values.iter_mut().zip(columns.into_iter().chain(neutral)) {
                    let start = column * 16;
                    for (component, bytes) in value.iter_mut().zip(row[start..].chunks_exact(4)) {
                        *component = f32::from_le_bytes(bytes.try_into().ok()?);
                        if !component.is_finite() || component.abs() > 1e6 {
                            return None;
                        }
                    }
                }
            }
            rows.push(values);
        }
        Some(Self { bias: origin, rows, surface_only: skip })
    }

    /// The keys pass starts from its immutable base, not the output of the surface pass.
    /// Only the explicitly skipped vertices retain their surface binding.
    pub(super) fn filter_surface(&self, surface: &mut [u8]) {
        if let Some(mask) = &self.surface_only {
            for (control, skip) in surface.chunks_exact_mut(64).zip(mask.chunks_exact(4)) {
                if skip == [0; 4] {
                    control[12..16].fill(0);
                }
            }
        }
    }

    pub(super) fn apply(&self, vertices: &mut [[f32; 3]], w: [f32; 5]) {
        let weights = [0, 1, 2, 3, 4].map(|i| w[i] - self.bias[i]);
        for (vertex, row) in vertices.iter_mut().zip(&self.rows) {
            for axis in 0..3 {
                let mut p = vertex[axis] + row[5][axis];
                for (delta, weight) in row.iter().zip(weights) {
                    p += delta[axis] * weight;
                }
                vertex[axis] = p;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_keys_skip_surface_vertices_and_subtract_the_reference() {
        let base = Path::new("Target/Meshes/Component3_VB0.buf");
        let mut table = vec![0; 2 * 7 * 16];
        for row in table.chunks_exact_mut(7 * 16) {
            row[..4].copy_from_slice(&2f32.to_le_bytes());
            row[68..72].copy_from_slice(&4f32.to_le_bytes());
        }
        let read = &mut |path: &Path| match path.file_name()?.to_str()?.to_ascii_lowercase().as_str() {
            "component3_shapedeltas.buf" => Some(table.clone()),
            "component3_surfaceonly.buf" => Some(vec![0, 0, 0, 0, 1, 0, 0, 0]),
            _ => None,
        };
        let dense = Dense::new(base, 2, read, [0.5; 5], None).unwrap();
        let mut surface = [1u8; 128];
        dense.filter_surface(&mut surface);
        assert_eq!(&surface[12..16], &[0; 4]);
        assert_eq!(&surface[76..80], &[1; 4]);
        let mut vertices = [[1.; 3]; 2];
        dense.apply(&mut vertices, [1.; 5]);
        assert_eq!(vertices, [[2., 3., 1.], [1., 1., 1.]]);
    }

    #[test]
    fn a_component_has_a_neutral_offset_before_its_body_keys() {
        let base = Path::new("Actor/Meshes/Component3_VB0.buf");
        let mut bytes = vec![0; 10 * 16];
        bytes[..4].copy_from_slice(&1f32.to_le_bytes());
        bytes[16..20].copy_from_slice(&2f32.to_le_bytes());
        let dense = Dense::new(base, 1, &mut |_| Some(bytes.clone()), [0.; 5], None).unwrap();
        let mut vertex = [[0.; 3]];
        dense.apply(&mut vertex, [0.25; 5]);
        assert_eq!(vertex[0], [1.5, 0., 0.]);
        bytes.pop();
        assert!(Dense::new(base, 1, &mut |_| Some(bytes.clone()), [0.; 5], None).is_none());
    }
}
