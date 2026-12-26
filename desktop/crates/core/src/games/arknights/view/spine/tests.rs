use super::{
    data::{ModelFile, SkeletonData},
    skeleton::Skeleton,
    *,
};
use crate::prelude::*;
use std::sync::Arc;

fn near(actual: f64, expected: f64, what: &str) {
    assert!((actual - expected).abs() < 1e-3, "{what}: {actual} != {expected}");
}

fn rig(skeleton: &Value) -> Skeleton {
    rig_on(skeleton, &json!([{
        "name": "a", "page": 0, "x": 0, "y": 0, "width": 2, "height": 4, "originalWidth": 2, "originalHeight": 4,
        "offsetX": 0, "offsetY": 0, "rotate": 90
    }]))
}

fn rig_on(skeleton: &Value, regions: &Value) -> Skeleton {
    let model = json!({ "skeleton": skeleton, "atlas": { "pages": [{ "image": "page.png", "width": 8, "height": 8 }], "regions": regions } });
    let file: ModelFile = serde_json::from_value(model).unwrap();
    Skeleton::new(Arc::new(SkeletonData::new(file.skeleton, file.atlas, &[(8, 8)], file.role).unwrap()))
}

/// An arm and a hand at a right angle to the root, with a mesh on it.
fn arm() -> Value {
    json!({
        "bones": [
            { "name": "root" },
            { "name": "arm", "parent": "root", "x": 10, "rotation": 90, "length": 10 },
            { "name": "hand", "parent": "arm", "x": 10, "length": 10 },
            { "name": "target", "parent": "root", "x": 15, "y": 5 }
        ],
        "slots": [{ "name": "back", "bone": "root", "attachment": "mesh" }, { "name": "front", "bone": "root" }],
        "skins": [{ "name": "default", "attachments": { "back": { "mesh": {
            "type": "mesh", "path": "a", "uvs": [0, 0, 1, 0, 0, 1], "triangles": [0, 1, 2], "vertices": [0, 0, 1, 0, 0, 1]
        } } } }],
        "animations": {
            "turn": { "bones": { "arm": { "rotate": [{ "time": 0, "angle": 0 }, { "time": 1, "angle": 90 }] } } },
            "bend": {
                "deform": { "default": { "back": { "mesh": [{ "time": 0, "offset": 2, "vertices": [5, 5] }] } } },
                "drawOrder": [{ "time": 0, "offsets": [{ "slot": "back", "offset": 1 }] }]
            }
        }
    })
}

fn pose(skeleton: &mut Skeleton, animation: &str, time: f64) {
    let at = skeleton.data.animations.iter().position(|own| own.name == animation);
    skeleton.pose(at, time);
}

/// Where a bone starts and where a bone of the length 10 ends.
fn reach(skeleton: &Skeleton, bone: usize) -> [f64; 4] {
    let world = skeleton.bones[bone].world;
    [world.x, world.y, world.x + world.a * 10., world.y + world.c * 10.]
}

#[test]
fn bones_follow_their_parents_and_turn_from_the_setup_pose() {
    let mut rig = rig(&arm());
    rig.pose(None, 0.);
    near(reach(&rig, 2)[1], 10., "setup y");
    assert_eq!(rig.data.animations[0].duration, 1.);
    pose(&mut rig, "turn", 1.);
    near(reach(&rig, 2)[0], 0., "turned x");
    pose(&mut rig, "turn", 0.5);
    near(reach(&rig, 2)[0], 10. + 10. * 135f64.to_radians().cos(), "halfway x");
}

#[test]
fn an_animation_without_length_applies_its_keys_at_the_start() {
    let mut json = arm();
    json["ik"] = json!([{ "name": "reach", "bones": ["arm", "hand"], "target": "target", "mix": 0 }]);
    json["animations"]["Default"] = json!({
        "bones": { "arm": { "rotate": [{ "angle": 90 }] }, "target": { "translate": [{ "x": 1, "y": 2 }] } },
        "ik": { "reach": [{ "mix": 1, "bendPositive": false }] }
    });
    let mut rig = rig(&json);
    pose(&mut rig, "Default", 0.);
    let [.., x, y] = reach(&rig, 2);
    near(x, 16., "the chain reaches the moved target");
    near(y, 7., "the chain reaches the moved target");
}

