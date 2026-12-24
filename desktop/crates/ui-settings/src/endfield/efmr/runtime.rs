//! What the last start of the game logged. Reading the log takes a moment, so it waits until it is asked for.

use qaqr_core::{
    api::endfield::{self, Comparison, RuntimeBuild, RuntimeSnapshot, UidReport},
    task,
    view::efmr_keys::key_name,
};
use qaqr_ui::prelude::*;

fn text(key: &str) -> String {
    t!(format!("settings.efmr.runtime.{key}"))
}

#[derive(Default)]
enum Read {
    #[default]
    Never,
    Running,
    /// Nothing when the log could not be read.
    Done(Option<RuntimeSnapshot>),
}

#[derive(Default)]
pub struct RuntimeRecord {
    open: bool,
    read: Read,
}

fn build(build: Option<&RuntimeBuild>) -> String {
    match build {
        Some(RuntimeBuild { version, build: Some(commit) }) => format!("{version} · {commit}"),
        Some(build) => build.version.clone(),
        None => text("missing"),
    }
}

/// The parts of the profile in a mask.
fn targets(mask: Option<u32>) -> String {
    match mask {
        None => text("missing"),
        Some(0) => text("none"),
        Some(mask) => UidReport::targets(mask)
            .map(|name| t!(format!("settings.efmr.uid.{name}")))
            .collect::<Vec<_>>()
            .join(&text("separator")),
    }
}

impl RuntimeRecord {
    fn look(&mut self, cx: &mut Context<Self>) {
        self.read = Read::Running;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(endfield::efmr_runtime).await;
            let _ = this.update(cx, |this, cx| {
                this.read = Read::Done(result.ok().flatten());
                cx.notify();
            });
        })
        .detach();
    }

    fn snapshot(&self, data: &RuntimeSnapshot) -> impl IntoElement + use<> {
        let mut rows = vec![
            InfoRow::new(text("installed"), build(data.installed.as_ref())),
            InfoRow::new(text("loaded"), build(data.loaded.as_ref())),
        ];
        let told = data.loaded.is_some() && !data.partial;
        if told {
            let counts = data.scripts.map_or_else(
                || text("missing"),
                |scripts| {
                    t!(
                        "settings.efmr.runtime.counts",
                        nativeEntries = scripts.native_entries,
                        fallbackPacks = scripts.fallback_packs
                    )
                },
            );
            let old = data.scripts.is_some_and(|scripts| scripts.fallback_packs > 0);
            rows.push(InfoRow::new(text("entries"), counts).tone(if old { Tone::Warning } else { Tone::Neutral }));
            if let Some(hud) = &data.hud {
                let state = t!(format!("settings.efmr.runtime.hudState.{}", hud.state), key = key_name(&hud.key));
                rows.push(InfoRow::new(text("hud"), state));
            }
            if let Some(uid) = &data.uid {
                let verified = uid.verified.map_or_else(|| text("missing"), |count| count.to_string());
                rows.push(InfoRow::new(text("verified"), verified));
                rows.push(InfoRow::new(text("requested"), targets(uid.requested)));
                rows.push(InfoRow::new(text("confirmed"), targets(uid.confirmed)));
                if uid.seen.is_some() {
                    rows.push(InfoRow::new(text("seen"), targets(uid.seen)));
                    rows.push(InfoRow::new(text("hiddenReadback"), targets(uid.hidden_readback)));
                    rows.push(InfoRow::new(text("restored"), targets(uid.restored)));
                }
            }
        }
        let mut notes = Vec::new();
        match data.comparison {
            Comparison::VersionMismatch => notes.push((Tone::Warning, "versionMismatch")),
            Comparison::BuildMismatch => notes.push((Tone::Warning, "buildMismatch")),
            Comparison::VersionOnly => notes.push((Tone::Neutral, "versionOnly")),
            Comparison::Unknown | Comparison::Match => {}
        }
        if data.partial {
            notes.push((Tone::Neutral, "partial"));
        } else if data.loaded.is_none() {
            notes.push((Tone::Neutral, "noRecord"));
        }
        if let Some(uid) = data.uid.as_ref().filter(|_| told) {
            if uid.review == Some(true) {
                notes.push((Tone::Warning, "legacyWarning"));
            }
            if uid.seen.is_none() {
                notes.push((Tone::Neutral, "noHistory"));
            }
        }
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().flex().flex_col().children(rows))
            .children(notes.into_iter().map(|(tone, key)| Notice::new(tone, text(key))))
    }
}

impl Render for RuntimeRecord {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (running, partial) = match &self.read {
            Read::Done(Some(data)) => (false, data.partial),
            Read::Done(None) => (false, false),
            _ => (true, false),
        };
        let content = match &self.read {
            Read::Done(Some(data)) => self.snapshot(data).into_any_element(),
            Read::Done(None) => Notice::new(Tone::Warning, text("unavailable")).into_any_element(),
            _ => div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .py(px(8.))
                .children((0..3).map(|_| Skeleton::new().width(px(320.))))
                .into_any_element(),
        };
        Disclosure::new("runtime", text("show"))
            .open(self.open)
            .on_toggle(cx.listener(|this, open: &bool, _, cx| {
                this.open = *open;
                if *open {
                    this.look(cx);
                }
                cx.notify();
            }))
            .child(
                div()
                    .pb(px(10.))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(10.))
                    .child(div().w_full().child(content))
                    .child(
                        Button::new(
                            "look-again",
                            if partial { text("continue") } else { t!("settings.efmr.detectAgain") },
                        )
                        .small()
                        .loading(running)
                        .on_click(cx.listener(|this, _, _, cx| this.look(cx))),
                    ),
            )
    }
}
