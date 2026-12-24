//! The sheet that publishes one Mod: what is entered, then how it goes.

mod form;
mod progress;

use std::{collections::BTreeSet, sync::Arc};

use qaqr_core::{
    api::{
        developer::{self as api, DevPublishConfig, PublishLinks, PublishMode, PublishRequest},
        market::{self, ServerTag},
    },
    task,
    view::publish::{PublishPhase, PublishPreferences, PublishState, versions_of},
};
use qaqr_ui::{prelude::*, session::PublishTarget};

use super::{parts::LogBlock, publishing::Publishing};

const WIDTH: Pixels = px(660.);

enum Tags {
    Loading,
    Loaded(Vec<ServerTag>),
    Failed(SharedString),
}

pub struct PublishSheet {
    id: u64,
    target: PublishTarget,
    publishing: WeakEntity<Publishing>,
    preferences: PublishPreferences,
    /// Versions of the game the server knows.
    versions: Vec<SharedString>,
    version: SharedString,
    /// The user or an earlier publication chose `version`.
    version_chosen: bool,
    pak: bool,
    description: Entity<TextareaState>,
    author: SharedString,
    source: SharedString,
    adult_only: bool,
    adult_image: bool,
    tags: Tags,
    /// The ids of the chosen tags.
    chosen: BTreeSet<String>,
    /// How many tags the Mod has here.
    local_tags: usize,
    tag_filter: SharedString,
    cover: Option<Arc<Vec<u8>>>,
    tools: DevPublishConfig,
    show_tools: bool,
    log: LogBlock,
    /// Something was chosen or entered; the description is compared instead.
    dirty: bool,
    /// The user agreed to lose it.
    discard: bool,
    layer: Option<LayerHandle>,
}

impl PublishSheet {
    pub fn new(
        id: u64,
        target: PublishTarget,
        publishing: WeakEntity<Publishing>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let preferences = PublishPreferences::load(&target.game_id);
        let known = SharedString::from(preferences.last_game_version.clone());
        let placeholder = format!("{} - {}", target.character_name, target.mod_name);
        let description = cx.new(|cx| {
            let state = TextareaState::new(window, cx).placeholder(placeholder);
            state.default_value(t!("market.publish.encryptedFileHint"))
        });
        if let Some(publishing) = publishing.upgrade() {
            cx.observe(&publishing, |_, _, cx| cx.notify()).detach();
        }
        let this = Self {
            id,
            pak: target.pak,
            target,
            publishing,
            versions: Vec::new(),
            version_chosen: !known.is_empty(),
            version: if known.is_empty() { "1.0".into() } else { known },
            preferences,
            description,
            author: SharedString::default(),
            source: SharedString::default(),
            adult_only: false,
            adult_image: true,
            tags: Tags::Loading,
            chosen: BTreeSet::new(),
            local_tags: 0,
            tag_filter: SharedString::default(),
            cover: None,
            tools: DevPublishConfig::default(),
            show_tools: false,
            log: LogBlock::new(cx),
            dirty: false,
            discard: false,
            layer: None,
        };
        this.load(cx);
        this.load_tags(cx);
        this
    }

    pub fn open(this: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let (footer, closing, closed) = (this.clone(), this.clone(), this.clone());
        let target = &this.read(cx).target;
        let subtitle = format!("{} · {}", target.character_name, target.mod_name);
        let layer = Sheet::new(t!("market.publish.title"))
            .subtitle(subtitle)
            .width(WIDTH)
            .body(this.clone())
            .footer(move |_, cx| footer.update(cx, |this, cx| this.footer(cx).into_any_element()))
            .before_close(move |window, cx| closing.update(cx, |this, cx| this.may_close(window, cx)))
            .on_closed(move |_, cx| {
                let (id, publishing) = closed.update(cx, |this, _| {
                    this.layer = None;
                    (this.id, this.publishing.clone())
                });
                publishing.update(cx, |publishing, cx| publishing.closed(id, cx)).ok();
            })
            .open(window, cx);
        this.update(cx, |this, _| this.layer = Some(layer));
    }

