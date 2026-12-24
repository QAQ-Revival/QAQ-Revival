//! The estimate against the graphics card, and who takes the most.

use qaqr_core::api::maintenance::{GpuMemory, TextureReport};
use qaqr_ui::{label::Tone, prelude::*};

use super::{TexturesPage, label};
use crate::work::bytes;

/// What the estimate is measured against, in words.
fn reference(gpu: Option<&GpuMemory>) -> String {
    let mib = |value: u64| (value as f64 / 1_048_576.).round() as u64;
    match gpu {
        None => label("gpuUnknown"),
        Some(GpuMemory::Range { name, count, sampled, min_budget, max_budget }) => {
            let (low, high) = (mib(*min_budget), mib(*max_budget));
            let size = if low == high { format!("{low} MiB") } else { format!("{low}–{high} MiB") };
            let text = t!("settings.textures.adapterBudgets", count = count, sampled = sampled, size = size);
            if name.is_empty() { text } else { format!("{name} · {text}") }
        }
        Some(GpuMemory::Budget { name, budget, .. }) => {
            t!("settings.textures.processBudget", name = name, size = format!("{} MiB", mib(*budget)))
        }
        Some(GpuMemory::Capacity { name, bytes: size }) => {
            t!("settings.textures.capacity", name = name, size = bytes(*size))
        }
        Some(GpuMemory::Registry { name, bytes: size }) => {
            t!("settings.textures.gpu", name = name, size = bytes(*size))
        }
    }
}

/// A name, a bar and a size. The bars are measured against the largest.
fn ranking(title: String, rows: Vec<(String, u64, usize)>, tokens: &Tokens) -> impl IntoElement + use<> {
    let most = rows.first().map_or(1, |row| row.1).max(1);
    div()
        .flex_1()
        .min_w(px(260.))
        .flex()
        .flex_col()
        .gap(px(7.))
        .child(div().pb(px(3.)).text_size(text::SMALL).text_color(tokens.fg3).child(title))
        .children(rows.into_iter().enumerate().map(|(index, (name, size, files))| {
            let share = (size as f32 / most as f32).clamp(0.02, 1.);
            div()
                .id(index)
                .flex()
                .items_center()
                .gap(px(10.))
                .text_size(text::SMALL)
                .tooltip(qaqr_ui::label::tooltip(t!("settings.textures.files", count = files)))
                .child(div().flex_1().min_w_0().truncate().text_color(tokens.fg2).child(name))
                .child(
                    div()
                        .w(px(96.))
                        .h(px(4.))
                        .flex_none()
                        .rounded_full()
                        .bg(tokens.control)
                        .child(div().h_full().w(relative(share)).rounded_full().bg(tokens.fg3)),
                )
                .child(div().w(px(64.)).flex_none().text_right().text_color(tokens.fg).child(bytes(size)))
        }))
}

impl TexturesPage {
    pub(super) fn budget(&self, report: &TextureReport, tokens: &Tokens) -> impl IntoElement + use<> {
        let gpu = report.gpu.as_ref();
        let limit = gpu.map_or(0, GpuMemory::limit);
        let used = report.totals.vram;
        let share = if limit > 0 { used as f32 / limit as f32 } else { 0. };
        let over = share > 1.;
        let percent = format!("{:.1}", share * 100.);
        let line = |text: String| div().text_size(text::SMALL).line_height(px(18.)).text_color(tokens.fg3).child(text);
        let compared = gpu.map(|gpu| match gpu {
            GpuMemory::Range { .. } => t!("settings.textures.rangeShare", percent = percent),
            _ => t!("settings.textures.share", percent = percent),
        });
        let caution = gpu.map(|gpu| match gpu {
            GpuMemory::Range { .. } | GpuMemory::Budget { .. } => "processHint",
            _ => "capacityHint",
        });
        let totals = &report.totals;
        let mut summary = t!(
            "settings.textures.summary",
            counted = totals.counted,
            uncounted = totals.uncounted,
            seconds = format!("{:.1}", report.duration_ms as f64 / 1000.)
        );
        if report.problems.total() > 0 {
            summary = format!("{summary} {}", t!("settings.textures.problems", count = report.problems.total()));
        }
        let characters = report.by_character.iter().map(|row| (row.character.clone(), row.vram, row.files)).collect();
        let mods = report.by_mod.iter();
        let mods = mods.map(|row| (format!("{} / {}", row.character, row.mod_name), row.vram, row.files)).collect();
        div()
            .flex()
            .flex_col()
            .gap(px(22.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .flex_wrap()
                            .gap(px(12.))
                            .child(
                                div()
                                    .font_family(theme::FONT_DISPLAY)
                                    .text_size(text::DISPLAY)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(t!("settings.textures.estimate", size = bytes(used))),
                            )
                            .child(div().text_color(tokens.fg2).child(reference(gpu))),
                    )
                    .when(limit > 0, |lines| {
                        let tone = if over { Tone::Warning } else { Tone::Accent };
                        lines.child(ProgressBar::new(share.min(1.)).tone(tone))
                    })
                    .child(line(compared.map_or(summary.clone(), |share| format!("{share} · {summary}"))))
                    .when(over, |lines| lines.child(line(label("overBudget")).text_color(tokens.warning)))
                    .child(
                        Disclosure::new("texture-basis", t!("desktop.settings.textureBasis")).child(
                            div()
                                .pl(px(23.))
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .children(caution.map(|text| line(label(text))))
                                .child(line(label("basis"))),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(36.))
                    .gap_y(px(20.))
                    .child(ranking(label("byCharacter"), characters, tokens))
                    .child(ranking(label("byMod"), mods, tokens)),
            )
    }
}
