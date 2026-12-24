//! How much graphics memory the textures of a game's Mods take, and making the wasteful ones
//! smaller. The core decides what may be converted; the page lets the user pick from that.

mod budget;
mod items;
mod runs;

use std::{collections::HashSet, path::PathBuf};

use qaqr_core::{
    api::{
        games::GameInfo,
        maintenance::{
            self, ConverterStatus, Flag, Outcome, RunSummary, Scope, Steps, TEXTURES_PROGRESS, TextureProgress,
            TextureReport,
        },
    },
    prefs, task,
};
use qaqr_ui::{collection::VirtualState, prelude::*};

use crate::{
    registry::{Head, SettingsPart},
    status::handler,
    work::{Loaded, act, bytes},
};

const STEPS_KEY: &str = "qaqm.textures.steps";

#[derive(Clone, Debug, PartialEq, Eq)]
enum Work {
    Scan,
    Convert,
    Restore(String),
    Discard(String),
}

pub struct TexturesPage {
    game_id: String,
    scope: Scope,
    report: Loaded<TextureReport>,
    steps: Steps,
    /// What becomes of each texture of the report with these steps.
    outcomes: Vec<Outcome>,
    filter: Option<Flag>,
    /// The textures that pass the filter, as places in the report.
    listed: Vec<usize>,
    selected: HashSet<PathBuf>,
    working: Option<Work>,
    progress: Option<TextureProgress>,
    list: VirtualState,
}

fn label(name: &str) -> String {
    t!(format!("settings.textures.{name}"))
}

/// Bytes saved, or more bytes needed.
fn change(saving: i64) -> String {
    let size = bytes(saving.unsigned_abs());
    if saving >= 0 { t!("settings.textures.saves", size = size) } else { t!("settings.textures.costs", size = size) }
}

impl TexturesPage {
    pub const FINDS: &[&str] = &[
        "settings.textures.budgetTitle",
        "settings.textures.steps.compress",
        "settings.textures.steps.downscale",
        "settings.textures.steps.mips",
        "settings.textures.runsTitle",
    ];

    pub fn new(game: &GameInfo, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            let mut changes = TEXTURES_PROGRESS.stream();
            while let Some(progress) = changes.latest().await {
                let shown = this.update(cx, |page: &mut Self, cx| {
                    if progress.game_id == page.game_id && page.working == Some(Work::Convert) {
                        page.progress = Some(progress);
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            game_id: game.id.clone(),
            scope: Scope::Enabled,
            report: Loaded::Reading,
            steps: prefs::json(STEPS_KEY).unwrap_or_default(),
            outcomes: Vec::new(),
            filter: None,
            listed: Vec::new(),
            selected: HashSet::new(),
            working: None,
            progress: None,
            list: VirtualState::new(cx),
        }
    }

    fn scan(&mut self, cx: &mut Context<Self>) {
        if self.working.is_some() {
            return;
        }
        self.working = Some(Work::Scan);
        cx.notify();
        let (game, scope) = (self.game_id.clone(), self.scope);
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || maintenance::textures_scan(&game, scope)).await;
            let _ = this.update(cx, |page, cx| {
                page.working = None;
                if result.is_ok() {
                    page.selected.clear();
                }
                page.report.receive(result, cx);
                page.plan();
                cx.notify();
            });
        })
        .detach();
    }

    /// Works out what the steps do to each texture. One that is left as it is loses its mark.
    fn plan(&mut self) {
        let Some(report) = self.report.get() else { return };
        self.outcomes = report.items.iter().map(|texture| texture.outcome(self.steps)).collect();
        let changed = |path: &PathBuf| {
            let mut all = report.items.iter().zip(&self.outcomes);
            all.any(|(texture, outcome)| outcome.plan.is_some() && texture.path == *path)
        };
        self.selected.retain(changed);
        self.sift();
    }

    fn sift(&mut self) {
        let Some(report) = self.report.get() else { return };
        let fits = |index: &usize| self.filter.is_none_or(|flag| report.items[*index].flags.contains(&flag));
        self.listed = (0..report.items.len()).filter(fits).collect();
    }

    fn set_steps(&mut self, steps: Steps, cx: &mut Context<Self>) {
        self.steps = steps;
        prefs::set_json(STEPS_KEY, &steps);
        self.plan();
        cx.notify();
    }

    fn can_convert(&self) -> bool {
        self.report.get().is_some_and(|report| matches!(report.converter, ConverterStatus::Ready { .. }))
    }

