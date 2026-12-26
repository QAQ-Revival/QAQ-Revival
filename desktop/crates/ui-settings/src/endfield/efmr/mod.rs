//! EFMR, the native Vulkan loader. It reads its settings at the start of the game and on a reload.

pub mod camera;
mod diagnostics;
pub mod keys;
mod mods;
mod overview;
mod runtime;
pub(super) mod state;
pub mod view;

use qaqr_core::api::endfield::{NativeOptions, OptionField};
use qaqr_ui::prelude::*;

use self::state::Efmr;
use crate::registry::PageDef;

pub fn pages() -> Vec<PageDef> {
    vec![
        PageDef::game("efmr", |_, window, cx| cx.new(|cx| overview::OverviewPage::new(window, cx)).into()).finds(
            "",
            &[
                "settings.efmr.install",
                "settings.efmr.components",
                "settings.efmr.options.block_log_upload",
                "settings.efmr.runtime.show",
                "settings.efmr.dataFolder",
                "settings.efmr.modsFolder",
            ],
        ),
        PageDef::game("efmr-native", |_, window, cx| cx.new(|cx| mods::ModsPage::new(window, cx)).into()).finds(
            "",
            &[
                "settings.efmr.options.menu",
                "settings.efmr.options.proportions",
                "settings.efmr.options.lod0",
                "settings.efmr.options.no_fade",
                "settings.efmr.options.glow",
                "settings.efmr.options.rain",
                "settings.efmr.options.translucency",
                "settings.efmr.options.texture_max_size",
            ],
        ),
        PageDef::game("efmr-view", |_, window, cx| cx.new(|cx| view::ViewPage::new(window, cx)).into()).finds(
            "",
            &[
                "settings.efmr.options.outline",
                "settings.efmr.options.outline_color",
                "settings.efmr.options.outline_width",
                "settings.efmr.options.groups.weather",
                "settings.efmr.options.radial_blur",
                "settings.efmr.uid.title",
                "settings.efmr.uid.watermark",
                "settings.efmr.uid.menuName",
            ],
        ),
        PageDef::game("efmr-camera", |_, window, cx| cx.new(|cx| camera::CameraPage::new(window, cx)).into()).finds(
            "",
            &[
                "settings.efmr.camera.enabled",
                "settings.efmr.camera.follow",
                "settings.efmr.camera.move_speed",
                "settings.efmr.camera.mouse_turn",
                "settings.efmr.camera.fov",
                "settings.efmr.camera.dof",
                "settings.efmr.camera.dof_focus",
                "settings.efmr.camera.path",
                "settings.efmr.camera.path_mode",
                "settings.efmr.camera.dollyZoom",
            ],
        ),
        PageDef::game("efmr-hotkeys", |_, window, cx| cx.new(|cx| keys::KeysPage::new(window, cx)).into())
            .wide()
            .finds(
                "framework",
                &[
                    "settings.efmrKeys.actions.reload",
                    "settings.efmrKeys.actions.hud_key",
                    "settings.efmrKeys.actions.mods_key",
                    "settings.efmrKeys.actions.outline_key",
                    "settings.efmrKeys.actions.capture",
                ],
            )
            .finds("camera", &["settings.efmrKeys.sources.camera", "settings.efmrKeys.sources.cameraPad"])
            .finds("mod", &["settings.efmrKeys.sources.mod", "settings.efmr.options.menu_only"])
            .finds("conflict", &["settings.efmrKeys.conflictsTitle"]),
        PageDef::game("efmr-diagnostics", |_, window, cx| {
            cx.new(|cx| diagnostics::DiagnosticsPage::new(window, cx)).into()
        })
        .finds(
            "",
            &[
                "desktop.efmr.diagnostics.log",
                "desktop.efmr.diagnostics.probe",
                "desktop.efmr.diagnostics.hunting",
                "desktop.efmr.diagnostics.arguments",
                "desktop.efmr.diagnostics.luminance",
                "desktop.efmr.diagnostics.shaders",
                "desktop.efmr.diagnostics.dispatches",
                "desktop.efmr.diagnostics.streamline",
                "desktop.efmr.diagnostics.statistics",
                "desktop.efmr.diagnostics.slow",
                "desktop.efmr.diagnostics.features",
                "desktop.efmr.diagnostics.samples",
                "desktop.efmr.diagnostics.menu",
                "desktop.efmr.diagnostics.controls",
            ],
        ),
    ]
}

/// An option that is on or off.
fn switch_row<P>(efmr: &Entity<Efmr>, field: OptionField, options: &NativeOptions, _: &Context<P>) -> SettingRow {
    let name = field.name();
    let efmr = efmr.downgrade();
    let explain = !matches!(
        field,
        OptionField::Glow | OptionField::Outline | OptionField::RadialBlur | OptionField::BlockLogUpload
    );
    SettingRow::new(name, t!(format!("settings.efmr.options.{name}")))
        .when(explain, |row| row.description(t!(format!("settings.efmr.options.hints.{name}"))))
        .control(Switch::new(name, options.is_on(field)).on_change(move |on: &bool, _, cx| {
            let value = if *on { "on" } else { "off" };
            let _ = efmr.update(cx, |efmr, cx| efmr.set_option(field, value, cx));
        }))
}

/// Leads to the page that changes keys, at one of its parts.
fn keys_button(part: &'static str) -> Button {
    Button::new("open-keys", t!("settings.efmr.openKeys"))
        .small()
        .icon(Lucide::Keyboard)
        .on_click(move |_, _, cx| session::open(Route::GameSettings(Some(format!("efmr-hotkeys:{part}").into())), cx))
}
