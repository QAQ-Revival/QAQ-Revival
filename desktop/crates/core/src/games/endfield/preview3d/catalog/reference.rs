//! Optional, installation-local preview assets. A native draw only names a game buffer, so the
//! package by itself cannot supply its vertices. An index outside the Mod maps exact draw signatures
//! to local replacement data. Never resolve paths supplied by a Mod against this folder.

use super::*;

#[derive(Deserialize)]
struct Set {
    requires: Vec<String>,
    parts: BTreeMap<String, String>,
    #[serde(default)]
    shadows: Vec<String>,
}

struct Entry {
    native: bool,
    component: Option<u32>,
}

fn entry(section: &Section) -> Option<(String, Entry)> {
    let name = section.name.to_ascii_lowercase();
    if !name.starts_with("textureoverride") {
        return None;
    }
    let value = |field| section.commands.iter().rev().find(|c| c.field == field).map(|c| c.value.as_str());
    let hash = value(Field::Hash)?.to_ascii_lowercase();
    if hash.len() != 8 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let count: u32 = value(Field::IndexCount)?.parse().ok()?;
    let component = name.rsplit_once("component").and_then(|(_, n)| n.parse().ok());
    let native = value(Field::Native) == Some("1");
    Some((format!("{hash}-{count}"), Entry { native, component }))
}

pub(super) fn supplement(scripts: &[Script], models: &mut [Model]) {
    let root = paths::resources_dir().join("preview3d/efmr");
    let index = root.join("index.json");
    if !index.is_file() {
        return;
    }
    let Some(draws) = models.first_mut().and_then(|m| m.levels.get_mut(&0)) else { return };
    let entries = scripts.iter().flat_map(|s| s.sections.iter()).filter_map(entry).collect();
    add(&root, entries, draws);
}

fn add(root: &Path, entries: HashMap<String, Entry>, draws: &mut Vec<Arc<Draw>>) {
    let index = root.join("index.json");
    let Some(sets) = safe_file(root, &index)
        .ok()
        .and_then(|file| fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice::<Vec<Set>>(&bytes).ok())
    else {
        return;
    };
    let Some(set) =
        sets.into_iter().find(|s| !s.requires.is_empty() && s.requires.iter().all(|k| entries.contains_key(k)))
    else {
        return;
    };
    // Hair and eyelid shadow meshes need the game's shadow pass. They are not opaque surfaces.
    for key in set.shadows {
        if let Some(entry) = entries.get(&key) {
            draws.retain(|draw| {
                let index = label(draw.index.path()).to_ascii_lowercase();
                draw.diffuse.is_some()
                    || !(index == format!("{key}-0-index")
                        || entry.component.is_some_and(|n| index == format!("component{n}_ib")))
            });
        }
    }
    let directory = Arc::new(root.to_owned());
    for (key, title) in set.parts {
        let Some(entry) = entries.get(&key) else { continue };
        let folder = root.join(&key);
        let file = |name: &str, stride: Option<u32>| {
            let path = folder.join(name);
            path.is_file().then(|| {
                Arc::new(Resource {
                    name: title.clone(),
                    file: Some(path),
                    preview_root: Some(directory.clone()),
                    stride,
                    format: None,
                })
            })
        };
        let diffuse = ["diffuse.dds", "diffuse.png", "face.dds", "iris.dds", "hair.dds"]
            .into_iter()
            .find_map(|name| file(name, None));
        if !entry.native {
            // Re-exported parts can use a new topology. Only fill in their unbound map.
            let original = format!("{key}-0-index");
            for draw in draws.iter_mut().filter(|d| d.diffuse.is_none()) {
                let index = label(draw.index.path()).to_ascii_lowercase();
                let outfit = entry.component.is_some_and(|n| {
                    index == format!("index{n}") && draw.index.path().ancestors().any(|p| p.ends_with("NativeOutfit"))
                });
                if index == original || outfit {
                    Arc::make_mut(draw).diffuse = diffuse.clone();
                }
            }
            continue;
        }
        let (Some(position), Some(index), Some(uv)) =
            (file("position.buf", Some(12)), file("index.ib", Some(4)), file("uv.buf", Some(8)))
        else {
            continue;
        };
        draws.push(Arc::new(Draw {
            index,
            position,
            uv: Some(uv),
            diffuse,
            normal: file("normal.dds", None),
            cutout: None,
            mask: None,
            mask_channel: 3,
            mask_inverted: false,
            opacity: 1.,
            shapes: Vec::new(),
            count: None,
            first: 0,
            base: 0,
            title,
            lod: 0,
            outfit: None,
            guard: Arc::new(Condition::Known(true)),
        }));
    }
}