    /// The listed textures that the steps would change.
    fn convertible(&self) -> impl Iterator<Item = &PathBuf> {
        let items = self.report.get().map_or(&[][..], |report| &report.items);
        let listed =
            self.listed.iter().filter(|index| self.outcomes.get(**index).is_some_and(|outcome| outcome.plan.is_some()));
        listed.filter_map(|index| items.get(*index).map(|texture| &texture.path))
    }

    fn take_runs(&mut self, runs: Vec<RunSummary>) {
        if let Some(report) = self.report.get_mut() {
            report.runs = runs;
        }
    }

    fn convert(&mut self, cx: &mut Context<Self>) {
        if self.working.is_some() || self.selected.is_empty() {
            return;
        }
        self.working = Some(Work::Convert);
        self.progress = None;
        cx.notify();
        let (game, steps) = (self.game_id.clone(), self.steps);
        let paths: Vec<_> = self.selected.iter().cloned().collect();
        act(
            cx,
            move || maintenance::textures_optimize(&game, &paths, steps),
            |page, done, cx| {
                (page.working, page.progress) = (None, None);
                if let Some((run, runs)) = done {
                    page.take_runs(runs);
                    let mut text = t!("settings.textures.converted", count = run.replaced);
                    if run.skipped > 0 {
                        text = format!("{text} {}", t!("settings.textures.skippedChanged", count = run.skipped));
                    }
                    Toast::new(text).success().show(cx);
                }
                page.scan(cx);
            },
        );
    }

    fn restore(&mut self, run: String, cx: &mut Context<Self>) {
        if self.working.is_some() {
            return;
        }
        self.working = Some(Work::Restore(run.clone()));
        cx.notify();
        let game = self.game_id.clone();
        act(
            cx,
            move || maintenance::textures_restore(&game, &run),
            |page, done, cx| {
                page.working = None;
                let Some((result, runs)) = done else { return };
                page.take_runs(runs);
                let text = t!("settings.textures.restored", count = result.restored);
                match result.conflicts.len() {
                    0 => Toast::new(text).success().show(cx),
                    count => Toast::new(format!("{text} {}", t!("settings.textures.conflicts", count = count)))
                        .warning()
                        .show(cx),
                }
                page.scan(cx);
            },
        );
    }

    fn ask_to_discard(&mut self, run: String, window: &mut Window, cx: &mut Context<Self>) {
        let agreed = handler(cx, move |page, _, cx| page.discard(run.clone(), cx));
        let question =
            Question::new(label("discardTitle")).detail(label("discardDescription")).action(label("discard"));
        question.danger().then(window, cx, agreed);
    }

    fn discard(&mut self, run: String, cx: &mut Context<Self>) {
        if self.working.is_some() {
            return;
        }
        self.working = Some(Work::Discard(run.clone()));
        cx.notify();
        let game = self.game_id.clone();
        act(
            cx,
            move || maintenance::textures_discard(&game, &run),
            |page, runs, cx| {
                page.working = None;
                if let Some(runs) = runs {
                    page.take_runs(runs);
                    Toast::new(label("discarded")).success().show(cx);
                }
            },
        );
    }
}

impl SettingsPart for TexturesPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        let busy = self.working.is_some();
        head.action(
            Segmented::new("texture-scope", self.scope)
                .option(Scope::Enabled, label("scopeEnabled"))
                .disabled(busy)
                .option(Scope::All, label("scopeAll"))
                .disabled(busy)
                .on_change(cx.listener(|page, scope: &Scope, _, cx| {
                    page.scope = *scope;
                    page.scan(cx);
                })),
        )
        .action(
            Button::new("rescan", label("rescan"))
                .icon(Lucide::RefreshCw)
                .loading(self.working == Some(Work::Scan))
                .disabled(busy)
                .on_click(cx.listener(|page, _, _, cx| page.scan(cx))),
        )
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        // A scan reads the whole library, so it runs once and then on request.
        if shown && self.report.get().is_none() {
            self.scan(cx);
        }
    }
}

impl Render for TexturesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        if self.report.get().is_none() {
            let state = match &self.report {
                Loaded::Failed(_) => self.report.placeholder(handler(cx, |page, _, cx| page.scan(cx))),
                _ => EmptyState::new(Lucide::MemoryStick, label("scanning")).into_any_element(),
            };
            return div().size_full().pt(crate::BAR).px(px(24.)).child(state).into_any_element();
        }
        div()
            .size_full()
            .relative()
            .child(self.items(&tokens, cx))
            .children(self.actions(&tokens, cx))
            .into_any_element()
    }
}
