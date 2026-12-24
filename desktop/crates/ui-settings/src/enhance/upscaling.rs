//! Upscaling and frame generation. DLSS and XeSS do the same job, so they are one choice. What the driver can tune
//! belongs to DLSS alone: with XeSS the game's own DLSS mode decides the resolution it renders in.

use qaqr_core::api::graphics::{
    DlssFrames, DlssModel, DlssQuality, DriverChange, EnhanceView, GlobalModel, OptiScalerChange, OptiScalerStatus,
    Upscaler,
};
use qaqr_ui::prelude::*;

use super::{EnhancePage, sentences, text};

const MODELS: [DlssModel; 6] =
    [DlssModel::Inherit, DlssModel::Latest, DlssModel::K, DlssModel::L, DlssModel::M, DlssModel::Game];
const QUALITIES: [DlssQuality; 7] = [
    DlssQuality::Inherit,
    DlssQuality::Game,
    DlssQuality::Dlaa,
    DlssQuality::Quality,
    DlssQuality::Balanced,
    DlssQuality::Performance,
    DlssQuality::Ultra,
];

fn preset(letter: impl std::fmt::Display) -> String {
    t!("settings.enhance.preset", name = letter)
}

fn model_name(model: DlssModel) -> String {
    match model {
        DlssModel::Inherit => text("models.inherit"),
        DlssModel::Game => text("models.game"),
        DlssModel::Latest => text("models.latest"),
        DlssModel::K => preset('K'),
        DlssModel::L => preset('L'),
        DlssModel::M => preset('M'),
        DlssModel::Custom => String::new(),
    }
}

fn quality_name(quality: DlssQuality) -> String {
    let key = match quality {
        DlssQuality::Inherit => "inherit",
        DlssQuality::Game => "game",
        DlssQuality::Dlaa => "dlaa",
        DlssQuality::Quality => "quality",
        DlssQuality::Balanced => "balanced",
        DlssQuality::Performance => "performance",
        DlssQuality::Ultra => "ultra",
        DlssQuality::Custom => return String::new(),
    };
    text(&format!("qualities.{key}"))
}

fn frames_name(frames: DlssFrames) -> String {
    match frames {
        DlssFrames::Inherit => text("frames.inherit"),
        DlssFrames::Game => text("frames.game"),
        DlssFrames::Dynamic => text("frames.dynamic"),
        DlssFrames::Fixed(count) => format!("{count}×"),
        DlssFrames::Custom => String::new(),
    }
}

fn global_now(value: Option<String>) -> String {
    value.map(|value| t!("settings.enhance.globalNow", value = value)).unwrap_or_default()
}

/// What the last start with OptiScaler showed.
pub(super) fn last_upscaler(status: &OptiScalerStatus) -> Option<String> {
    let run = status.last_run.as_ref()?;
    let time = chrono::DateTime::from_timestamp_millis(run.time as i64)?.with_timezone(&chrono::Local);
    let time = time.format("%Y-%m-%d %H:%M");
    Some(match run.upscaler {
        Some(Upscaler::Xess) => t!("settings.enhance.lastRun.upscaler", time = time, name = "XeSS"),
        Some(Upscaler::Dlss) => t!("settings.enhance.lastRun.upscaler", time = time, name = "DLSS"),
        None => t!("settings.enhance.lastRun.idle", time = time),
    })
}

