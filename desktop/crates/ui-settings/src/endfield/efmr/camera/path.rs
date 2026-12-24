//! Shots between recorded frames, and the dolly zoom.

use qaqr_core::api::endfield::{CameraFeature, CameraField, CameraSettings, CameraValue};
use qaqr_ui::prelude::*;

use super::{CameraPage, text};

const DOLLY: &str = "dolly_zoom";
const DISTANCE: f64 = 5.;
const TARGET: f64 = 35.;

fn defaults() -> [(CameraField, CameraValue); 3] {
    [
        (CameraField::PathMode, "normal".into()),
        (CameraField::PathSubjectDistance, DISTANCE.into()),
        (CameraField::PathTargetFov, TARGET.into()),
    ]
}

impl CameraPage {
    /// The way of the camera, shared by both modes: the switch, the length of a part and whether it starts over.
    pub(super) fn path(&self, camera: &CameraSettings, cx: &mut Context<Self>) -> SettingGroup {
        let locked = !camera.exists;
        let on = camera.is_on(CameraField::Path);
        let dolly = camera.has(CameraFeature::Dolly);
        let zooming = dolly && camera.word(CameraField::PathMode) == Some(DOLLY);
        let changed = dolly && defaults().iter().any(|(field, value)| camera.get(*field) != Some(value));
        let mut group = SettingGroup::new(text("groups.path"));
        if on && changed {
            group = group.action(
                Button::new("reset-path", text("resetPreset")).small().ghost().icon(Lucide::Undo2).on_click(
                    cx.listener(|page, _, _, cx| page.efmr.update(cx, |efmr, cx| efmr.set_camera(defaults(), cx))),
                ),
            );
        }
        group = group.child(self.feature(CameraField::Path, CameraFeature::Path, camera, cx));
        if !on {
            return group;
        }
        if dolly {
            let hint = if zooming { "hints.dollyZoom" } else { "hints.normal" };
            let choices = Segmented::new("path-mode", zooming)
                .option(false, text("normal"))
                .option(true, text("dollyZoom"))
                .on_change(cx.listener(|page, zoom: &bool, _, cx| {
                    page.set(CameraField::PathMode, if *zoom { DOLLY } else { "normal" }, cx);
                }));
            group =
                group.child(SettingRow::new("path-mode", text("path_mode")).description(text(hint)).control(choices));
        }
        if zooming {
            let rows = [
                (CameraField::PathSubjectDistance, [0.1, 1000., 0.1], text("metres")),
                (CameraField::PathTargetFov, [1., 150., 0.1], "°".to_owned()),
            ];
            for (field, range, unit) in rows {
                group = group.children(
                    camera
                        .number(field)
                        .map(|value| Self::row(field).control(self.slider(field, value, range, unit, locked, cx))),
                );
            }
        }
        let field = CameraField::PathSegment;
        let hint = if zooming { "hints.dollyDuration" } else { "hints.path_segment" };
        group
            .children(camera.number(field).map(|seconds| {
                SettingRow::new(field.name(), text(field.name())).description(text(hint)).control(self.slider(
                    field,
                    seconds,
                    [0.2, 60., 0.1],
                    text("seconds"),
                    locked,
                    cx,
                ))
            }))
            .child(self.switch(CameraField::PathLoop, camera, locked, cx))
    }
}