#[test]
fn a_chain_without_ik_strength_follows_the_animated_first_bone() {
    let mut json = arm();
    json["bones"].as_array_mut().unwrap().push(json!({ "name": "fingers", "parent": "hand", "x": 5 }));
    json["ik"] = json!([{ "name": "reach", "bones": ["arm", "hand"], "target": "target" }]);
    json["animations"]["turn"]["ik"] = json!({ "reach": [{ "time": 0, "mix": 0 }] });
    let mut rig = rig(&json);
    rig.pose(None, 0.);
    near(reach(&rig, 2)[2], 15., "within reach");
    for time in [0., 0.5, 1., 0.25] {
        pose(&mut rig, "turn", time);
        let angle = (1. + time) * std::f64::consts::FRAC_PI_2;
        near(reach(&rig, 4)[0], 10. + 15. * angle.cos(), "hand x");
        near(reach(&rig, 4)[1], 15. * angle.sin(), "hand y");
    }
}

#[test]
fn curves_follow_ten_straight_segments() {
    let mut json = arm();
    json["animations"]["ease"] = json!({ "bones": { "arm": { "translate": [
        { "time": 0, "curve": [0, 1, 0, 1] }, { "time": 1, "x": 10 }
    ] } } });
    let mut rig = rig(&json);
    pose(&mut rig, "ease", 0.0045);
    near(reach(&rig, 1)[0], 10. + 10. * (0.271 + 0.488) / 2., "eased x");
}

#[test]
fn chains_on_paths_reach_the_end_and_fold_along_the_start() {
    let line = |points: [f64; 12]| {
        json!({ "line": { "type": "path", "vertexCount": 6, "constantSpeed": true, "vertices": points } })
    };
    let mut json = arm();
    json["slots"][1]["attachment"] = json!("line");
    json["path"] = json!([{ "name": "sleeve", "bones": ["arm"], "target": "front", "spacingMode": "percent", "spacing": 1, "rotateMode": "chainScale" }]);
    json["skins"][0]["attachments"]["front"] = line([-1., -1., 0., 0., 1., 1., 2., 2., 3., 3., 4., 4.]);
    let mut whole = rig(&json);
    whole.pose(None, 0.);
    near(reach(&whole, 2)[0], 3., "the end of the path");
    json["path"] = json!([{ "name": "fold", "bones": ["arm"], "target": "front", "positionMode": "percent", "position": 0.5,
        "spacingMode": "length", "spacing": -12, "rotateMode": "chainScale" }]);
    json["skins"][0]["attachments"]["front"] = line([-4., 0., 0., 0., 4., 0., 8., 0., 12., 0., 16., 0.]);
    let mut folded = rig(&json);
    folded.pose(None, 0.);
    near(reach(&folded, 1)[0], 6., "the middle of the path");
    near(reach(&folded, 2)[0], 8., "forward where the chain folds");
}

#[test]
fn tiny_axes_scale_up_again_and_collapsed_limbs_stay_finite() {
    let mut json = arm();
    json["bones"][1]["scaleX"] = json!(1e-7);
    json["transform"] = json!([{ "name": "follow", "bones": ["arm"], "target": "target", "rotateMix": 0, "translateMix": 0, "scaleMix": 1, "shearMix": 0 }]);
    let mut tiny = rig(&json);
    tiny.pose(None, 0.);
    near(reach(&tiny, 2)[1], 10., "the arm expands with the target");
    json["bones"][0]["scaleX"] = json!(0);
    json["bones"][1]["scaleX"] = json!(1);
    json["transform"] = json!([]);
    json["ik"] = json!([{ "name": "reach", "bones": ["arm", "hand"], "target": "target" }]);
    let mut collapsed = rig(&json);
    collapsed.pose(None, 0.);
    assert!((0..4).all(|bone| reach(&collapsed, bone).iter().all(|value| value.is_finite())));
}

#[test]
fn meshes_take_deform_keys_and_order_keys_move_slots() {
    let mut rig = rig(&arm());
    let uvs: Vec<f32> = rig.data.attachments[0].uvs.iter().map(|value| (value * 1000.).round() / 1000.).collect();
    assert_eq!(uvs, [0., 0.25, 0., 0., 0.5, 0.25]);
    pose(&mut rig, "bend", 0.);
    let mut points = Vec::new();
    rig.attachment_vertices(0, 0, &mut points);
    for (point, expected) in points.iter().zip([0., 0., 6., 5., 0., 1.]) {
        near((*point).into(), expected, "a deformed point");
    }
    assert_eq!(rig.shown().map(|shown| shown.slot).collect::<Vec<_>>(), [1, 0]);
    rig.pose(None, 0.);
    assert_eq!(rig.shown().map(|shown| shown.slot).collect::<Vec<_>>(), [0, 1]);
}