    fn state<'a>(&self, cx: &'a App) -> Option<&'a PublishState> {
        let publishing = self.publishing.upgrade()?;
        publishing.read(cx).task(self.id).map(|task| &task.state)
    }

    fn phase(&self, cx: &App) -> PublishPhase {
        self.state(cx).map_or(PublishPhase::Form, |state| state.phase)
    }

    /// A running publication goes on in the background, an edited form asks first.
    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let described = self.description.read(cx).value() != t!("market.publish.encryptedFileHint");
        if self.phase(cx) != PublishPhase::Form || !(self.dirty || described) || self.discard {
            return true;
        }
        let this = cx.weak_entity();
        Question::new(t!("market.publish.confirmDiscard")).warning().action(t!("common.actions.close")).then(
            window,
            cx,
            move |window, cx| {
                this.update(cx, |this, cx| {
                    this.discard = true;
                    this.close(window, cx);
                })
                .ok();
            },
        );
        false
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The sheet tells this view that it was closed, so it must not be closed from inside it.
        if let Some(layer) = self.layer.take() {
            window.defer(cx, move |window, cx| layer.close(window, cx));
        }
    }

    fn load(&self, cx: &mut Context<Self>) {
        let folder = self.target.folder.clone();
        cx.spawn(async move |this, cx| {
            let cover = task::attempt(move || api::dev_get_mod_preview(&folder)).await;
            if let Ok(Some(bytes)) = cover.map(|url| url.as_deref().and_then(form::picture_bytes)) {
                this.update(cx, |this, cx| {
                    this.cover = Some(Arc::new(bytes));
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            if let Ok(tools) = task::attempt(api::dev_get_publish_config).await {
                this.update(cx, |this, cx| {
                    this.tools = tools;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
        let game_id = self.target.game_id.clone();
        cx.spawn(async move |this, cx| {
            // Without the server the usual versions are offered.
            let Ok(versions) = task::attempt(market::game_versions).await else { return };
            this.update(cx, |this, cx| {
                this.versions = versions_of(&versions, &game_id).into_iter().map(SharedString::from).collect();
                if !this.version_chosen
                    && let Some(newest) = this.versions.first()
                {
                    this.version = newest.clone();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Reads the tags of the server and chooses those the Mod has here.
    fn load_tags(&self, cx: &mut Context<Self>) {
        let folder = self.target.folder.clone();
        cx.spawn(async move |this, cx| {
            let local = task::attempt(move || api::dev_get_mod_tags(&folder)).await.unwrap_or_default();
            let tags = task::attempt(market::publish_tags).await;
            this.update(cx, |this, cx| {
                this.local_tags = local.len();
                match tags {
                    Ok(mut tags) => {
                        let known = tags.iter().filter(|tag| local.contains(&tag.name) || local.contains(&tag.id));
                        this.chosen.extend(known.map(|tag| tag.id.clone()));
                        // There are far more tags than fit, so those of the Mod come first.
                        tags.sort_by_key(|tag| !this.chosen.contains(&tag.id));
                        this.tags = Tags::Loaded(tags);
                    }
                    Err(error) => {
                        this.tags = Tags::Failed(t!("market.publish.loadTagsFailed", message = error).into());
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn reload_tags(&mut self, cx: &mut Context<Self>) {
        self.tags = Tags::Loading;
        self.load_tags(cx);
        cx.notify();
    }

    /// Runs the script. Links that are known already are kept for a repeated upload.
    fn start(&mut self, mode: PublishMode, providers: &[&str], cx: &mut Context<Self>) {
        let Some(publishing) = self.publishing.upgrade() else { return };
        let state = self.state(cx).cloned().unwrap_or_default();
        let earlier = (state.phase == PublishPhase::Publishing)
            .then(|| publishing.read(cx).task(self.id).map(|task| task.run().to_owned()))
            .flatten();
        self.preferences.remember(&self.version, &self.author, &self.source);
        self.preferences.save(&self.target.game_id);
        let (message, done, links) = match mode {
            PublishMode::Publish => ("games.launch.launching", "market.publish.success", PublishLinks::default()),
            PublishMode::SupplementLink => {
                ("market.publish.repairingLinks", "market.publish.linksRepaired", state.links.clone())
            }
            PublishMode::RetryR2 => ("market.publish.retryingR2", "market.publish.r2Retried", state.links.clone()),
        };
        let save_log = mode != PublishMode::SupplementLink;
        let mut request = PublishRequest {
            mode,
            mod_folder: Some(self.target.folder.clone()),
            character_name: self.target.character_name.clone(),
            mod_name: self.target.mod_name.clone(),
            game_id: if self.target.game_id.is_empty() { "endfield".into() } else { self.target.game_id.clone() },
            mod_mode: if self.pak { "pak" } else { "d3d" }.into(),
            author: self.author.trim().into(),
            source_url: self.source.trim().into(),
            python_path: self.tools.python_path.clone(),
            // The script asks for the image host in every mode and uses it when it uploads one.
            use_adult_image_host: true,
            ..Default::default()
        };
        match mode {
            PublishMode::Publish => {
                request.version = self.version.to_string();
                request.game_version = self.version.to_string();
                request.description = self.description.read(cx).value().to_string();
                request.is_nsfw = self.adult_only;
                request.use_adult_image_host = self.adult_image;
                request.tag_ids = self.chosen.iter().cloned().collect();
                request.winrar_path = self.tools.winrar_path.clone();
            }
            PublishMode::SupplementLink => request.providers = providers.iter().map(|name| (*name).to_owned()).collect(),
            PublishMode::RetryR2 => {
                request.mod_id = links.mod_id;
                (request.quark_link, request.baidu_link) = (links.quark.clone(), links.baidu.clone());
                request.tag_ids = self.chosen.iter().cloned().collect();
                request.winrar_path = self.tools.winrar_path.clone();
            }
        }
        self.dirty = false;
        let (id, tools) = (self.id, self.tools.clone());
        let run = publishing.update(cx, |publishing, cx| publishing.begin(id, t!(message), links, t!(done), save_log, cx));
        request.task_id = run.clone();
        cx.spawn(async move |_, cx| {
            let result = task::attempt(move || {
                if let Some(earlier) = earlier {
                    // It may have ended by itself in the meantime.
                    let _ = api::dev_cancel_publish(&earlier);
                }
                if let Err(error) = api::dev_save_publish_config(tools) {
                    log::warn!("the publishing tools were not saved: {error:#}");
                }
                api::dev_publish_mod(request)
            })
            .await;
            if let Err(error) = result {
                publishing.update(cx, |publishing, cx| publishing.fail(id, &run, error.to_string(), cx));
            }
        })
        .detach();
    }

    fn footer(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let row = div().w_full().flex().items_center().gap(px(8.));
        match self.phase(cx) {
            PublishPhase::Form => row
                .child(
                    Button::new("supplement", t!("desktop.developer.supplement")).menu(view_menu(cx, |_, _, cx| {
                        let entry = |label: &str, mode: PublishMode, providers: &'static [&'static str]| {
                            MenuItem::new(t!(label)).on_click(
                                cx.listener(move |this, _: &ClickEvent, _, cx| this.start(mode, providers, cx)),
                            )
                        };
                        Menu::new()
                            .item(entry("market.publish.fillBaidu", PublishMode::SupplementLink, &["baidu"]))
                            .item(entry("market.publish.fillQuark", PublishMode::SupplementLink, &["quark"]))
                            .item(entry("market.publish.fillBothClouds", PublishMode::SupplementLink, &["baidu", "quark"]))
                            .separator()
                            .item(entry("market.publish.fillR2", PublishMode::RetryR2, &[]))
                    })),
                )
                .child(div().flex_1())
                .child(Button::new("cancel", t!("common.actions.cancel")).on_click(cx.listener(|this, _, window, cx| {
                    if this.may_close(window, cx) {
                        this.close(window, cx);
                    }
                })))
                .child(
                    Button::new("publish", t!("market.publish.publish"))
                        .primary()
                        .icon(Lucide::Upload)
                        .disabled(self.version.trim().is_empty())
                        .on_click(cx.listener(|this, _, _, cx| this.start(PublishMode::Publish, &[], cx))),
                ),
            PublishPhase::Publishing => row.child(div().flex_1()).child(
                Button::new("minimize", t!("common.actions.minimize"))
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            ),
            phase => row
                .child(Button::new("logs", t!("market.publish.openLogs")).ghost().icon(Lucide::FolderOpen).on_click(
                    |_, _, cx| {
                        cx.spawn(async move |cx| {
                            if let Err(error) = task::attempt(api::dev_open_logs_folder).await {
                                cx.update(|cx| Toast::error(&error).show(cx));
                            }
                        })
                        .detach();
                    },
                ))
                .child(div().flex_1())
                .child(
                    Button::new("retry-r2", t!("market.publish.retryR2Only"))
                        .on_click(cx.listener(|this, _, _, cx| this.start(PublishMode::RetryR2, &[], cx))),
                )
                .map(|row| {
                    let failed = phase == PublishPhase::Failed;
                    let label = t!(if failed { "common.actions.close" } else { "common.actions.finish" });
                    let finish = Button::new("finish", label)
                        .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
                    if !failed {
                        return row.child(finish.primary());
                    }
                    let again = Button::new("again", t!("common.actions.retry")).primary().on_click(cx.listener(
                        |this, _, _, cx| {
                            let id = this.id;
                            this.publishing.update(cx, |publishing, cx| publishing.edit_again(id, cx)).ok();
                        },
                    ));
                    row.child(finish).child(again)
                }),
        }
    }
}

impl Render for PublishSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.phase(cx) {
            PublishPhase::Form => self.form(cx).into_any_element(),
            _ => self.progress(window.viewport_size().height, cx).into_any_element(),
        }
    }
}

#[cfg(feature = "preview")]
impl PublishSheet {
    pub fn preview(&mut self, tags: Vec<ServerTag>, cx: &mut Context<Self>) {
        self.versions = ["1.3", "1.2", "1.1", "1.0"].map(SharedString::from).to_vec();
        self.chosen = tags.iter().take(2).map(|tag| tag.id.clone()).collect();
        self.local_tags = 2;
        self.tags = Tags::Loaded(tags);
        let folder = std::env::var("APPDATA").map(|folder| format!("{folder}/QAQ-Revival/character-image-cache"));
        let mut files = std::fs::read_dir(folder.unwrap_or_default()).into_iter().flatten().flatten();
        self.cover = files.next().and_then(|file| std::fs::read(file.path()).ok()).map(Arc::new);
        cx.notify();
    }
}
