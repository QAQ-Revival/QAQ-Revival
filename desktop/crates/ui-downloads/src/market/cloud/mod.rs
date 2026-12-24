//! Uploading many Mods to the cloud drives, comparing the drives with the market, and repairing
//! what the market has.

mod compare;
mod repair;
mod upload;

use std::collections::{BTreeMap, BTreeSet};

use qaqr_core::{
    api::{
        characters::{self, LocalMod},
        developer::{self as api, BATCH_CLOUD, BatchMode, BatchRequest, DevPublishConfig, LogLevel, MissingImages},
        market,
    },
    error::Result,
    net::qaqm,
    prefs, task,
    view::batch::{BatchState, ModChoice},
};
use qaqr_ui::prelude::*;

use super::{
    parts::{self, ARCHIVE_PASSWORD, LogBlock, heading},
    publishing::{Background, Publishing, Tool},
    scope::{Scope, scope_column},
};

const WIDTH: Pixels = px(860.);
const LOG_HEIGHT: Pixels = px(190.);
const ADMIN_KEY: &str = "qaqm-dev-admin-key";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Upload,
    Compare,
    Repair,
}

enum Images {
    Idle,
    Running,
    Done(MissingImages),
    Failed(SharedString),
}

pub struct CloudSheet {
    publishing: WeakEntity<Publishing>,
    game_id: String,
    game_name: SharedString,
    page: Page,
    scope: Scope,
    scope_list: VirtualState,
    /// All Mods of the game, by character.
    mods: Vec<LocalMod>,
    /// Which of them the scope covers, and how many each character has.
    shown: Vec<usize>,
    sections: Vec<usize>,
    mods_list: VirtualState,
    loading: bool,
    load_error: Option<SharedString>,
    choice: ModChoice,
    overwrite: bool,
    state: BatchState,
    /// The ids of unpublished Mods that are to be published.
    pending: BTreeSet<u64>,
    items_list: VirtualState,
    admin_key: SharedString,
    images: Images,
    log: LogBlock,
    tools: DevPublishConfig,
}

