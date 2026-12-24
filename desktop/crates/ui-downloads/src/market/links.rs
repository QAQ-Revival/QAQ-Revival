//! Published Mods whose links no longer work, and those whose folder is gone here.

use std::collections::BTreeSet;

use qaqr_core::{
    api::developer::{self as api, BATCH_CLOUD, BatchMode, BatchRequest, BatchUpdate, CloudItem, DevPublishConfig, LogLevel},
    net, task,
    view::batch::{BatchState, failed_items, link_report},
};
use qaqr_ui::prelude::*;

use super::{
    parts::{self, ARCHIVE_PASSWORD, LogBlock, copy_text, heading},
    publishing::{Background, Publishing, Tool},
};

const WIDTH: Pixels = px(740.);
const LOG_HEIGHT: Pixels = px(200.);
/// The longest picture that is read for a row.
const PICTURE_BYTES: u64 = 20 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Broken,
    /// On the market, but not in the library any more.
    Ghosts,
}

pub struct LinksSheet {
    publishing: WeakEntity<Publishing>,
    game_id: String,
    game_name: SharedString,
    page: Page,
    state: BatchState,
    mode: BatchMode,
    broken: BTreeSet<u64>,
    ghosts: BTreeSet<u64>,
    /// What the last repair was given.
    repaired: Vec<CloudItem>,
    /// What a running deletion was given.
    deleting: BTreeSet<u64>,
    lists: [VirtualState; 2],
    log: LogBlock,
    tools: DevPublishConfig,
}

