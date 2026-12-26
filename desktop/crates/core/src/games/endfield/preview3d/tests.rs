use std::{collections::BTreeMap, fs};

use super::*;

/// A Mod folder of the native package format with one triangle at two levels.
struct Fixture {
    _folder: tempfile::TempDir,
    root: PathBuf,
}

fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

fn shorts(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

fn longs(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

/// A 4 x 4 picture of one block.
fn dds(format: u32) -> Vec<u8> {
    let mut bytes = vec![23; 164];
    bytes[..148].fill(0);
    bytes[..4].copy_from_slice(b"DDS ");
    bytes[84..88].copy_from_slice(b"DX10");
    for (at, value) in [(4, 124), (12, 4), (16, 4), (76, 32), (80, 4), (128, format), (132, 3), (140, 1)] {
        bytes[at..at + 4].copy_from_slice(&u32::to_le_bytes(value));
    }
    bytes
}

const BC7_SRGB: u32 = 99;
const BC5: u32 = 83;

impl Fixture {
    fn empty() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let root = catalog::real_path(folder.path()).unwrap().join("DISABLED_Test");
        fs::create_dir_all(&root).unwrap();
        Self { _folder: folder, root }
    }
    fn new() -> Self {
        let f = Self::empty();
        f.write("ef-vulkan.mod", "version=1\nrequires=base-textures, entry-parts\nentry=Modules/Outfit.ini\npart=Parts/resources.efpart");
        f.write("Modules/Outfit.ini", "[ResourceIndex]\nfilename=wrong.buf");
        f.script(
            "[CommandListDrawCoat]\nvb0 = ref ResourcePosition0\nvb1 = ResourceUV\nmaterial.diffuse = ResourceMap
if $lod_level == 0\nib=ResourceIB\ndrawindexed=3,3,-1\ndrawindexed=3,3,-1
elif $lod_level == 2\nib=ResourceLow\ndrawindexed.translucent=3,0,0,0.5\nendif",
        );
        f.write(
            "Parts/resources.efpart",
            "filename=\"..\\Assets\\base.buf\"\n[ResourcePosition0]\nstride=16
[ResourceIB]\nformat=DXGI_FORMAT_R16_UINT\nfilename=../Assets/high.ib
[ResourceLow]\nformat=R32_UINT\nfilename=../Assets/low.ib
[ResourceUV]\nstride=8\nfilename=../Assets/UV.buf
[ResourceMap]\nfilename=../Assets/diffuse.dds",
        );
        f.write("Assets/Base.buf", floats(&[0., 0., 0., 1., 1., 0., 0., 1., 0., 0., 2., 1., 50., 50., 50., 1.]));
        f.write("Assets/UV.buf", floats(&[0., 0., 1., 0., 0., 1., 1., 1.]));
        f.write("Assets/high.ib", shorts(&[99, 99, 99, 1, 2, 3]));
        f.write("Assets/low.ib", longs(&[0, 1, 2]));
        f.write("Assets/diffuse.dds", dds(BC7_SRGB));
        f
    }
    fn write(&self, name: &str, contents: impl AsRef<[u8]>) {
        let file = self.root.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }
    /// The entry script, whose last section goes on in the package's part.
    fn script(&self, text: &str) {
        self.write("Modules/Outfit.efvk", format!("{text}\n[ResourceBase0]\nstride=16"));
    }
    fn open(&self) -> Result<Preview> {
        Preview::read(self.root.clone(), self.root.parent(), &CancelToken::new())
    }
    fn load(&self, model: usize, lod: i32) -> Result<Scene> {
        self.open()?.load(model, lod, &CancelToken::new())
    }
}

fn name(scene: &Scene, texture: Option<usize>) -> &str {
    texture.map_or("", |index| &scene.textures[index].name)
}

#[test]
fn parts_join_their_entry_and_each_level_reads_its_own_files() {
    let f = Fixture::new();
    let preview = f.open().unwrap();
    assert_eq!(preview.models(), [ModelInfo { name: "Modules/Outfit".into(), lods: vec![0, 2] }]);
    f.write("Assets/low.ib", longs(&[0, 1, 99]));
    let scene = f.load(0, 0).unwrap();
    let mesh = &scene.meshes[0];
    // Three of the first index, minus the base vertex; the second draw is the same as the first.
    assert_eq!((mesh.indices.as_slice(), mesh.parts.len(), mesh.positions.len()), ([0, 1, 2].as_slice(), 1, 4));
    assert_eq!(mesh.uvs.as_ref().unwrap()[1], [1., 0.]);
    let part = &mesh.parts[0];
    assert_eq!((part.name.as_str(), part.diffuse, part.triangles()), ("Coat", Some(0), 1));
    let texture = &scene.textures[0];
    assert_eq!((texture.label.as_str(), texture.format, texture.row_pitch), ("BC7_UNORM_SRGB", 98, 16));
    assert_eq!(texture.data, [23; 16]);
    let view = View::of(scene.parts()).unwrap();
    assert_eq!(view.center, [0.5, 0., 1.]);
    let said = |scene: Result<Scene>| scene.unwrap_err().to_string();
    assert!(said(f.load(0, 2)).contains("low.ib"));
    f.write("Assets/low.ib", longs(&[0, 0, 0]));
    assert!(f.load(0, 2).is_err(), "a triangle without an area shows nothing");
    f.write("Assets/Base.buf", floats(&[f32::NAN, 1., 2., 3.]));
    assert!(said(f.load(0, 0)).contains("Base.buf"));
}

#[test]
fn files_outside_the_mod_and_computed_draws_are_never_read() {
    let f = Fixture::empty();
    f.write("Assets/body.buf", floats(&[0.; 12]));
    f.write("Assets/Index.ib", longs(&[0, 1, 2]));
    f.write("../outside/file.buf", floats(&[0.; 12]));
    let mut names = vec![
        "../outside/file.buf".to_owned(),
        f.root.join("Assets/body.buf").display().to_string(),
        "$name.buf".to_owned(),
        "https://example.invalid/file.buf".to_owned(),
    ];
    if std::os::windows::fs::symlink_dir(f.root.join("../outside"), f.root.join("linked")).is_ok() {
        names.push("linked/file.buf".to_owned());
    }
    let script = |name: &str, draw: &str| {
        f.write("main.ini", format!("[ResourcePosition]\nfilename={name}\n[ResourceIndex]\nfilename=Assets/Index.ib\n[TextureOverride]\nvb0=ResourcePosition\nib=ResourceIndex\nrun=anything\ndrawindexed={draw}"));
    };
    for name in names {
        script(&name, "3,0,0");
        assert!(f.open().is_err(), "{name}");
    }
    script("Assets/body.buf", "$count,0,0");
    assert!(f.open().is_err());
    script("Assets/body.buf", "3,0,0");
    assert_eq!(f.open().unwrap().models()[0].name, "main");
}

#[test]
fn an_older_native_script_stands_in_for_its_ini_and_outfits_stay_apart() {
    let f = Fixture::empty();
    f.write("ef-vulkan.mod", "entry=missing.ini");
    f.write("part.ini", "[ResourcePosition]\nfilename=wrong.buf");
    f.write("part.vkini", "[ResourcePosition]\nstride=12\nfilename=VB.buf\n[ResourceIndex]\nformat=R32_UINT\nfilename=Index.buf\n[TextureOverrideCloth]\nvb0=ResourcePosition\nib=ResourceIndex\nif $Outfit == 0\ndrawindexed=3,0,0\nelif $Outfit == 1\ndrawindexed=3,3,0\nendif");
    f.write("VB.buf", floats(&[0., 0., 0., 1., 0., 0., 0., 1., 0.]));
    f.write("Index.buf", longs(&[0, 1, 2, 2, 1, 0]));
    let models = f.open().unwrap().models();
    assert_eq!(models.iter().map(|model| model.name.as_str()).collect::<Vec<_>>(), ["part · Outfit 0", "part · Outfit 1"]);
    assert_eq!(f.load(1, 0).unwrap().meshes[0].indices, [2, 1, 0]);
}

#[test]
fn one_draw_after_a_material_choice_switches_the_texture() {
    let f = Fixture::new();
    f.write("Assets/blue.dds", dds(BC7_SRGB));
    f.script("[ResourceBlue]\nfilename=../Assets/blue.dds\n[CommandListDraw]\nib=ResourceLow\nvb0=ResourceBase0\nvb1=ResourceUV
if $Blue\nmaterial.diffuse=ResourceBlue\nmaterial=textures\nelse\nmaterial.diffuse=ResourceMap\nmaterial=textures\nendif\ndrawindexed=3,0,0");
    let scene = f.load(0, 0).unwrap();
    let id = &scene.controls().switches[0].id;
    let shown = |value: i32| -> Vec<&str> {
        let values = Values::from([(id.clone(), value)]);
        scene.parts().filter(|part| part.enabled(&values) == Some(true)).map(|part| name(&scene, part.diffuse)).collect()
    };
    assert_eq!((shown(0), shown(1)), (vec!["diffuse.dds"], vec!["blue.dds"]));
}

#[test]
fn the_same_range_keeps_its_variants_and_merges_equal_draws() {
    let f = Fixture::new();
    f.write("Assets/blue.dds", dds(BC7_SRGB));
    f.write("Assets/mask.dds", dds(BC7_SRGB));
    f.write("Assets/normal.dds", dds(BC5));
    // Half floats: 0.5 and 1.
    f.write("Assets/other.buf", shorts(&[0, 0, 0x3800, 0x3c00, 0, 0, 0, 0]));
    f.script("[Constants]\nglobal persist $style = 2\n[ResourceBlue]\nfilename=../Assets/blue.dds\n[ResourceMask]\nfilename=../Assets/mask.dds\n[ResourceNormal]\nfilename=../Assets/normal.dds\n[ResourceOtherUV]\nformat=R16G16_FLOAT\nstride=4\nfilename=../Assets/other.buf
[CommandListDraw]\nib=ResourceLow\nvb0=ResourceBase0\nvb1=ResourceUV\nmaterial.diffuse=ResourceMap\nmaterial.normal=ResourceNormal
if $Style == 1\ndrawindexed=3,0,0\ndrawindexed=3,0,0
else if $style == 2 && ($hat == 1 || $hat == 2)\nResource\\Local\\Wardrobe\\Materials\\CurrentDiffuse = ref ResourceBlue\nmaterial.cutout=ResourceMask\nvb1=ResourceOtherUV\ndrawindexed.translucent=3,0,0,.5,ResourceMask,2,1
else\ndrawindexed.translucent=3,0,0,.4,ResourceMask,1,0\nendif");
    let scene = f.load(0, 0).unwrap();
    let parts: Vec<&Part> = scene.parts().collect();
    assert_eq!(parts.len(), 3);
    let Controls { switches, defaults, .. } = scene.controls();
    let id = |name: &str| &switches.iter().find(|switch| switch.name == name).unwrap().id;
    let (style, hat) = (id("Style"), id("hat"));
    assert_eq!((defaults[style], switches.iter().find(|switch| switch.name == "hat").unwrap().options.as_slice()), (2, [0, 1, 2].as_slice()));
    let shown = |changes: &[(&String, i32)]| -> Vec<usize> {
        let mut values = defaults.clone();
        values.extend(changes.iter().map(|(id, value)| ((*id).clone(), *value)));
        (0..3).filter(|index| parts[*index].enabled(&values) == Some(true)).collect()
    };
    assert_eq!((shown(&[]), shown(&[(style, 1)]), shown(&[(hat, 0)])), (vec![1], vec![0], vec![2]));
    let blue = parts[1];
    assert_eq!((name(&scene, parts[0].diffuse), name(&scene, blue.diffuse), name(&scene, blue.mask)), ("diffuse.dds", "blue.dds", "mask.dds"));
    assert_eq!((blue.cutout, blue.opacity, blue.mask_channel, blue.mask_inverted), (blue.mask, 0.5, 2, true));
    assert_eq!(scene.textures[blue.normal.unwrap()].label, "BC5_UNORM");
    assert!(blue.is_transparent() && !parts[0].is_transparent());
    assert_eq!(scene.meshes[1].uvs.as_ref().unwrap()[1], [0.5, 1.]);
}

#[test]
fn shapes_blend_over_the_untouched_base() {
    let f = Fixture::new();
    let script = |recipe: &str| {
        f.script(&format!("[ResourceShape]\nstride=16\nfilename=../Assets/shape.buf\n[ResourceRefs]\nformat=R32_UINT\nstride=4\nfilename=../Assets/refs.buf
[CommandListRebuild]\n{recipe}\n[CommandListDraw]\nib=ResourceLow\nvb0=ResourceOutput\ndrawindexed=3,0,0"));
    };
    script("shape.sparse=ResourceOutput,ResourceBase0,ResourceShape,ResourceRefs,proportion($Width)");
    f.write("Assets/shape.buf", floats(&[1., 2., 0., 9.]));
    f.write("Assets/refs.buf", longs(&[u32::MAX, 0, u32::MAX, u32::MAX]));
    let scene = f.load(0, 0).unwrap();
    let (mesh, controls) = (&scene.meshes[0], scene.controls());
    assert_eq!(controls.shapes[0].name, "Width");
    let weights = |weight: f32| BTreeMap::from([(controls.shapes[0].id.clone(), weight)]);
    let changed = mesh.deformed(&weights(0.5));
    assert_eq!(changed[..3], [[0., 0., 0.], [1., 1., 0.], [0., 0., 2.]]);
    assert_ne!(mesh.surface_normals(&changed, |_| true), mesh.normals);
    assert_eq!(mesh.surface_normals(&mesh.positions, |_| true), mesh.normals);
    assert_eq!(mesh.deformed(&weights(-0.5))[1], [1., -1., 0.]);
    assert!(matches!(mesh.deformed(&BTreeMap::new()), std::borrow::Cow::Borrowed(_)));
    assert!(f.open().unwrap().load_for_cover(0, &CancelToken::new()).unwrap().meshes[0].shapes.is_empty());
    // A map to a row that is not there.
    f.write("Assets/refs.buf", longs(&[1, 0, 0, 0]));
    let bad = f.load(0, 0).unwrap();
    assert!(bad.meshes[0].shapes.is_empty() && !bad.warnings.is_empty());
    script("shape=ResourceOutput,ResourceBase0,ResourceShape,proportion($Width)");
    f.write("Assets/shape.buf", floats(&[0., 0., 0., 0., 1., 2., 0., 0., 0., 0., 2., 0., 50., 50., 50., 0.]));
    assert_eq!(f.load(0, 0).unwrap().meshes[0].deformed(&weights(0.5)), changed);
}

#[test]
fn texture_coordinates_follow_the_level_and_unknown_tests_show_nothing() {
    let f = Fixture::new();
    f.write("Assets/lowUV.buf", floats(&[0.25; 8]));
    f.script("[ResourceLowUV]\nstride=8\nfilename=../Assets/lowUV.buf\n[CommandListMain]\nvb0=ResourcePosition0\nib=ResourceLow\nvb1=ResourceUV
if $lod_level > 0\nvb1=ResourceLowUV\nendif\nif $lod_level == 0\ndrawindexed=3,0,0\nelif $lod_level == 1
if time * 5 > 3\ndrawindexed=3,0,0\nelse\ndrawindexed=3,0,0\nendif\nendif");
    assert_eq!(f.load(0, 0).unwrap().meshes[0].uvs.as_ref().unwrap()[0], [0., 0.]);
    let low = f.load(0, 1).unwrap();
    assert_eq!(low.meshes[0].uvs.as_ref().unwrap()[0], [0.25, 0.25]);
    let defaults = low.controls().defaults;
    assert!(low.parts().all(|part| part.enabled(&defaults).is_none()) && low.parts().count() == 2);
}

#[test]
fn a_wardrobe_shows_one_set_at_a_time_and_painted_models_come_first() {
    let f = Fixture::new();
    let sets = ["BaseBody", "Actor", "WinterA", "WinterB", "Spring", "Summer"];
    let mut script = String::new();
    for set in sets {
        f.write(&format!("Assets/{set}.dds"), dds(BC7_SRGB));
        script += &format!("[Resource{set}Diffuse]\nfilename=Assets/{set}.dds\n");
    }
    script += "[ResourcePosition]\nstride=16\nfilename=Assets/Base.buf\n[ResourceIndex]\nformat=R32_UINT\nfilename=Assets/low.ib\n[ResourceUV]\nstride=8\nfilename=Assets/UV.buf\n[CommandListDraw]\nvb0=ResourcePosition\nib=ResourceIndex\nvb1=ResourceUV\n";
    script += &sets.map(|set| format!("material.diffuse=Resource{set}Diffuse\ndrawindexed=3,0,0\n")).concat();
    f.write("Actor.ini", script);
    f.write("000Head.ini", "[ResourcePosition]\nstride=16\nfilename=Assets/Base.buf\n[ResourceIndex]\nfilename=Assets/low.ib");
    let models = f.open().unwrap().models();
    let place = |name: &str| models.iter().position(|model| model.name == name).unwrap_or_else(|| panic!("{name} in {models:?}"));
    let textures = |name: &str| -> Vec<String> {
        f.load(place(name), 0).unwrap().textures.into_iter().map(|texture| texture.name).collect()
    };
    assert!(place("Actor") < place("000Head"));
    assert_eq!(textures("Actor"), ["BaseBody.dds", "Actor.dds"]);
    assert_eq!(textures("Actor · Winter"), ["BaseBody.dds", "WinterA.dds", "WinterB.dds"]);
}

#[test]
fn modular_default_joins_the_host_body_and_the_selected_garments() {
    let f = Fixture::new();
    f.write("Modules/Outfit.efvk", "condition = 0");
    f.write("Main.ini", r"namespace = Actor\Main
[ResourceIB]
filename=Assets/low.ib
[ResourcePosition]
filename=Assets/Base.buf
[ResourceUV]
filename=Assets/UV.buf
[CommandListDraw]
ib=ResourceIB
vb0=ResourcePosition
vb1=ResourceUV
run=CommandList\Actor\Skin\Bind
run=CommandList\Actor\Skin\Body
");
    f.write("Skin.ini", r"namespace = Actor\Skin
[ResourceColour]
filename=Assets/diffuse.dds
[CommandListBind]
material.diffuse=ref ResourceColour
[CommandListBody]
if $OutlinePass && vb1->Stride == 12
    drawindexed=$count,0,0
else
    drawindexed=3,0,0
endif
if $\Actor\Core\SubGroupFootMaskActive == 0
    drawindexed=3,0,0
endif");
    for (module, switch) in [("BaseDonor", "Coat"), ("Native", "Shoes")] {
        f.write(&format!("Modules/{module}/Parts.ini"), format!(r"namespace = Actor\{module}
[Constants]
global $Part_module_active = 0
[CommandListCheckActive]
$Part_module_active = $\QAQM\Persist\Bridge_123456abcdef\{switch} > 0
[ResourcePosition]
filename=../../Assets/Base.buf
[ResourceIB]
filename=../../Assets/low.ib
[CommandListDraw]
ib=ResourceIB
vb0=ResourcePosition
if $Part_module_active && $\QAQM\Persist\Bridge_123456abcdef\{switch} == 2
    drawindexed=3,0,0
endif
[CommandListSubGroupCheckActiveFootMask]
$\Actor\Core\SubGroupFootMaskActive = $\Actor\Core\SubGroupFootMaskActive + $\QAQM\Persist\Bridge_123456abcdef\{switch}
"));
    }
    f.write("../qaqm/cache/qaqm_state_123456abcdef.ini", r"namespace = QAQM\Persist\Bridge_123456abcdef
[Constants]
global persist $Coat = 0
global persist $Shoes = 2.0");
    f.write("../efmr-user.ini", r"[Constants]
$\QAQM\Persist\Bridge_123456abcdef\Coat = 2
$\QAQM\Persist\Bridge_123456abcdef\Shoes = 0");
    let preview = f.open().unwrap();
    let scene = preview.load_for_cover(0, &CancelToken::new()).unwrap();
    let mut values = scene.controls().defaults;
    let shoes = r"$\qaqm\persist\bridge_123456abcdef\shoes";
    assert_eq!(values[shoes], 2);
    assert!(!values.contains_key(r"$\qaqm\persist\bridge_123456abcdef\coat"));
    assert_eq!(name(&scene, scene.parts().next().unwrap().diffuse), "diffuse.dds");
    let visible = |values: &Values| scene.parts().map(|p| p.enabled(values)).collect::<Vec<_>>();
    assert_eq!(visible(&values), [Some(true), Some(false), Some(true)]);
    values.insert(shoes.into(), 0);
    assert_eq!(visible(&values), [Some(true), Some(true), Some(false)]);
}

#[test]
fn the_declared_outfit_precedes_the_first_numeric_one() {
    let f = Fixture::new();
    f.script("[Constants]\nglobal persist $Outfit=2\n[CommandListMain]\nvb0=ResourcePosition0\nib=ResourceLow
if $Outfit == 0\ndrawindexed=3,0,0\nelif $Outfit == 2\ndrawindexed=3,0,0\nendif");
    assert_eq!(f.open().unwrap().models()[0].name, "Modules/Outfit · Outfit 2");
}

#[test]
fn loader_passes_are_active_but_only_registered_modules_draw() {
    let f = Fixture::new();
    f.write("Lod.ini", r"namespace=Actor\LOD
[Constants]
global $connected=0
global $body_draw=0
[CommandListDrawOne]
if $gpu_posed
$connected=1
endif
$body_draw=$PoolSkinCount[$record] > 0
$connected=0");
    f.write("Module.ini", r"namespace=Actor\Core
[Constants]
global $ModuleCoatLoaded=0
global $ModuleHatLoaded=0
[Present]
$ModuleCoatLoaded=1");
    f.write("Assets/other.dds", dds(BC7_SRGB));
    f.write("Assets/low.ib", longs(&[0, 1, 2, 0, 2, 1]));
    f.script(r"[Constants]
global persist $colour=0
[ResourceOther]
filename=../Assets/other.dds
[CommandListDraw]
if $\Actor\LOD\connected
ib=ResourceLow
vb0=ResourceBase0
vb1=ResourceUV
if $colour == 0
material.diffuse=ResourceMap
elif $colour == 1
material.diffuse=ResourceOther
endif
material=textures
if $\Actor\LOD\body_draw
drawindexed=3,0,0
endif
if $\Actor\Core\ModuleCoatLoaded
drawindexed=3,3,0
endif
if $\Actor\Core\ModuleHatLoaded
drawindexed=3,0,0
endif
endif");
    let scene = f.load(0, 0).unwrap();
    let controls = scene.controls();
    assert_eq!(scene.textures[0].name, "diffuse.dds");
    assert_eq!(controls.switches.len(), 1);
    assert_eq!(controls.switches[0].name, "ModuleHatLoaded");
    assert_eq!(scene.parts().filter(|p| p.enabled(&controls.defaults) == Some(true)).count(), 2);
}

#[test]
fn a_forwarded_material_uses_the_callers_map_and_only_the_referenced_uv_rows() {
    let f = Fixture::new();
    f.write("Assets/UV.buf", floats(&[0., 0., 1., 0., 0., 1.]));
    f.write("Assets/coat.dds", dds(BC7_SRGB));
    f.write("Materials.ini", r"namespace=Actor\Materials
[ResourceCurrentDiffuse]
[ResourceCoat]
filename=Assets/coat.dds
[CommandListCoat]
ResourceCurrentDiffuse=ref ResourceCoat
[CommandListApply]
material.diffuse=ref ResourceCurrentDiffuse");
    f.script(r"[CommandListDraw]
ib=ResourceLow
vb0=ResourceBase0
vb1=ResourceUV
Resource\Actor\Materials\CurrentDiffuse=ref ResourceMap
run=CommandList\Actor\Materials\Apply
drawindexed=3,0,0");
    let scene = f.load(0, 0).unwrap();
    assert!(scene.warnings.is_empty());
    assert_eq!(scene.textures[0].name, "diffuse.dds");
    assert_eq!(scene.meshes[0].uvs.as_ref().unwrap().len(), 4);
    f.write("Assets/low.ib", longs(&[0, 1, 3]));
    let missing = f.load(0, 0).unwrap();
    assert!(missing.meshes[0].uvs.is_none() && !missing.warnings.is_empty());
}

#[test]
fn a_picture_larger_than_shown_is_reduced_and_a_long_chain_is_skipped() {
    let f = Fixture::new();
    let picture = image::RgbImage::from_fn(4096, 8, |x, _| image::Rgb([if x < 2048 { 255 } else { 0 }, 0, 0]));
    picture.save(f.root.join("Assets/diffuse.png")).unwrap();
    f.write("Parts/resources.efpart", fs::read_to_string(f.root.join("Parts/resources.efpart")).unwrap().replace("diffuse.dds", "diffuse.png"));
    let scene = f.load(0, 0).unwrap();
    let texture = &scene.textures[0];
    assert_eq!((texture.width, texture.height, texture.row_pitch, texture.format), (2048, 4, 8192, 28));
    assert_eq!((&texture.data[..4], &texture.data[8188..8192]), ([255, 0, 0, 255].as_slice(), [0, 0, 0, 255].as_slice()));
    // Red, one byte a pixel, with two levels.
    let mut wide = dds(61);
    for (at, value) in [(12, 4_u32), (16, 4096), (28, 2)] {
        wide[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    wide.truncate(148);
    wide.extend([1; 4096 * 4]);
    wide.extend([2; 2048 * 2]);
    f.write("Assets/diffuse.png.dds", &wide);
    f.write("Parts/resources.efpart", fs::read_to_string(f.root.join("Parts/resources.efpart")).unwrap().replace("diffuse.png", "diffuse.png.dds"));
    let scene = f.load(0, 0).unwrap();
    assert_eq!((scene.textures[0].width, scene.textures[0].height, scene.textures[0].data[0]), (2048, 2, 2));
}

#[test]
fn a_mod_of_the_current_loader_opens_and_gets_one_cover() {
    use crate::{api::graphics as api, config, support::testing};
    let _exclusive = testing::exclusive();
    let library = paths::data_root().join("EFMR/Mods");
    let _ = fs::remove_dir_all(&library);
    let source = Fixture::new();
    for name in ["DISABLED_Coat", "Painted"] {
        for file in walkdir::WalkDir::new(&source.root).into_iter().flatten().filter(|file| file.file_type().is_file()) {
            let target = library.join("Actor").join(name).join(file.path().strip_prefix(&source.root).unwrap());
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::copy(file.path(), target).unwrap();
        }
    }
    fs::write(library.join("Actor/Painted/preview.png"), "author").unwrap();
    let play = |loader: &str| {
        let efmi = paths::data_root().join("XXMI/EFMI/Mods");
        config::update(|config| {
            config.set("activeGameId", ENDFIELD);
            config.set("games", json!([{ "id": ENDFIELD, "name": "Endfield", "modFolderPath": efmi, "primaryLoader": loader }]));
            Ok(())
        })
        .unwrap();
    };
    play("efmr");
    let cancel = CancelToken::new();
    let names = || -> Vec<String> { api::cover_candidates("Actor").unwrap().into_iter().map(|item| item.name).collect() };
    assert_eq!(names(), ["Coat"]);
    let preview = api::open_preview_3d("Actor", "Coat", &cancel).unwrap();
    assert_eq!(preview.load_for_cover(0, &cancel).unwrap().meshes[0].indices, [0, 1, 2]);
    let picture = vec![255; (covers::WIDTH * covers::HEIGHT * 4) as usize];
    assert_eq!(api::save_cover("Actor", "Coat", &picture).unwrap(), CoverResult::Saved);
    assert_eq!(api::save_cover("Actor", "Coat", &picture).unwrap(), CoverResult::Protected);
    assert_eq!(api::save_cover("Actor", "Painted", &picture).unwrap(), CoverResult::Protected);
    assert!(names().is_empty());
    assert!(api::open_preview_3d("Actor", "missing", &cancel).is_err());

    // The other graphics pages answer for the same game, whatever this computer has.
    assert!(api::endfield_hdr_status().unwrap().local.is_none());
    assert!(!api::efmi_vulkan_status().unwrap().enabled);
    let injection = api::enhance_status(ENDFIELD).unwrap().injection.unwrap();
    assert!(injection.kind == api::HostKind::Loader && !injection.enabled && injection.blocked != Some(api::Blocked::NeedsEfmr));
    assert!(!api::get_dlss5().available);
    assert!(api::enhance_status("azur-promilia").is_err());
}

/// Reads every EFMR Mod below `QAQR_PREVIEW_MODS` and describes it in `QAQR_PREVIEW_REPORT`, to compare two
/// readers with each other. The Mods are only read.
#[test]
#[ignore = "needs a Mod library"]
fn a_real_library_opens() {
    let (Some(library), Some(report)) = (std::env::var_os("QAQR_PREVIEW_MODS"), std::env::var_os("QAQR_PREVIEW_REPORT")) else {
        return;
    };
    let cancel = CancelToken::new();
    let loader = std::env::var_os("QAQR_PREVIEW_LOADER").map(PathBuf::from);
    let mut lines = Vec::new();
    for character in fs::read_dir(library).unwrap().flatten() {
        for item in fs::read_dir(character.path()).into_iter().flatten().flatten().filter(|item| item.path().is_dir()) {
            let started = std::time::Instant::now();
            let path = format!("{}/{}", character.file_name().display(), item.file_name().display());
            let line = match Preview::read(catalog::real_path(&item.path()).unwrap(), loader.as_deref(), &cancel) {
                Err(error) => format!("! {error}"),
                Ok(preview) => {
                    let (read, models) = (started.elapsed(), preview.models());
                    let level = |model: &ModelInfo| {
                        let lods: Vec<_> = model.lods.iter().map(i32::to_string).collect();
                        format!("{}:{}", model.name, lods.join(","))
                    };
                    let list = models.iter().map(level).collect::<Vec<_>>().join("|");
                    let scene = preview.load(0, models[0].lods[0], &cancel);
                    println!("{path} {} + {} ms, fitted={}", read.as_millis(), (started.elapsed() - read).as_millis(),
                        scene.as_ref().is_ok_and(|s| s.fit.is_some()));
                    match scene {
                        Ok(scene) => format!("{list} # {}", describe(scene)),
                        Err(error) => format!("{list} ! {error}"),
                    }
                }
            };
            lines.push(format!("{path}\t{line}\n"));
        }
    }
    lines.sort();
    fs::write(report, lines.concat()).unwrap();
}

fn describe(mut scene: Scene) -> String {
    let part = |part: &Part| {
        let map = |map: Option<usize>| if map.is_some() { name(&scene, map) } else { "-" }.to_owned();
        let flags = (u8::from(part.cutout.is_some()), u8::from(part.mask.is_some()));
        let maps = (map(part.diffuse), map(part.normal));
        format!("{},{},{},{},{},{},{},{}", part.name, part.offset, part.count, maps.0, maps.1, flags.0, flags.1, part.opacity)
    };
    let mesh = |mesh: &Mesh| {
        let parts: Vec<_> = mesh.parts.iter().map(part).collect();
        format!("{}/{}/{}", mesh.name, parts.join(";"), mesh.shapes.len())
    };
    let meshes = scene.meshes.iter().map(mesh).collect::<Vec<_>>().join("|");
    scene.warnings.sort();
    format!("{meshes} # {}", scene.warnings.join("|"))
}
