use std::fs;

use super::*;
use CameraAction::*;
use CameraField::{Action, Dof, DofBand, DofFar, DofFocus, Enabled, Follow, Fov, MouseTurn, MoveSpeed, Pad, PadToggle};

const PLAIN: Option<&str> = Some("1.1.0.253");
const GROUPS: Option<&str> = Some("1.1.0.255");
const PAD: Option<&str> = Some("1.1.0.261");
const DOLLY: Option<&str> = Some("1.1.0.262");

struct Fixture(tempfile::TempDir);

impl Fixture {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
    fn root(&self) -> &Path {
        self.0.path()
    }
    fn write(&self, text: &str) {
        fs::write(self.root().join(FILE), text).unwrap();
    }
    fn text(&self) -> String {
        fs::read_to_string(self.root().join(FILE)).unwrap()
    }
    fn set(&self, changes: &[(CameraField, CameraValue)], version: Option<&str>) -> Result<()> {
        set_camera(self.root(), changes, version)
    }
    fn settings(&self, version: Option<&str>) -> CameraSettings {
        camera_settings(self.root(), version)
    }
}

#[test]
fn only_turning_the_camera_on_makes_the_file_and_gives_it_a_key() {
    let camera = Fixture::new();
    let missing = camera.settings(None);
    assert_eq!((missing.exists, missing.is_on(Enabled), missing.word(Action(Toggle))), (false, false, Some("f7")));
    camera.set(&[(Enabled, false.into())], None).unwrap();
    assert!(camera.set(&[(Fov, 90.0.into())], None).is_err());
    assert!(!camera.root().join(FILE).exists());
    camera.set(&[(Enabled, true.into())], None).unwrap();
    let text = "[camera]\r\nenabled=on\r\ntoggle=f7\r\npad_toggle=on\r\nhold=f6\r\nfollow=off\r\nfov=off\r\nmove_speed=3\r\nmouse_turn=0.1\r\n";
    assert_eq!(camera.text(), text);
}

#[test]
fn a_change_keeps_what_the_page_does_not_show() {
    let camera = Fixture::new();
    let manual = "\u{feff}; my camera\r\n[camera]\r\ntoggle = vk_f8\r\nforward=i\r\nturn_speed=200\r\n# keep\r\nfov = 75\r\n";
    camera.write(manual);
    assert_eq!((camera.settings(None).number(Fov), camera.settings(None).word(Action(Toggle))), (Some(75.), Some("f8")));
    camera.set(&[(Fov, 90.5.into()), (Follow, true.into())], None).unwrap();
    camera.set(&[(Action(Toggle), "f9".into()), (MoveSpeed, 12.5.into()), (MouseTurn, 0.05.into())], None).unwrap();
    let expected = manual.replace("vk_f8", "f9").replace("75", "90.5") + "follow=on\r\nmove_speed=12.5\r\nmouse_turn=0.05\r\n";
    assert_eq!(camera.text(), expected);
    camera.set(&[(Fov, "off".into())], None).unwrap();
    assert_eq!((camera.settings(None).number(Fov), camera.settings(None).word(Fov)), (None, Some("off")));
}

#[test]
fn what_the_runtime_would_refuse_is_never_written() {
    let camera = Fixture::new();
    camera.write("[camera]\nforward=f8\n");
    let refused: [(CameraField, CameraValue); 17] = [
        (Fov, 10.0.into()),
        (Fov, 151.0.into()),
        (Fov, "auto".into()),
        (Fov, "1e2".into()),
        (Fov, f64::NAN.into()),
        (MoveSpeed, 0.0.into()),
        (MouseTurn, 0.0001.into()),
        (Follow, "yes".into()),
        (Action(Toggle), "f10".into()),
        (Action(Toggle), "end".into()),
        (Action(Forward), "f10".into()),
        (Action(Forward), "ctrl w".into()),
        (Action(Forward), "page_up".into()),
        // Used by moving forward, and by the default of the hold action.
        (Action(Toggle), "f8".into()),
        (Action(Toggle), "f6".into()),
        (Dof, true.into()),
        (Pad(PadField::PadRise), "a".into()),
    ];
    for (field, value) in refused {
        assert!(camera.set(&[(field, value.clone())], PLAIN).is_err(), "{field}={value:?}");
    }
    assert!(camera.set(&[], PLAIN).is_err());
    assert_eq!(camera.text(), "[camera]\nforward=f8\n");
    camera.set(&[(Action(Hold), "off".into())], None).unwrap();
    camera.set(&[(Action(Toggle), "f6".into())], None).unwrap();
    assert_eq!(camera.text(), "[camera]\nforward=f8\nhold=off\ntoggle=f6\n");
    for text in [
        "",
        "toggle=f7\n",
        "[camera]\nfov=200\n",
        "[camera]\nfov=60\nfov=70\n",
        "[camera]\nforward=w\nforward=i\n",
        "[camera]\nnot a setting\n",
        "[camera]\ndof_near=0.0\n",
        "[camera]\npath_mode=other\n",
        "[camera]\npad_chord=a+a\n",
        "[camera]\npad_rise=lt\n",
        "[camera]\npad_foo=off\n",
    ] {
        camera.write(text);
        assert!(camera.settings(DOLLY).read_only && camera_keys(camera.root(), DOLLY).read_only, "{text}");
        assert!(camera.set(&[(Enabled, false.into())], DOLLY).unwrap_err().to_string().contains(FILE));
        assert_eq!(camera.text(), text);
    }
}