impl CloudSheet {
    pub fn new(publishing: WeakEntity<Publishing>, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            let mut updates = BATCH_CLOUD.stream();
            while let Some(update) = updates.next().await {
                let received = this.update(cx, |this, cx| {
                    if this.publishing.upgrade().is_some_and(|publishing| publishing.read(cx).owns_batch(Tool::Cloud)) {
                        this.receive(update, cx);
                    }
                });
                if received.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.subscribe(&cx.session(), |this: &mut Self, _, event: &SessionEvent, cx| {
            if *event == SessionEvent::GameSwitched && !this.state.running {
                this.follow_game(cx);
            }
        })
        .detach();
        let mut this = Self {
            publishing,
            game_id: String::new(),
            game_name: SharedString::default(),
            page: Page::Upload,
            scope: Scope::default(),
            scope_list: VirtualState::new(cx),
            mods: Vec::new(),
            shown: Vec::new(),
            sections: Vec::new(),
            mods_list: VirtualState::new(cx),
            loading: false,
            load_error: None,
            choice: ModChoice::default(),
            overwrite: false,
            state: BatchState::default(),
            pending: BTreeSet::new(),
            items_list: VirtualState::new(cx),
            admin_key: prefs::get(ADMIN_KEY).unwrap_or_default().into(),
            images: Images::Idle,
            log: LogBlock::new(cx),
            tools: DevPublishConfig::default(),
        };
        this.follow_game(cx);
        this
    }

    pub fn open(this: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let (footer, closed) = (this.clone(), this.clone());
        this.update(cx, |this, cx| {
            if !this.state.running && !this.loading {
                this.load(cx);
            }
        });
        parts::sheet(t!("market.cloud.batchTitle"), &this.read(cx).game_name)
            .width(WIDTH)
            .body(this.clone())
            .footer(move |_, cx| footer.update(cx, |this, cx| this.footer(cx).into_any_element()))
            .on_closed(move |_, cx| {
                let publishing = closed.read(cx).publishing.clone();
                publishing.update(cx, |publishing, cx| publishing.tool_closed(Tool::Cloud, cx)).ok();
            })
            .open(window, cx);
    }

    /// Starts over with the current game.
    fn follow_game(&mut self, cx: &mut Context<Self>) {
        let session = cx.session();
        let game = session.read(cx).game();
        self.game_id = game.map(|game| game.id.clone()).unwrap_or_else(|| "endfield".into());
        self.game_name = game.map(|game| game.name.clone().into()).unwrap_or_default();
        self.scope = Scope::default();
        self.choice = ModChoice::default();
        self.state = BatchState::default();
        self.pending.clear();
        self.mods.clear();
        self.arrange();
        self.load(cx);
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let game_id = self.game_id.clone();
        self.loading = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mods = task::attempt(local_mods).await;
            // Characters without Mods here may still have some in the cloud.
            let known = task::attempt(characters::get_characters).await;
            let tools = task::attempt(api::dev_get_publish_config).await;
            this.update(cx, |this, cx| {
                if this.game_id != game_id {
                    return;
                }
                this.loading = false;
                this.tools = tools.unwrap_or_default();
                let known = known.map(|list| list.characters).unwrap_or_default();
                let mut counts: BTreeMap<String, usize> = known.into_iter().map(|character| (character.name, 0)).collect();
                match mods {
                    Ok(mods) => (this.mods, this.load_error) = (mods, None),
                    Err(error) => this.load_error = Some(error.to_string().into()),
                }
                for local in &this.mods {
                    *counts.entry(local.character_name.clone()).or_default() += 1;
                }
                this.scope.set(&counts);
                this.arrange();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Works out what the list shows. `mods` is ordered by character.
    fn arrange(&mut self) {
        self.shown.clear();
        self.sections.clear();
        let mut last = None;
        for (index, local) in self.mods.iter().enumerate() {
            if !self.scope.covers(&local.character_name) {
                continue;
            }
            if last != Some(&local.character_name) {
                self.sections.push(0);
                last = Some(&local.character_name);
            }
            self.shown.push(index);
            if let Some(count) = self.sections.last_mut() {
                *count += 1;
            }
        }
    }

    fn pick_scope(&mut self, character: Option<SharedString>, cx: &mut Context<Self>) {
        self.scope.pick(character);
        self.choice = ModChoice::default();
        self.arrange();
        cx.notify();
    }

    fn chosen(&self) -> impl Iterator<Item = &LocalMod> {
        self.shown.iter().map(|index| &self.mods[*index]).filter(|local| self.choice.contains(local))
    }

    fn receive(&mut self, update: api::BatchUpdate, cx: &mut Context<Self>) {
        if matches!(update, api::BatchUpdate::Items { .. }) {
            self.pending.clear();
        }
        self.state.apply(update);
        self.changed(cx);
    }

    /// Tells the bar how it goes and gives the script back when it has ended.
    fn changed(&mut self, cx: &mut Context<Self>) {
        let report = Background::of_batch(Tool::Cloud, t!("market.cloud.batchTitle"), &self.state);
        self.publishing.update(cx, |publishing, cx| publishing.report_batch(report, cx)).ok();
        cx.notify();
    }

    fn request(&self, mode: BatchMode) -> BatchRequest {
        BatchRequest {
            mode,
            game_id: self.game_id.clone(),
            characters: self.scope.names(),
            password: ARCHIVE_PASSWORD.into(),
            force: self.overwrite,
            python_path: self.tools.python_path.clone(),
            ..Default::default()
        }
    }

    fn start(&mut self, request: BatchRequest, keep_logs: bool, cx: &mut Context<Self>) {
        if !parts::take_script(&self.publishing, Tool::Cloud, cx) {
            return;
        }
        if request.mode != BatchMode::ListCloud {
            self.state.items = None;
        }
        self.state.start(t!("games.launch.launching"), keep_logs);
        self.log.open = true;
        self.changed(cx);
        cx.spawn(async move |this, cx| {
            if let Err(error) = task::attempt(move || api::dev_batch_cloud_op(request)).await {
                this.update(cx, |this, cx| {
                    this.state.stop(Some(error.to_string()));
                    this.changed(cx);
                })
                .ok();
            }
        })
        .detach();
    }

    fn footer(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let running = self.state.running;
        let row = div().w_full().flex().items_center().gap(px(8.));
        let overwrite = Checkbox::new("overwrite", self.overwrite)
            .label(t!("market.cloud.forceOverwrite"))
            .disabled(running)
            .on_change(cx.listener(|this, value: &bool, _, cx| {
                this.overwrite = *value;
                cx.notify();
            }));
        match self.page {
            Page::Upload => {
                let count = self.chosen().count();
                row.child(overwrite)
                .child(div().flex_1())
                .child(
                    Button::new("sync", t!("market.cloud.uploadMissing")).disabled(running).on_click(
                        cx.listener(|this, _, _, cx| this.start(this.request(BatchMode::SyncUpload), false, cx)),
                    ),
                )
                .child(
                    Button::new("with-picture", t!("market.cloud.uploadWithImages"))
                        .disabled(running || count == 0)
                        .on_click(cx.listener(|this, _, _, cx| this.upload_missing_with_picture(cx))),
                )
                .child(
                    Button::new("upload", t!("desktop.developer.upload.all", count = count))
                        .primary()
                        .icon(Lucide::Upload)
                        .disabled(running || count == 0)
                        .on_click(cx.listener(|this, _, _, cx| this.upload(cx))),
                )
            }
            Page::Compare => {
                let compared = self.state.items.is_some();
                let compare = Button::new("compare", t!("market.cloud.compare")).disabled(running).loading(running && !compared).on_click(
                    cx.listener(|this, _, _, cx| this.start(this.request(BatchMode::ListCloud), false, cx)),
                );
                let row = row.child(div().flex_1());
                if self.pending.is_empty() {
                    row.child(if compared { compare } else { compare.primary() })
                } else {
                    row.child(compare).child(
                        Button::new("publish", t!("desktop.developer.publishChosen", count = self.pending.len()))
                            .primary()
                            .disabled(running)
                            .on_click(cx.listener(|this, _, _, cx| this.publish_pending(cx))),
                    )
                }
            }
            Page::Repair => row.child(overwrite).child(div().flex_1()).child(
                Button::new("replace", t!("market.cloud.replaceLinks"))
                    .disabled(running)
                    .on_click(cx.listener(|this, _, _, cx| this.start(this.request(BatchMode::Replace), false, cx))),
            ),
        }
    }
}

/// The Mods of every character, by character and name.
fn local_mods() -> Result<Vec<LocalMod>> {
    let mut mods = characters::dev_list_local_mods(&[])?;
    mods.sort_by(|left, right| {
        (&left.character_name, &left.mod_name).cmp(&(&right.character_name, &right.mod_name))
    });
    Ok(mods)
}

impl Render for CloudSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let pages = Segmented::new("page", self.page)
            .option(Page::Upload, t!("desktop.developer.upload.title"))
            .option(Page::Compare, t!("market.cloud.compare"))
            .option(Page::Repair, t!("desktop.developer.repair"))
            .on_change(cx.listener(|this, page: &Page, _, cx| {
                this.page = *page;
                cx.notify();
            }));
        let page = match self.page {
            Page::Upload => self.upload_page(&tokens, cx),
            Page::Compare => self.compare_page(&tokens, cx),
            Page::Repair => self.repair_page(&tokens, cx),
        };
        let scope = scope_column(&self.scope_list, |this: &Self| &this.scope, self.state.running, Self::pick_scope, self, cx);
        let state = &self.state;
        let result = state.result.as_ref().filter(|_| !state.running).map(|result| {
            let title = t!("market.cloud.resultSummary", success = result.success, errors = result.errors);
            parts::batch_result(title, result, None)
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(div().flex().flex_none().child(pages))
            .child(parts::columns(scope, page, &tokens))
            .children(parts::batch_progress(state, &tokens))
            .children(result)
            .children(parts::batch_log(
                &self.log,
                LOG_HEIGHT,
                |this: &mut Self| &mut this.log,
                |this| &this.state,
                state.logs.len(),
                cx,
            ))
    }
}

#[cfg(feature = "preview")]
impl CloudSheet {
    pub fn preview(&mut self, mods: Vec<LocalMod>, compare: bool, cx: &mut Context<Self>) {
        let mut counts: BTreeMap<String, usize> = [("陈千语".to_owned(), 0)].into();
        for local in &mods {
            *counts.entry(local.character_name.clone()).or_default() += 1;
        }
        self.scope.set(&counts);
        (self.mods, self.load_error) = (mods, None);
        self.page = if compare { Page::Compare } else { Page::Upload };
        if let Some(local) = self.mods.get(1) {
            self.choice.toggle(&local.clone());
        }
        self.arrange();
        self.state.start(String::new(), false);
        cx.notify();
    }
}