impl LinksSheet {
    pub fn new(publishing: WeakEntity<Publishing>, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            let mut updates = BATCH_CLOUD.stream();
            while let Some(update) = updates.next().await {
                let received = this.update(cx, |this, cx| {
                    if this.publishing.upgrade().is_some_and(|publishing| publishing.read(cx).owns_batch(Tool::Links)) {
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
            page: Page::default(),
            state: BatchState::default(),
            mode: BatchMode::CheckLinks,
            broken: BTreeSet::new(),
            ghosts: BTreeSet::new(),
            repaired: Vec::new(),
            deleting: BTreeSet::new(),
            lists: [VirtualState::new(cx), VirtualState::new(cx)],
            log: LogBlock::new(cx),
            tools: DevPublishConfig::default(),
        };
        this.follow_game(cx);
        this
    }

    pub fn open(this: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let (footer, closed, copied) = (this.clone(), this.clone(), this.clone());
        this.update(cx, |_, cx| {
            cx.spawn(async move |this, cx| {
                if let Ok(tools) = task::attempt(api::dev_get_publish_config).await {
                    this.update(cx, |this, _| this.tools = tools).ok();
                }
            })
            .detach();
        });
        parts::sheet(t!("market.links.checkInvalid"), &this.read(cx).game_name)
            .width(WIDTH)
            .tools(move |_, _| {
                let this = copied.clone();
                IconButton::new("copy", Lucide::Copy, t!("market.links.copyContent")).size(px(30.)).on_click(move |_, _, cx| {
                    let this = this.read(cx);
                    copy_text(link_report(&this.game_id, &this.state, &this.repaired), cx);
                })
            })
            .body(this.clone())
            .footer(move |_, cx| footer.update(cx, |this, cx| this.footer(cx).into_any_element()))
            .on_closed(move |_, cx| {
                let publishing = closed.read(cx).publishing.clone();
                publishing.update(cx, |publishing, cx| publishing.tool_closed(Tool::Links, cx)).ok();
            })
            .open(window, cx);
    }

    fn follow_game(&mut self, cx: &mut Context<Self>) {
        let session = cx.session();
        let game = session.read(cx).game();
        self.game_id = game.map(|game| game.id.clone()).unwrap_or_else(|| "endfield".into());
        self.game_name = game.map(|game| game.name.clone().into()).unwrap_or_default();
        self.state = BatchState::default();
        self.broken.clear();
        self.ghosts.clear();
        self.repaired.clear();
        cx.notify();
    }

    fn receive(&mut self, update: BatchUpdate, cx: &mut Context<Self>) {
        if let BatchUpdate::Items { ghosts, items } = &update {
            // Broken links are all chosen for repair at first. What would be deleted on the server never is.
            let ids = items.iter().map(|item| item.id).collect();
            if *ghosts {
                self.ghosts.clear();
            } else {
                self.broken = ids;
            }
        }
        let ended = matches!(update, BatchUpdate::Finished { .. });
        self.state.apply(update);
        if ended && self.mode == BatchMode::DeleteMods {
            self.forget_deleted();
        }
        self.changed(cx);
    }

    /// Takes what was deleted out of the list. What could not be deleted stays.
    fn forget_deleted(&mut self) {
        let deleting = std::mem::take(&mut self.deleting);
        let Some(result) = &self.state.result else { return };
        let failed = |item: &CloudItem| {
            result.failures.iter().any(|failure| {
                // A failure without a name concerns the whole run.
                failure.name.is_empty() || (failure.name == item.name && failure.char == item.char)
            })
        };
        if let Some(ghosts) = &mut self.state.ghosts {
            ghosts.retain(|item| !deleting.contains(&item.id) || (result.errors > 0 && failed(item)));
            let left: BTreeSet<u64> = ghosts.iter().map(|item| item.id).collect();
            self.ghosts.retain(|id| left.contains(id));
        }
    }

    /// Tells the bar how it goes and gives the script back when it has ended.
    fn changed(&mut self, cx: &mut Context<Self>) {
        let report = Background::of_batch(Tool::Links, t!("market.links.title"), &self.state);
        self.publishing.update(cx, |publishing, cx| publishing.report_batch(report, cx)).ok();
        cx.notify();
    }

    fn start(&mut self, mode: BatchMode, ids: BTreeSet<u64>, cx: &mut Context<Self>) {
        if !parts::take_script(&self.publishing, Tool::Links, cx) {
            return;
        }
        self.mode = mode;
        self.state.start(t!("games.launch.launching"), matches!(mode, BatchMode::FixLinks | BatchMode::DeleteMods));
        match mode {
            BatchMode::CheckLinks => {
                self.state.items = None;
                self.broken.clear();
            }
            BatchMode::DetectGhosts => {
                self.state.ghosts = None;
                self.ghosts.clear();
            }
            BatchMode::FixLinks => self.state.log(t!("desktop.developer.links.repairing", count = ids.len()), LogLevel::Info),
            _ => {
                self.state.log(t!("desktop.developer.links.deleting", count = ids.len()), LogLevel::Info);
                self.deleting = ids.clone();
            }
        }
        self.log.open = true;
        self.changed(cx);
        let request = BatchRequest {
            mode,
            game_id: self.game_id.clone(),
            password: ARCHIVE_PASSWORD.into(),
            python_path: self.tools.python_path.clone(),
            mod_ids: ids.into_iter().collect(),
            ..Default::default()
        };
        cx.spawn(async move |this, cx| {
            if let Err(error) = task::attempt(move || api::dev_batch_cloud_op(request)).await {
                this.update(cx, |this, cx| {
                    this.deleting.clear();
                    this.state.stop(Some(error.to_string()));
                    this.changed(cx);
                })
                .ok();
            }
        })
        .detach();
    }

    fn check(&mut self, cx: &mut Context<Self>) {
        let mode = if self.page == Page::Broken { BatchMode::CheckLinks } else { BatchMode::DetectGhosts };
        self.start(mode, BTreeSet::new(), cx);
    }

    fn repair(&mut self, items: Vec<CloudItem>, cx: &mut Context<Self>) {
        let ids: BTreeSet<u64> = items.iter().map(|item| item.id).collect();
        if !ids.is_empty() {
            self.repaired = items;
            self.start(BatchMode::FixLinks, ids, cx);
        }
    }

    fn repair_chosen(&mut self, cx: &mut Context<Self>) {
        let items = self.state.items.iter().flatten().filter(|item| self.broken.contains(&item.id));
        let items = items.cloned().collect();
        self.repair(items, cx);
    }

    fn repair_failed(&mut self, cx: &mut Context<Self>) {
        let Some(result) = &self.state.result else { return };
        let items = failed_items(&self.repaired, result);
        self.broken = items.iter().map(|item| item.id).collect();
        self.repair(items, cx);
    }

    fn delete_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (this, ids) = (cx.weak_entity(), self.ghosts.clone());
        let chosen = self.state.ghosts.iter().flatten().filter(|item| ids.contains(&item.id));
        let names: Vec<String> = chosen.map(|item| format!("[{}] {}", item.char, item.name)).collect();
        Question::new(t!("desktop.developer.links.confirmDelete", count = ids.len()))
            .detail(t!("market.links.deleteWarning"))
            .lines(names)
            .danger()
            .action(t!("common.actions.delete"))
            .then(window, cx, move |_, cx| {
                this.update(cx, |this, cx| this.start(BatchMode::DeleteMods, ids, cx)).ok();
            });
    }

    fn found(&self) -> Option<&Vec<CloudItem>> {
        if self.page == Page::Broken { self.state.items.as_ref() } else { self.state.ghosts.as_ref() }
    }

    fn chosen(&self) -> &BTreeSet<u64> {
        if self.page == Page::Broken { &self.broken } else { &self.ghosts }
    }

    fn chosen_mut(&mut self) -> &mut BTreeSet<u64> {
        if self.page == Page::Broken { &mut self.broken } else { &mut self.ghosts }
    }

    fn footer(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let running = self.state.running;
        let found = self.found().is_some_and(|items| !items.is_empty());
        let count = self.chosen().len();
        let label = if self.page == Page::Broken { "market.links.checkInvalid" } else { "market.links.checkOrphans" };
        let check = Button::new("check", t!(label))
            .loading(running && matches!(self.mode, BatchMode::CheckLinks | BatchMode::DetectGhosts))
            .disabled(running)
            .on_click(cx.listener(|this, _, _, cx| this.check(cx)));
        let act = match self.page {
            Page::Broken => Button::new("repair", t!("market.links.fixSelected", size = count))
                .primary()
                .on_click(cx.listener(|this, _, _, cx| this.repair_chosen(cx))),
            Page::Ghosts => Button::new("delete", t!("market.links.deleteSelected", size = count))
                .danger()
                .icon(Lucide::Trash)
                .on_click(cx.listener(|this, _, window, cx| this.delete_chosen(window, cx))),
        };
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1())
            .child(if found { check } else { check.primary() })
            .when(found, |row| row.child(act.disabled(running || count == 0)))
    }

    fn list(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let ghosts = self.page == Page::Ghosts;
        let (hint, sound) = if ghosts {
            ("desktop.developer.links.ghostsHint", "market.links.noOrphans")
        } else {
            ("desktop.developer.links.brokenHint", "market.links.allHealthy")
        };
        let Some(items) = self.found() else {
            let text = t!(if self.state.running { "common.status.loading" } else { hint });
            return EmptyState::new(if ghosts { Lucide::Ghost } else { Lucide::Link2Off }, text).into_any_element();
        };
        if items.is_empty() {
            return EmptyState::new(Lucide::CircleCheck, t!(sound)).into_any_element();
        }
        let chosen = self.chosen().len();
        let title = if ghosts {
            t!("market.links.deleteWarning")
        } else {
            t!("desktop.developer.links.chosen", count = chosen, total = items.len())
        };
        let all = Checkbox::new("all", chosen == items.len())
            .mixed(chosen > 0 && chosen < items.len())
            .label(t!("common.actions.selectAll"))
            .disabled(self.state.running)
            .on_change(cx.listener(|this, value: &bool, _, cx| {
                let ids = this.found().into_iter().flatten().map(|item| item.id).collect();
                *this.chosen_mut() = if *value { ids } else { BTreeSet::new() };
                cx.notify();
            }));
        let list = VirtualList::new(
            ("items", ghosts as usize),
            &self.lists[ghosts as usize],
            items.len(),
            cx.processor(|this: &mut Self, index, _, cx| this.row(index, cx)),
        );
        let list = list.item_height(px(if ghosts { 46. } else { 34. })).gap(px(0.)).padding(px(0.));
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(heading(title, Some(all.into_any_element()), tokens))
            .child(div().flex_1().min_h_0().child(list))
            .into_any_element()
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let Some(item) = self.found().and_then(|items| items.get(index)) else { return div().into_any_element() };
        let id = item.id;
        let tone = if item.baidu_broken && item.quark_broken { Tone::Danger } else { Tone::Warning };
        let picture = (self.page == Page::Ghosts).then(|| {
            let place = div().size(px(36.)).flex_none();
            if item.image_url.is_empty() {
                let empty = icon(Lucide::Image, px(14.), tokens.fg3);
                return place.rounded(radius::CHIP).bg(tokens.control).flex().items_center().justify_center().child(empty);
            }
            let url = item.image_url.clone();
            place.child(Picture::loaded(url.clone(), move || net::get(&url).bytes(PICTURE_BYTES)).rounded(radius::CHIP))
        });
        let choice = Checkbox::new(("item", index), self.chosen().contains(&id))
            .label(format!("[{}] {}", item.char, item.name))
            .disabled(self.state.running)
            .on_change(cx.listener(move |this, _: &bool, _, cx| {
                let chosen = this.chosen_mut();
                if !chosen.remove(&id) {
                    chosen.insert(id);
                }
                cx.notify();
            }));
        div()
            .size_full()
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .children(picture)
            .child(div().flex_1().min_w_0().child(choice))
            .child(div().flex_none().text_size(text::SMALL).text_color(tokens.fg3).child(format!("#{id}")))
            .when(item.pinned, |row| row.child(Badge::new(t!("characters.actions.pinShort"))))
            .when(!item.reason.is_empty(), |row| row.child(Badge::new(item.reason.clone()).tone(tone)))
            .into_any_element()
    }
}

impl Render for LinksSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let state = &self.state;
        let mut pages = Segmented::new("page", self.page).option(Page::Broken, t!("desktop.developer.links.broken"));
        if let Some(items) = &state.items {
            pages = pages.count(items.len().to_string());
        }
        pages = pages.option(Page::Ghosts, t!("desktop.developer.links.ghosts"));
        if let Some(items) = &state.ghosts {
            pages = pages.count(items.len().to_string());
        }
        let pages = pages.on_change(cx.listener(|this, page: &Page, _, cx| {
            this.page = *page;
            cx.notify();
        }));
        let result = state.result.as_ref().filter(|_| !state.running).map(|result| {
            let repaired = self.mode == BatchMode::FixLinks;
            let again = (result.errors > 0 && repaired && !self.repaired.is_empty()).then(|| {
                Button::new("again", t!("market.links.retryFill"))
                    .small()
                    .tooltip(t!("market.links.pendingKept", lastFixItemsCount = self.repaired.len()))
                    .on_click(cx.listener(|this, _, _, cx| this.repair_failed(cx)))
                    .into_any_element()
            });
            let key = if repaired { "market.links.fixCompleted" } else { "market.cloud.resultSummary" };
            parts::batch_result(t!(key, success = result.success, errors = result.errors), result, again)
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(div().flex().flex_none().child(pages))
            .child(div().flex_1().min_h_0().child(self.list(&tokens, cx)))
            .children(parts::batch_progress(&self.state, &tokens))
            .children(result)
            .children(parts::batch_log(
                &self.log,
                LOG_HEIGHT,
                |this: &mut Self| &mut this.log,
                |this| &this.state,
                self.state.logs.len(),
                cx,
            ))
    }
}

#[cfg(feature = "preview")]
impl LinksSheet {
    pub fn preview(&mut self, ghosts: bool, cx: &mut Context<Self>) {
        self.page = if ghosts { Page::Ghosts } else { Page::Broken };
        self.state.start(String::new(), false);
        cx.notify();
    }
}