impl EnhancePage {
    /// A value of the driver's profile. One that another tool wrote has no button here and is said in words.
    fn driver_row<T: Copy + PartialEq + 'static>(
        &self,
        name: &'static str,
        value: Option<T>,
        custom: bool,
        choices: impl IntoIterator<Item = (T, String)>,
        global: String,
        change: fn(T) -> DriverChange,
        cx: &mut Context<Self>,
    ) -> SettingRow {
        let locked = self.acting.is_busy() || value.is_none();
        let mut row = SettingRow::new(name, text(&format!("{name}Title")))
            .description(sentences([text(&format!("{name}Hint")), global]));
        if custom {
            row = row.note(Tone::Info, text("custom"));
        }
        let options = choices.into_iter().fold(Segmented::new(name, value), |options, (value, label)| {
            options.option(Some(value), label).disabled(locked)
        });
        row.control(options.on_change(cx.listener(move |page, value: &Option<T>, _, cx| {
            if let Some(value) = *value {
                page.set_driver(change(value), cx);
            }
        })))
    }

    pub(super) fn upscaling(&self, view: &EnhanceView, cx: &mut Context<Self>) -> SettingGroup {
        let driver = &view.driver.state;
        let injection = view.injection.as_ref();
        let xess = injection.is_some_and(|injection| injection.settings.upscaler == Upscaler::Xess);
        let card = [&driver.gpu, &driver.driver].into_iter().flatten().cloned().collect::<Vec<_>>().join(" · ");
        let summary = text(if injection.is_some() { "upscalingSummary" } else { "upscalingDlss" });
        let mut group = SettingGroup::new(text("upscalingTitle")).description(sentences([summary, card]));
        if view.driver.error.is_some() || driver.profile.is_none() {
            let reason = view.driver.error.clone().unwrap_or_else(|| text("noProfile"));
            group = group.child(Notice::new(Tone::Warning, reason));
        }
        if let Some(injection) = injection {
            let busy = self.acting.is_busy();
            let mut row = SettingRow::new("upscaler", text("upscalerTitle")).description(text(if xess {
                "upscalerXess"
            } else {
                "upscalerHint"
            }));
            if let Some(blocked) = injection.blocked {
                row = row.note(Tone::Warning, blocked.message());
            } else if let Some(last) = last_upscaler(injection).filter(|_| injection.enabled) {
                row = row.note(Tone::Neutral, last);
            }
            group = group.child(
                row.control(
                    Segmented::new("upscaler", injection.settings.upscaler)
                        .option(Upscaler::Dlss, "DLSS")
                        .disabled(busy)
                        .option(Upscaler::Xess, "XeSS")
                        .disabled(busy || injection.blocked.is_some())
                        .on_change(cx.listener(|page, upscaler: &Upscaler, window, cx| {
                            let change = OptiScalerChange { upscaler: Some(*upscaler), ..Default::default() };
                            page.set_options(change, window, cx);
                        })),
                ),
            );
        }
        if xess {
            return group;
        }
        let profile = driver.profile.as_ref();
        let global = profile.and_then(|profile| profile.global.model).map(|model| match model {
            GlobalModel::Game => model_name(DlssModel::Game),
            GlobalModel::Latest => model_name(DlssModel::Latest),
            GlobalModel::Preset(letter) => preset(letter.to_ascii_uppercase()),
        });
        let model = profile.map(|profile| profile.model);
        let quality = profile.map(|profile| profile.quality);
        group
            .child(self.driver_row(
                "model",
                model,
                model == Some(DlssModel::Custom),
                MODELS.map(|model| (model, model_name(model))),
                global_now(global),
                |model| DriverChange { model: Some(model), ..Default::default() },
                cx,
            ))
            .child(self.driver_row(
                "quality",
                quality,
                quality == Some(DlssQuality::Custom),
                QUALITIES.map(|quality| (quality, quality_name(quality))),
                String::new(),
                |quality| DriverChange { quality: Some(quality), ..Default::default() },
                cx,
            ))
    }

    pub(super) fn frames(&self, view: &EnhanceView, cx: &mut Context<Self>) -> Option<SettingGroup> {
        let driver = &view.driver.state;
        if !view.files.frame_generation || driver.max_frames <= 1 {
            return None;
        }
        let fixed = (2..=driver.max_frames.min(6)).map(DlssFrames::Fixed);
        let choices = [DlssFrames::Inherit, DlssFrames::Game]
            .into_iter()
            .chain(fixed)
            .chain((driver.max_frames > 2).then_some(DlssFrames::Dynamic))
            .map(|frames| (frames, frames_name(frames)));
        let profile = driver.profile.as_ref();
        let frames = profile.map(|profile| profile.frames);
        let global = profile.and_then(|profile| profile.global.frames).map(frames_name);
        Some(SettingGroup::new(text("frameGenerationTitle")).child(self.driver_row(
            "frames",
            frames,
            frames == Some(DlssFrames::Custom),
            choices,
            global_now(global),
            |frames| DriverChange { frames: Some(frames), ..Default::default() },
            cx,
        )))
    }
}
