//! Names and tags from a model for many Mods, one after the other.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    time::Duration,
};

use qaqr_core::{
    api::{
        characters,
        developer::{self as api, MissingTags, NamedMod, NamingCandidate, NamingTarget},
        market,
    },
    error::Result,
    task,
};
use qaqr_ui::{label::tooltip, prelude::*};

use super::{
    parts::{self, copy_text, heading},
    publishing::{Background, Publishing, Tool},
    scope::{Scope, scope_column},
};

const WIDTH: Pixels = px(860.);
/// Between two questions, so that the service does not refuse them.
const PAUSE: Duration = Duration::from_millis(1000);
const PAUSE_AFTER_ERROR: Duration = Duration::from_millis(500);
/// How often a paused run looks whether it may go on.
const PAUSED: Duration = Duration::from_millis(300);

#[derive(Clone)]
enum Outcome {
    Asking,
    Named(SharedString),
    /// It has no picture.
    Skipped,
    Failed(SharedString),
}

impl Outcome {
    fn of(result: Result<Option<NamedMod>>) -> Self {
        match result {
            Ok(None) => Self::Skipped,
            Err(error) => Self::Failed(error.to_string().into()),
            Ok(Some(named)) => {
                let tags = match named.missing_tags {
                    Some(MissingTags::EmptyPool) => t!("mods.ai.emptyTagPoolSuffix"),
                    Some(MissingTags::NoneReturned) => t!("mods.ai.noTagsReturnedSuffix"),
                    Some(MissingTags::NoneMatched) => t!("mods.ai.tagsNotMatchedSuffix"),
                    None => format!(" · {}", named.tags.join("、")),
                };
                Self::Named(format!("{}{tags}", named.name).into())
            }
        }
    }
}

struct Run {
    current: usize,
    total: usize,
    name: SharedString,
    paused: bool,
    canceled: bool,
}

pub struct NamingSheet {
    publishing: WeakEntity<Publishing>,
    game_id: String,
    game_name: SharedString,
    scope: Scope,
    scope_list: VirtualState,
    /// The Mods of the characters in the scope.
    candidates: Vec<NamingCandidate>,
    list: VirtualState,
    loading: bool,
    load_error: Option<SharedString>,
    /// Counts the times the list was asked for, so that an old answer is not shown.
    asked: u64,
    images_only: bool,
    outcomes: HashMap<PathBuf, Outcome>,
    pool: Vec<String>,
    run: Option<Run>,
}