#[test]
fn groups_show_and_are_written_for_the_runtimes_that_read_them() {
    let camera = Fixture::new();
    camera.write("[camera]\ntoggle=f7\ndof_near=2\n");
    let plain = camera.settings(PLAIN);
    assert!(!plain.has(CameraFeature::Dof) && plain.get(Dof).is_none());
    camera.set(&[(Follow, true.into())], PLAIN).unwrap();
    let settings = camera.settings(GROUPS);
    assert_eq!((settings.number(CameraField::DofNear), settings.word(DofFocus)), (Some(2.), Some("auto")));
    assert!(settings.has(CameraFeature::Path) && !settings.has(CameraFeature::Dolly) && !settings.has(CameraFeature::Pad));
    let before = camera.text();
    for (field, value) in [(DofFocus, 0.05), (DofFocus, 1001.), (DofFar, 10.5), (DofFar, -1.), (DofBand, 0.), (CameraField::PathSegment, 0.1)] {
        assert!(camera.set(&[(field, value.into())], GROUPS).is_err(), "{field}={value}");
    }
    let changes = [(Dof, true.into()), (DofFocus, 0.1.into()), (DofFar, 0.0.into()), (CameraField::Path, true.into())];
    camera.set(&changes, GROUPS).unwrap();
    assert_eq!(camera.text(), before.clone() + "dof=on\ndof_focus=0.1\ndof_far=0\npath=on\n");
    let zoom = [(CameraField::PathMode, "dolly_zoom".into()), (CameraField::PathTargetFov, 150.0.into())];
    assert!(camera.set(&zoom, GROUPS).is_err());
    camera.set(&zoom, DOLLY).unwrap();
    assert_eq!(camera.settings(DOLLY).word(CameraField::PathMode), Some("dolly_zoom"));
}

#[test]
fn the_keys_of_a_group_count_while_it_is_on() {
    let camera = Fixture::new();
    // Page Up is the first focus key. Moving up with it is fine while depth of field is off.
    camera.write("[camera]\ntoggle=f7\nup=prior\nfocus_farther=end\n");
    let settings = camera.settings(GROUPS);
    let blocked = settings.blocked(CameraFeature::Dof).unwrap();
    assert!(blocked.contains("Page Up") && blocked.contains("up") && settings.blocked(CameraFeature::Path).is_none(), "{blocked}");
    assert_eq!(camera.set(&[(Dof, true.into())], GROUPS).unwrap_err().to_string(), blocked);
    camera.set(&[(CameraField::Path, true.into())], GROUPS).unwrap();
    let blocked = camera.settings(GROUPS);
    assert!(blocked.blocked(CameraFeature::Dof).is_some());
    camera.write("[camera]\ntoggle=f7\ndof=on\nfocus_closer=f8\n");
    assert!(camera.set(&[(Action(Hold), "f8".into())], GROUPS).is_err());
    camera.set(&[(Dof, false.into())], GROUPS).unwrap();
    camera.set(&[(Action(Hold), "f8".into())], GROUPS).unwrap();
    assert_eq!(camera.text(), "[camera]\ntoggle=f7\ndof=off\nfocus_closer=f8\nhold=f8\n");
}

#[test]
fn every_action_takes_a_free_key_in_place() {
    let camera = Fixture::new();
    camera.write("[camera]\ntoggle=f7\nforward=i\n");
    camera.set(&[(Action(Forward), "w".into()), (Action(Reset), "end".into())], GROUPS).unwrap();
    assert_eq!(camera.text(), "[camera]\ntoggle=f7\nforward=w\nreset=end\n");
    assert!(camera.set(&[(Action(Back), "w".into())], GROUPS).is_err());
    assert!(camera.set(&[(Action(RollLeft), "f7".into())], GROUPS).is_err());
    // Keyframes are off, so their key takes nothing.
    camera.set(&[(Action(PathPlay), "vk_end".into())], GROUPS).unwrap();
    assert!(camera.set(&[(Action(PathPlay), "end".into())], PLAIN).is_err());
    camera.set(&[(Action(Back), "off".into())], GROUPS).unwrap();
    let keys = camera_keys(camera.root(), GROUPS);
    let key = |action| keys.actions.get(&action).map(|key| (key.key.as_str(), key.active));
    assert_eq!([key(Forward), key(Back), key(Toggle)], [Some(("w", true)), Some(("off", true)), Some(("f7", true))]);
    assert_eq!([key(PathPlay), key(FocusCloser)], [Some(("end", false)), Some(("prior", false))]);
    assert!(!camera_keys(camera.root(), PLAIN).actions.contains_key(&PathPlay));
}

#[test]
fn gamepad_bindings_swap_and_reset_without_touching_the_rest() {
    let camera = Fixture::new();
    assert_eq!(camera_keys(camera.root(), PAD).pad, Some(CameraPad::default()));
    let manual = "[camera]\n; custom\nforward=i\npad_chord = l3+r3  \npad_toggle=off\n";
    camera.write(manual);
    let set = |changes: &[(PadField, String)]| {
        let changes: Vec<_> = changes.iter().map(|(field, value)| (Pad(*field), value.as_str().into())).collect();
        camera.set(&changes, PAD)
    };
    let pad = || camera_keys(camera.root(), PAD).pad.unwrap();
    set(&pad().change(PadField::PadChord, "rt+l3")).unwrap();
    assert_eq!(camera.text(), manual.replace("l3+r3", "rt+l3"));
    assert!(set(&[(PadField::PadRise, "lt".into())]).is_err());
    set(&pad().change(PadField::PadRise, "lt")).unwrap();
    assert_eq!((pad().get(PadField::PadRise), pad().get(PadField::PadSink)), ("lt", "rt"));
    let defaults: Vec<_> = PadField::ALL.map(|field| (field, field.default_value().to_owned())).into();
    set(&defaults).unwrap();
    assert!(pad().is_default() && camera.text().starts_with(manual) && !camera.settings(PAD).is_on(PadToggle));
    assert!(camera_keys(camera.root(), GROUPS).pad.is_none());
}