/// A picture of distinct texels is packed turned each way. Drawn as a region and as a mesh,
/// every texel must come back where it was.
#[test]
fn regions_turned_by_any_quarter_come_back_as_they_were() {
    const W: usize = 3;
    const H: usize = 2;
    for turn in [0, 90, 180, 270] {
        let packed = |i: usize, j: usize| match turn {
            90 => (j, W - 1 - i),
            180 => (W - 1 - i, H - 1 - j),
            270 => (H - 1 - j, i),
            _ => (i, j),
        };
        let (w, h) = (W as f64 / 2., H as f64 / 2.);
        let regions = json!([{ "name": "r", "page": 0, "x": 1, "y": 1, "width": W, "height": H, "originalWidth": W,
            "originalHeight": H, "offsetX": 0, "offsetY": 0, "rotate": turn }]);
        let rig = rig_on(
            &json!({
                "bones": [{ "name": "root" }],
                "slots": [{ "name": "region", "bone": "root", "attachment": "r" }, { "name": "mesh", "bone": "root", "attachment": "m" }],
                "skins": [{ "name": "default", "attachments": {
                    "region": { "r": { "width": W, "height": H } },
                    "mesh": { "m": { "type": "mesh", "path": "r", "uvs": [0, 1, 0, 0, 1, 0, 1, 1], "triangles": [0, 1, 2, 0, 2, 3],
                        "vertices": [-w, -h, -w, h, w, h, w, -h] } }
                } }]
            }),
            &regions,
        );
        for attachment in &rig.data.attachments {
            // Bottom left, top left, top right, bottom right.
            let corner = |at: usize| [f64::from(attachment.uvs[at * 2]), f64::from(attachment.uvs[at * 2 + 1])];
            let (origin, up, right) = (corner(0), corner(1), corner(3));
            for (i, j) in (0..W).flat_map(|i| (0..H).map(move |j| (i, j))) {
                let (s, t) = ((i as f64 + 0.5) / W as f64, 1. - (j as f64 + 0.5) / H as f64);
                let texel = [0, 1].map(|axis| {
                    let at = origin[axis] + s * (right[axis] - origin[axis]) + t * (up[axis] - origin[axis]);
                    (at * 8.).floor() as usize - 1
                });
                assert_eq!((texel[0], texel[1]), packed(i, j), "turned {turn}: texel {i},{j}");
            }
        }
    }
}

#[test]
fn a_clip_wraps_what_is_drawn_until_its_slot() {
    let mut json = arm();
    json["slots"] = json!([
        { "name": "clip", "bone": "root", "attachment": "outline" }, { "name": "back", "bone": "root", "attachment": "mesh" },
        { "name": "front", "bone": "root", "attachment": "mesh", "blend": "additive" }
    ]);
    let mesh = json["skins"][0]["attachments"]["back"].clone();
    json["skins"][0]["attachments"]["front"] = mesh;
    json["skins"][0]["attachments"]["clip"] =
        json!({ "outline": { "type": "clipping", "end": "back", "vertexCount": 4, "vertices": [0, 0, 4, 0, 4, 4, 0, 4] } });
    let folder = tempfile::tempdir().unwrap();
    image::RgbaImage::new(8, 8).save(folder.path().join("page.png")).unwrap();
    let regions = json!([{ "name": "a", "page": 0, "x": 0, "y": 0, "width": 2, "height": 4, "originalWidth": 2, "originalHeight": 4, "offsetX": 0, "offsetY": 0 }]);
    let model = json!({ "skeleton": json, "role": "front", "atlas": { "pages": [{ "image": "page.png" }], "regions": regions } });
    let file = folder.path().join("model.json");
    std::fs::write(&file, model.to_string()).unwrap();
    let mut player = SpinePlayer::new(SpineModel::open(&file, None).unwrap());
    let geometry = player.frame();
    let kinds: Vec<_> = geometry.draws.iter().map(|draw| (draw.kind, draw.indices.len())).collect();
    let mesh = |blend| (DrawKind::Triangles { page: 0, blend }, 3);
    assert_eq!(kinds, [(DrawKind::ClipStart, 6), mesh(Blend::Normal), (DrawKind::ClipEnd, 0), mesh(Blend::Additive)]);
    // The samples of a small figure stay half a texel inside its region.
    assert_eq!(geometry.vertices[4].bounds, [0.0625, 0.0625, 0.1875, 0.4375]);
    let first = geometry.vertices.clone();
    assert_eq!(player.frame().vertices, first);
    player.set_animation("bend");
    assert_ne!(player.frame().vertices, first);
    player.set_animation("turn");
    assert_eq!(player.frame().vertices, first);
    let mut other = SpinePlayer::new(player.model().clone());
    assert_eq!(other.bounds(), player.bounds());
    assert_eq!(other.frame().vertices, first);
}

