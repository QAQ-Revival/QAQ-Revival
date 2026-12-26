//! The free camera: flying, the lens, and shots between recorded frames. A missing file is off; turning the camera
//! on writes it. Its keys are changed on the keys page.

pub mod lens;
mod path;

use qaqr_core::{
    api::endfield::{CameraAction, CameraFeature, CameraField, CameraPad, CameraSettings, CameraValue, PadField},
    view::efmr_keys::{pad_value_name, value_name},
};
use qaqr_ui::{label::Key, prelude::*};

use self::lens::Lens;
use super::{
    keys::gamepad::Gamepad,
    keys_button,
    state::{Efmr, unavailable},
};
use crate::registry::{Head, SettingsPart, groups};

/// The field of view offered when it is first turned on.
const FOV: f64 = 60.;
/// The focus distance offered when it is first fixed, in metres.
const FOCUS: f64 = 5.;

fn text(key: &str) -> String {
    t!(format!("settings.efmr.camera.{key}"))
}

pub struct CameraPage {
    efmr: Entity<Efmr>,
    /// Values under a slider while it moves, for the picture of the lens.
    moving: Option<(CameraField, f64)>,
}

impl CameraPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { efmr: Efmr::of(window, cx), moving: None }
    }

    fn set(&mut self, field: CameraField, value: impl Into<CameraValue>, cx: &mut Context<Self>) {
        self.moving = None;
        let value = value.into();
        self.efmr.update(cx, |efmr, cx| efmr.set_camera([(field, value)], cx));
        cx.notify();
    }

    /// A number as the picture shows it, also while its slider moves.
    fn number(&self, camera: &CameraSettings, field: CameraField) -> Option<f64> {
        let moving = self.moving.filter(|moving| moving.0 == field).map(|moving| moving.1);
        moving.or_else(|| camera.number(field))
    }

    fn row(field: CameraField) -> SettingRow {
        SettingRow::new(field.name(), text(field.name())).when(field != CameraField::PathLoop, |row| {
            row.description(text(&format!("hints.{}", field.name())))
        })
    }

    /// `locked` while the file does not exist.
    fn switch(&self, field: CameraField, camera: &CameraSettings, locked: bool, cx: &mut Context<Self>) -> SettingRow {
        Self::row(field).disabled(locked).control(
            Switch::new(field.name(), camera.is_on(field))
                .disabled(locked)
                .on_change(cx.listener(move |page, on: &bool, _, cx| page.set(field, *on, cx))),
        )
    }

    fn slider(
        &self,
        field: CameraField,
        value: f64,
        [min, max, step]: [f64; 3],
        unit: impl Into<SharedString>,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        div().w(px(280.)).child(
            Slider::new(SharedString::from(format!("{}-value", field.name())), value)
                .range(min, max)
                .step(step)
                .unit(unit)
                .field()
                .disabled(locked)
                .on_change(cx.listener(move |page, value: &f64, _, cx| {
                    page.moving = Some((field, *value));
                    cx.notify();
                }))
                .on_commit(cx.listener(move |page, value: &f64, _, cx| page.set(field, *value, cx))),
        )
    }

    fn flight(&self, camera: &CameraSettings, cx: &mut Context<Self>) -> SettingGroup {
        let locked = !camera.exists;
        let key = |action| camera.word(CameraField::Action(action)).unwrap_or("off").to_owned();
        let (toggle, hold) = (key(CameraAction::Toggle), key(CameraAction::Hold));
        let pad_on = camera.is_on(CameraField::PadToggle);
        let stuck = camera.exists && toggle == "off" && !pad_on;
        let mut enabled = self.switch(CameraField::Enabled, camera, false, cx);
        if stuck {
            enabled = enabled.note(Tone::Warning, text("noSwitch"));
        }
        // How to take off, with the keys as they are.
        let named = |label: String, value: String| {
            div().flex().items_center().gap(px(6.)).text_size(text::SMALL).child(label).child(Key::new(value))
        };
        let mut keys = div().flex().flex_wrap().items_center().gap_x(px(18.)).gap_y(px(8.));
        if toggle != "off" {
            keys = keys.child(named(t!("settings.efmrKeys.camera.toggle"), value_name(&toggle)));
        }
        if hold != "off" {
            keys = keys.child(named(t!("settings.efmrKeys.camera.hold"), value_name(&hold)));
        }
        if pad_on && let Some(chord) = camera.word(CameraField::Pad(PadField::PadChord)) {
            keys = keys.child(named(t!("desktop.efmr.pad"), pad_value_name(PadField::PadChord, chord)));
        }
        SettingGroup::new(text("groups.flight"))
            .child(enabled)
            .when(camera.exists, |group| {
                group.child(
                    SettingRow::new("keys", t!("desktop.efmr.takeOff")).control(keys.child(keys_button("camera"))),
                )
            })
            .child(self.switch(CameraField::Follow, camera, locked, cx))
            .children(camera.number(CameraField::MoveSpeed).map(|speed| {
                let unit = text("metresPerSecond");
                Self::row(CameraField::MoveSpeed).disabled(locked).control(self.slider(
                    CameraField::MoveSpeed,
                    speed,
                    [0.5, 50., 0.5],
                    unit,
                    locked,
                    cx,
                ))
            }))
            .children(camera.number(CameraField::MouseTurn).map(|turn| {
                Self::row(CameraField::MouseTurn).disabled(locked).control(self.slider(
                    CameraField::MouseTurn,
                    turn,
                    [0.01, 1., 0.01],
                    "°",
                    locked,
                    cx,
                ))
            }))
    }

    fn lens(&self, camera: &CameraSettings, cx: &mut Context<Self>) -> SettingGroup {
        let locked = !camera.exists;
        let fov = self.number(camera, CameraField::Fov);
        let blurs = camera.has(CameraFeature::Dof);
        let blur = blurs && camera.is_on(CameraField::Dof);
        let picture = Lens {
            fov,
            blur,
            focus: self.number(camera, CameraField::DofFocus),
            far: self.number(camera, CameraField::DofFar).unwrap_or_default(),
        };
        let own = camera.number(CameraField::Fov);
        let choose = cx.listener(|page, own: &bool, _, cx| {
            let value = if *own { CameraValue::from(FOV) } else { CameraValue::from("off") };
            page.set(CameraField::Fov, value, cx);
        });
        let mut group = SettingGroup::new(text("groups.lens")).child(div().py(px(10.)).child(picture)).child(
            Self::row(CameraField::Fov).disabled(locked).control(
                line()
                    .children(own.map(|fov| self.slider(CameraField::Fov, fov, [11., 150., 1.], "°", locked, cx)))
                    .child(
                        Segmented::new("fov-source", own.is_some())
                            .option(false, text("fovGame"))
                            .disabled(locked)
                            .option(true, text("fovCustom"))
                            .disabled(locked)
                            .on_change(choose),
                    ),
            ),
        );
        if !blurs {
            return group;
        }
        group = group.child(self.feature(CameraField::Dof, CameraFeature::Dof, camera, cx));
        if blur {
            let fixed = camera.number(CameraField::DofFocus);
            let choose = cx.listener(|page, fixed: &bool, _, cx| {
                let value = if *fixed { CameraValue::from(FOCUS) } else { CameraValue::from("auto") };
                page.set(CameraField::DofFocus, value, cx);
            });
            let distance = fixed
                .map(|metres| self.slider(CameraField::DofFocus, metres, [0.5, 200., 0.5], text("metres"), locked, cx));
            group = group
                .child(
                    Self::row(CameraField::DofFocus).control(
                        line().children(distance).child(
                            Segmented::new("focus-source", fixed.is_some())
                                .option(false, text("focusAuto"))
                                .option(true, text("focusFixed"))
                                .on_change(choose),
                        ),
                    ),
                )
                .children(camera.number(CameraField::DofFar).map(|far| {
                    Self::row(CameraField::DofFar).control(self.slider(
                        CameraField::DofFar,
                        far,
                        [0., 10., 0.5],
                        "",
                        locked,
                        cx,
                    ))
                }));
        }
        group
    }

    /// The switch of a group that has keys of its own. A key that is taken keeps it from being turned on.
    fn feature(
        &self,
        field: CameraField,
        feature: CameraFeature,
        camera: &CameraSettings,
        cx: &mut Context<Self>,
    ) -> SettingRow {
        let on = camera.is_on(field);
        let blocked = camera.blocked(feature).filter(|_| !on).map(str::to_owned);
        let row = self.switch(field, camera, !camera.exists || blocked.is_some(), cx);
        match blocked {
            Some(reason) => row.note(Tone::Warning, reason),
            None => row,
        }
    }

    fn gamepad(&self, camera: &CameraSettings) -> Option<SettingGroup> {
        let pad = CameraPad::new(|field| camera.word(CameraField::Pad(field)).map(str::to_owned))?;
        let picture = Gamepad::new(pad).chord(camera.is_on(CameraField::PadToggle));
        Some(
            SettingGroup::new(t!("settings.efmrKeys.sources.cameraPad"))
                .action(keys_button("camera"))
                .child(div().py(px(14.)).child(picture)),
        )
    }
}

/// A value and where it comes from.
fn line() -> Div {
    div().flex().flex_wrap().items_center().justify_end().gap(px(10.))
}

impl SettingsPart for CameraPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        Efmr::head(&self.efmr, head.description(t!("settings.efmr.pages.cameraSummary")), cx)
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.moving = None;
        self.efmr.update(cx, |efmr, cx| efmr.show(shown, cx));
    }
}

impl Render for CameraPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(instead) = unavailable(&self.efmr, |status| status.camera.is_some(), cx) {
            return groups().child(instead);
        }
        let Some(camera) = self.efmr.read(cx).read(cx).and_then(|status| status.camera.clone()) else {
            return groups();
        };
        if camera.read_only {
            return groups().child(Notice::new(Tone::Warning, t!("backend.efmr.cameraProtected")));
        }
        groups()
            .child(self.flight(&camera, cx))
            .child(self.lens(&camera, cx))
            .children(camera.has(CameraFeature::Path).then(|| self.path(&camera, cx)))
            .children(self.gamepad(&camera).filter(|_| camera.exists))
    }
}