impl NamingSheet {
    pub fn new(publishing: WeakEntity<Publishing>, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&cx.session(), |this: &mut Self, _, event: &SessionEvent, cx| {
            if *event == SessionEvent::GameSwitched && this.run.is_none() {
                this.follow_game(cx);
            }
        })
        .detach();
        let mut this = Self {
            publishing,
            game_id: String::new(),
            game_name: SharedString::default(),
            scope: Scope::default(),
            scope_list: VirtualState::new(cx),
            candidates: Vec::new(),
            list: VirtualState::new(cx),
            loading: false,
            load_error: None,
            asked: 0,
            images_only: false,
            outcomes: HashMap::new(),
            pool: Vec::new(),
            run: None,
        };
        this.follow_game(cx);
        this
    }

    pub fn open(this: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let (footer, closed) = (this.clone(), this.clone());
        this.update(cx, |this, cx| {
            if this.run.is_none() && !this.loading {
                this.load(cx);
            }
        });
        parts::sheet(t!("mods.ai.recommendAll"), &this.read(cx).game_name)
            .width(WIDTH)
            .body(this.clone())
            .footer(move |_, cx| footer.update(cx, |this, cx| this.footer(cx).into_any_element()))
            .on_closed(move |_, cx| {
                let publishing = closed.read(cx).publishing.clone();
                publishing.update(cx, |publishing, cx| publishing.tool_closed(Tool::Naming, cx)).ok();
            })
            .open(window, cx);
    }

    fn follow_game(&mut self, cx: &mut Context<Self>) {
        let session = cx.session();
        let game = session.read(cx).game();
        self.game_id = game.map(|game| game.id.clone()).unwrap_or_else(|| "unknown".into());
        self.game_name = game.map(|game| game.name.clone().into()).unwrap_or_default();
        self.scope = Scope::default();
        self.candidates.clear();
        self.outcomes.clear();
        self.load(cx);
    }

    /// Reads the characters, then the Mods of those in the scope.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.asked += 1;
        self.loading = true;
        cx.notify();
        let (asked, game_id) = (self.asked, self.game_id.clone());
        let covered = (!self.scope.is_all()).then(|| self.scope.names());
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || {
                let characters = characters::get_characters()?.characters;
                let counts: BTreeMap<String, usize> =
                    characters.into_iter().map(|character| (character.name, character.counts.mod_count)).collect();
                let names = covered.unwrap_or_else(|| counts.keys().cloned().collect());
                let candidates = api::dev_naming_candidates(&game_id, &names)?;
                Ok((counts, candidates))
            })
            .await;
            this.update(cx, |this, cx| {
                if this.asked != asked {
                    return;
                }
                this.loading = false;
                this.load_error = None;
                match result {
                    Ok((counts, candidates)) => {
                        this.scope.set(&counts);
                        if this.run.is_none() {
                            this.candidates = candidates;
                        }
                    }
                    Err(error) => this.load_error = Some(error.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn pick_scope(&mut self, character: Option<SharedString>, cx: &mut Context<Self>) {
        self.scope.pick(character);
        self.load(cx);
    }

    fn waiting(&self) -> usize {
        self.candidates.iter().filter(|candidate| !candidate.done).count()
    }

    fn count(&self, matches: impl Fn(&Outcome) -> bool) -> usize {
        self.outcomes.values().filter(|outcome| matches(outcome)).count()
    }

    fn failures(&self) -> usize {
        self.count(|outcome| matches!(outcome, Outcome::Failed(_)))
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let waiting = self.candidates.iter().filter(|candidate| !candidate.done);
        let queue: Vec<NamingTarget> = waiting.map(|candidate| candidate.target.clone()).collect();
        if queue.is_empty() || self.run.is_some() {
            return;
        }
        self.outcomes.clear();
        self.run =
            Some(Run { current: 0, total: queue.len(), name: SharedString::default(), paused: false, canceled: false });
        self.report(cx);
        let images_only = self.images_only;
        cx.spawn(async move |this, cx| {
            let pool = Self::tag_pool(&this, cx).await;
            for target in queue {
                if !Self::may_go_on(&this, cx).await {
                    break;
                }
                let (path, tags) = (target.path.clone(), pool.clone());
                if this.update(cx, |this, cx| this.asking(&target, cx)).is_err() {
                    break;
                }
                let result = task::attempt(move || api::dev_name_mod(&target, &tags, images_only)).await;
                let outcome = Outcome::of(result);
                let pause = match outcome {
                    Outcome::Failed(_) => PAUSE_AFTER_ERROR,
                    Outcome::Skipped => Duration::ZERO,
                    _ => PAUSE,
                };
                this.update(cx, |this, cx| this.answered(path, outcome, cx)).ok();
                if !pause.is_zero() {
                    cx.background_executor().timer(pause).await;
                }
            }
            this.update(cx, |this, cx| {
                this.run = None;
                this.report(cx);
            })
            .ok();
        })
        .detach();
    }

    /// The tags to choose from. Without the server there are none, and only names are suggested.
    async fn tag_pool(this: &WeakEntity<Self>, cx: &mut AsyncApp) -> Vec<String> {
        let known = this.read_with(cx, |this, _| this.pool.clone()).unwrap_or_default();
        if !known.is_empty() {
            return known;
        }
        let tags = task::attempt(market::tag_pool).await.unwrap_or_default();
        let pool: Vec<String> = tags.into_iter().map(|tag| tag.name).filter(|name| !name.is_empty()).collect();
        this.update(cx, |this, _| this.pool = pool.clone()).ok();
        pool
    }

    /// Waits while the run is paused. False once it was canceled.
    async fn may_go_on(this: &WeakEntity<Self>, cx: &mut AsyncApp) -> bool {
        loop {
            let state = this.read_with(cx, |this, _| this.run.as_ref().map(|run| (run.paused, run.canceled)));
            match state {
                Ok(Some((false, false))) => return true,
                Ok(Some((true, false))) => cx.background_executor().timer(PAUSED).await,
                _ => return false,
            }
        }
    }

    fn asking(&mut self, target: &NamingTarget, cx: &mut Context<Self>) {
        if let Some(run) = &mut self.run {
            run.current += 1;
            run.name = format!("[{}] {}", target.character_name, target.mod_name).into();
        }
        self.outcomes.insert(target.path.clone(), Outcome::Asking);
        if let Some(row) = self.candidates.iter().position(|candidate| candidate.target.path == target.path) {
            self.list.reveal(row);
        }
        self.report(cx);
    }

    fn answered(&mut self, path: PathBuf, outcome: Outcome, cx: &mut Context<Self>) {
        if matches!(outcome, Outcome::Named(_))
            && let Some(candidate) = self.candidates.iter_mut().find(|candidate| candidate.target.path == path)
        {
            candidate.done = true;
        }
        self.outcomes.insert(path, outcome);
        self.report(cx);
    }

    /// Tells the bar how it goes.
    fn report(&mut self, cx: &mut Context<Self>) {
        let paused = self.run.as_ref().is_some_and(|run| run.paused);
        let report = Background {
            tool: Tool::Naming,
            title: t!(if paused { "mods.ai.paused" } else { "mods.ai.recommendAll" }).into(),
            detail: self.run.as_ref().map_or_else(|| self.summary().into(), |run| run.name.clone()),
            fraction: self.run.as_ref().map(|run| run.current as f32 / run.total.max(1) as f32),
            running: self.run.is_some(),
            paused,
            failed: self.failures() > 0,
        };
        // The bar may have caused this, from inside an update of what the report goes to.
        let publishing = self.publishing.clone();
        cx.defer(move |cx| {
            publishing.update(cx, |publishing, cx| publishing.report(report, cx)).ok();
        });
        cx.notify();
    }

    fn summary(&self) -> String {
        t!(
            "mods.ai.batchSummary",
            doneCount = self.count(|outcome| matches!(outcome, Outcome::Named(_))),
            errorCount = self.failures(),
            filterCount = self.count(|outcome| matches!(outcome, Outcome::Skipped))
        )
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(run) = &mut self.run {
            (run.canceled, run.paused) = (true, false);
            cx.notify();
        }
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        if let Some(run) = &mut self.run {
            run.paused = !run.paused;
            self.report(cx);
        }
    }

    fn log_text(&self) -> String {
        let lines = self.candidates.iter().filter_map(|candidate| {
            let (mark, text) = match self.outcomes.get(&candidate.target.path)? {
                Outcome::Asking => return None,
                Outcome::Named(text) => ("✓", text.to_string()),
                Outcome::Skipped => ("–", t!("mods.ai.skippedWithoutPreview")),
                Outcome::Failed(error) => ("✗", error.to_string()),
            };
            Some(format!("{mark} [{}] {} {text}", candidate.target.character_name, candidate.target.mod_name))
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    fn footer(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let row = div().w_full().flex().items_center().gap(px(8.));
        let copy = (!self.outcomes.is_empty()).then(|| {
            Button::new("copy", t!("market.cloud.copyLogs"))
                .ghost()
                .icon(Lucide::Copy)
                .on_click(cx.listener(|this, _, _, cx| copy_text(this.log_text(), cx)))
        });
        if let Some(run) = &self.run {
            let (label, name) = if run.paused {
                ("common.actions.continue", Lucide::Play)
            } else {
                ("downloads.actions.pause", Lucide::Pause)
            };
            return row
                .children(copy)
                .child(div().flex_1())
                .child(
                    Button::new("cancel", t!("common.actions.cancel"))
                        .disabled(run.canceled)
                        .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                )
                .child(Button::new("pause", t!(label)).icon(name).on_click(cx.listener(|this, _, _, cx| this.pause(cx))))
                .child(
                    Button::new("background", t!("mods.ai.runInBackground")).on_click(|_, window, cx| close_layer(window, cx)),
                );
        }
        let waiting = self.waiting();
        let label = if waiting == 0 { t!("mods.ai.allProcessed") } else { t!("mods.ai.startBatch", pendingCount = waiting) };
        let images_only = Checkbox::new("images-only", self.images_only).label(t!("desktop.developer.imagesOnly")).on_change(
            cx.listener(|this, value: &bool, _, cx| {
                this.images_only = *value;
                cx.notify();
            }),
        );
        let reset = api::dev_any_named().then(|| {
            Button::new("reset", t!("mods.ai.resetRecords")).ghost().on_click(cx.listener(|this, _, _, cx| {
                if let Err(error) = api::dev_forget_named() {
                    Toast::error(&error).show(cx);
                }
                this.load(cx);
            }))
        });
        row.child(images_only).child(div().flex_1()).children(copy).children(reset).child(
            Button::new("start", label)
                .primary()
                .icon(Lucide::Sparkles)
                .disabled(waiting == 0 || self.loading)
                .on_click(cx.listener(|this, _, _, cx| this.start(cx))),
        )
    }

    fn mods(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        if let Some(error) = &self.load_error {
            let this = cx.weak_entity();
            return InlineError::new(error.clone())
                .busy(self.loading)
                .on_retry(move |_, cx| {
                    this.update(cx, |this, cx| this.load(cx)).ok();
                })
                .into_any_element();
        }
        if self.candidates.is_empty() {
            let text = t!(if self.loading { "common.status.loading" } else { "desktop.developer.upload.noMods" });
            return EmptyState::new(Lucide::Package, text).into_any_element();
        }
        let (total, waiting) = (self.candidates.len(), self.waiting());
        let queue = t!("mods.ai.batchQueue", total = total, done = total - waiting, pending = waiting);
        let list = VirtualList::new("mods", &self.list, total, cx.processor(|this: &mut Self, index, _, cx| this.row(index, cx)));
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(heading(queue, None, tokens))
            .child(div().flex_1().min_h_0().child(list.item_height(px(44.)).gap(px(0.)).padding(px(0.))))
            .into_any_element()
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let Some(candidate) = self.candidates.get(index) else { return div().into_any_element() };
        let outcome = self.outcomes.get(&candidate.target.path);
        let (name, color, text) = match outcome {
            Some(Outcome::Asking) => (Lucide::Sparkles, tokens.accent_text, Some(t!("mods.ai.analyzing").into())),
            Some(Outcome::Named(text)) => (Lucide::Check, tokens.success, Some(text.clone())),
            Some(Outcome::Skipped) => (Lucide::ImageOff, tokens.fg3, Some(t!("mods.ai.skippedWithoutPreview").into())),
            Some(Outcome::Failed(error)) => (Lucide::CircleAlert, tokens.danger, Some(error.clone())),
            None if candidate.done => (Lucide::Check, tokens.fg3, None),
            None => (Lucide::Circle, tokens.fg3.opacity(0.5), None),
        };
        let line = text.clone().map(|text: SharedString| {
            let color = if matches!(outcome, Some(Outcome::Failed(_))) { tokens.danger } else { tokens.fg2 };
            div().truncate().text_size(text::SMALL).text_color(color).child(text)
        });
        let title = div()
            .flex()
            .items_baseline()
            .gap(px(8.))
            .child(div().min_w_0().truncate().child(candidate.target.mod_name.clone()))
            .child(
                div()
                    .flex_none()
                    .text_size(text::SMALL)
                    .text_color(tokens.fg3)
                    .child(candidate.target.character_name.clone()),
            );
        div()
            .id(("candidate", index))
            .size_full()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(icon(name, px(15.), color))
            .child(div().flex_1().min_w_0().flex().flex_col().child(title).children(line))
            .when_some(text, |row, text| row.tooltip(tooltip(text)))
            .into_any_element()
    }
}

impl Render for NamingSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let running = self.run.is_some();
        let progress = self.run.as_ref().map(|run| {
            let title = t!(if run.paused { "mods.ai.paused" } else { "mods.ai.running" });
            let fraction = Some(run.current as f32 / run.total.max(1) as f32);
            parts::progress(title, Some(format!("{}/{}", run.current, run.total)), fraction, Some(run.name.to_string()), &tokens)
        });
        let result = (!running && !self.outcomes.is_empty()).then(|| {
            Notice::new(if self.failures() > 0 { Tone::Warning } else { Tone::Success }, self.summary())
        });
        let scope = scope_column(&self.scope_list, |this: &Self| &this.scope, running, Self::pick_scope, self, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(parts::columns(scope, self.mods(&tokens, cx), &tokens))
            .children(progress)
            .children(result)
    }
}

#[cfg(feature = "preview")]
impl NamingSheet {
    pub fn preview(&mut self, candidates: Vec<NamingCandidate>, cx: &mut Context<Self>) {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for candidate in &candidates {
            *counts.entry(candidate.target.character_name.clone()).or_default() += 1;
        }
        self.scope.set(&counts);
        self.load_error = None;
        let outcomes = [
            Outcome::Named("佩丽卡-海风与白裙 · 泳装、白色".into()),
            Outcome::Failed("服务没有回应：连接超时".into()),
            Outcome::Skipped,
            Outcome::Asking,
        ];
        self.outcomes = candidates.iter().skip(1).zip(outcomes).map(|(c, outcome)| (c.target.path.clone(), outcome)).collect();
        let name = candidates.get(4).map(|c| format!("[{}] {}", c.target.character_name, c.target.mod_name));
        self.run =
            Some(Run { current: 4, total: 14, name: name.unwrap_or_default().into(), paused: false, canceled: false });
        self.candidates = candidates;
        self.report(cx);
    }
}