#[test]
fn small_figures_list_their_pose_first_and_open_moving() {
    use crate::games::arknights::preview::Role;
    let choose = |names: &[(&'static str, f64)], role| {
        let animations: Vec<_> =
            names.iter().map(|(name, duration)| AnimationInfo { name: (*name).into(), duration: *duration }).collect();
        let (order, initial) = player::animation_choices(&animations, Some(role));
        (order.into_iter().map(|at| names[at].0).collect::<Vec<_>>(), initial.map(|at| names[at].0))
    };
    let all = [("Attack", 3.), ("Default", 0.), ("Idle", 3.), ("Relax", 3.)];
    for (role, initial) in [(Role::Battle, "Idle"), (Role::Front, "Idle"), (Role::Back, "Idle"), (Role::Build, "Relax")] {
        assert_eq!(choose(&all, role), (vec!["Default", "Attack", "Idle", "Relax"], Some(initial)));
    }
    assert_eq!(choose(&all, Role::Dynamic).1, Some("Idle"));
    assert_eq!(choose(&all[..2], Role::Front).1, Some("Default"));
    assert_eq!(choose(&[("Idle", 0.), ("Default", 1.)], Role::Front).1, Some("Default"));
    assert_eq!(choose(&[("Default", 0.), ("Loop", 2.)], Role::Dynamic).1, Some("Loop"));
}

#[test]
fn a_drawn_model_shows_its_texture_the_right_way_up() {
    let folder = tempfile::tempdir().unwrap();
    // The left half of the page is red above green, the right half half-transparent blue.
    let page = image::RgbaImage::from_fn(16, 8, |x, y| {
        image::Rgba(if x >= 8 { [0, 0, 255, 128] } else if y < 4 { [255, 0, 0, 255] } else { [0, 255, 0, 255] })
    });
    page.save(folder.path().join("page.png")).unwrap();
    let region = |name: &str, x: u32| {
        json!({ "name": name, "page": 0, "x": x, "y": 0, "width": 8, "height": 8, "originalWidth": 8, "originalHeight": 8, "offsetX": 0, "offsetY": 0 })
    };
    let quad = |x: f64| json!({ "width": 80, "height": 80, "x": x });
    let model = json!({
        "skeleton": {
            "bones": [{ "name": "root" }],
            "slots": [{ "name": "below", "bone": "root", "attachment": "left" }, { "name": "above", "bone": "root", "attachment": "right" }],
            "skins": [{ "name": "default", "attachments": { "below": { "left": quad(0.) }, "above": { "right": quad(40.) } } }]
        },
        "atlas": { "pages": [{ "image": "page.png", "straight": true }], "regions": [region("left", 0), region("right", 8)] },
        "view": [-40, -40, 80, 40]
    });
    let file = folder.path().join("model.json");
    std::fs::write(&file, model.to_string()).unwrap();
    let picture = draw_model(SpineModel::open(&file, None).unwrap(), 60, false).unwrap();
    assert_eq!(picture.dimensions(), (60, 40));
    let pixel = |x, y| picture.get_pixel(x, y).0;
    assert_eq!((pixel(5, 5), pixel(5, 35)), ([255, 0, 0, 255], [0, 255, 0, 255]));
    assert_eq!(pixel(30, 5), [127, 0, 128, 255], "half covered by blue");
    assert_eq!(pixel(55, 20), [0, 0, 255, 128], "blue alone keeps its colour");
}
