//! What developer mode adds to the details of a Mod: its tags, naming, and passing it on.

use std::path::PathBuf;

use qaqr_core::{
    api::{
        developer::{
            CopyModInfo, ModSuggestions, dev_copy_mod_info, dev_export_encrypted_mod, dev_import_mod_info,
            dev_load_ai_suggest_cache,
        },
        market::publish_mod_tags,
        mods::Mod,
    },
    task,
};
use qaqr_ui::{prelude::*, session::PublishTarget};

use super::section_head;
use crate::mods::{
    ai::{self, Naming},
    character::{CharacterMods, CharacterModsEvent},
    pool::{self, TagPool},
    say,
};

pub(super) struct Developer {
    mods: Entity<CharacterMods>,
    /// The folder of the Mod that the draft belongs to.
    path: Option<PathBuf>,
    /// The tags as they are being edited, not saved yet.
    tags: Vec<String>,
    typed: Entity<InputState>,
    saving: bool,
    /// Copying or importing its information.
    busy: bool,
    suggestions: Option<ModSuggestions>,
    pool: Entity<TagPool>,
    naming: Entity<Naming>,
    _subscriptions: Vec<Subscription>,
}

impl Developer {
    pub fn new(mods: &Entity<CharacterMods>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let pool = cx.new(|_| TagPool::default());
        let naming = cx.new(|_| Naming::new(mods, &pool));
        let typed = cx.new(|cx| InputState::new(window, cx));
        let subscriptions = vec![
            cx.observe(&pool, |_, _, cx| cx.notify()),
            cx.observe(&typed, |_, _, cx| cx.notify()),
            cx.observe(&naming, |this, naming, cx| {
                if let Some((path, found)) = naming.read(cx).found()
                    && this.path.as_ref() == Some(path)
                {
                    this.suggestions = Some(found.clone());
                }
                cx.notify();
            }),
            cx.subscribe(mods, |this, _, event, cx| {
                if matches!(event, CharacterModsEvent::Selected | CharacterModsEvent::DetailsChanged(_)) {
                    this.follow(cx);
                }
            }),
            cx.subscribe(&cx.session(), |this, _, event, cx| {
                if matches!(event, SessionEvent::DeveloperModeChanged) {
                    this.follow(cx);
                }
            }),
        ];
        let mut this = Self {
            mods: mods.clone(),
            path: None,
            tags: Vec::new(),
            typed,
            saving: false,
            busy: false,
            suggestions: None,
            pool,
            naming,
            _subscriptions: subscriptions,
        };
        this.follow(cx);
        this
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        if !cx.session().read(cx).developer_mode() {
            return;
        }
        let selected = self.mods.read(cx).selected();
        let (path, tags) = selected.map(|item| (item.path.clone(), item.tags.clone())).unzip();
        if self.path == path {
            return;
        }
        self.path = path.clone();
        self.tags = tags.unwrap_or_default();
        self.suggestions = None;
        self.pool.update(cx, |pool, cx| pool.read(false, cx));
        if let Some(path) = path {
            let asked = path.clone();
            cx.spawn(async move |this, cx| {
                let known = task::attempt(move || dev_load_ai_suggest_cache(&asked)).await;
                let _ = this.update(cx, |this, cx| {
                    if this.path == Some(path) && this.suggestions.is_none() {
                        this.suggestions = known.ok().flatten().filter(|known| !known.groups.is_empty());
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn selected<'a>(&self, cx: &'a App) -> Option<&'a Mod> {
        self.mods.read(cx).selected()
    }

    fn add_tag(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        let tag = tag.trim();
        if !tag.is_empty() && !self.tags.iter().any(|known| known == tag) {
            self.tags.push(tag.to_owned());
        }
        self.typed.update(cx, |typed, cx| typed.set_value("", window, cx));
        cx.notify();
    }

    fn save_tags(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.selected(cx) else { return };
        let name = item.name.clone();
        let tags = self.tags.clone();
        let game = self.mods.read(cx).game_id().to_string();
        let saved = self.mods.update(cx, |mods, cx| mods.set_tags(&name, tags.clone(), cx));
        self.saving = true;
        cx.spawn(async move |this, cx| {
            let result = match saved.await {
                Ok(()) => task::attempt(move || publish_mod_tags(&pool::admin_key(), &game, &name, &tags)).await,
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                match result {
                    Ok(published) => {
                        let place = if published { "mods.tags.savedToServerSuffix" } else { "mods.tags.savedLocallySuffix" };
                        say::success(t!("mods.tags.saved", status = t!(place)), cx);
                    }
                    Err(error) => say::error(t!("mods.tags.saveFailed", message = error), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn copy_info(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.selected(cx) else { return };
        let source = CopyModInfo {
            mod_path: item.path.clone(),
            mod_name: item.name.clone(),
            character_name: self.mods.read(cx).character().to_string(),
        };
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || dev_copy_mod_info(&source)).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(copied) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(copied.summary));
                        let cover = if copied.has_preview { "mods.metadata.coverCopied" } else { "mods.metadata.noCover" };
                        let text = t!(
                            "mods.metadata.copiedSummary",
                            sourceModName = copied.source_mod_name,
                            tagCount = copied.tags.len(),
                            previewText = t!(cover)
                        );
                        say::success(text, cx);
                    }
                    Err(error) => say::error(t!("mods.metadata.copyFailed", message = error), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn import_info(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else { return };
        self.busy = true;
        cx.spawn(async move |this, cx| {
            let asked = path.clone();
            let result = task::attempt(move || dev_import_mod_info(&asked)).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(imported) => {
                        let cover = if imported.preview.is_some() { t!("mods.metadata.withCover") } else { String::new() };
                        let text = t!(
                            "mods.metadata.importedSummary",
                            sourceModName = imported.source_mod_name,
                            tagCount = imported.tags.len(),
                            status = cover
                        );
                        if this.path == Some(path) {
                            this.tags = imported.tags;
                        }
                        say::success(text, cx);
                        this.mods.update(cx, |mods, cx| mods.reload(cx));
                    }
                    Err(error) => say::error(t!("mods.metadata.importFailed", message = error), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.selected(cx) else { return };
        let (path, name) = (item.path.clone(), item.name.clone());
        const KEY: &str = "export-mod";
        cx.spawn(async move |_, cx| {
            cx.update(|cx| Toast::new(t!("mods.export.encrypting")).key(KEY).progress(None).show(cx));
            let result = task::attempt(move || dev_export_encrypted_mod(&path, &name)).await;
            cx.update(|cx| match result {
                Ok(Some(exported)) => {
                    let size = format!("{:.1}", exported.size as f64 / 1048576.);
                    Toast::new(t!("mods.export.progress", count = size)).key(KEY).success().show(cx);
                }
                Ok(None) => Toast::dismiss(KEY, cx),
                Err(error) => Toast::new(t!("mods.export.failed", message = error)).key(KEY).danger().show(cx),
            });
        })
        .detach();
    }

    fn publish(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.selected(cx) else { return };
        let mods = self.mods.read(cx);
        let target = PublishTarget {
            game_id: mods.game_id().to_string(),
            character_name: mods.character().to_string(),
            mod_name: item.name.clone(),
            folder: item.path.clone(),
            pak: item.pak,
        };
        session::publish(target, cx);
    }

    fn tag_editor(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let typed = self.typed.read(cx).value();
        let pool = self.pool.read(cx);
        let found: Vec<String> = pool
            .tags()
            .iter()
            .filter(|tag| !typed.trim().is_empty() && tag.name.contains(typed.trim()) && !self.tags.contains(&tag.name))
            .take(12)
            .map(|tag| tag.name.clone())
            .collect();
        let changed = self.selected(cx).is_some_and(|item| item.tags != self.tags);
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                section_head(t!("mods.library.selectTags"), &tokens).child(
                    Button::new("pool", t!("mods.tags.managePool")).ghost().small().on_click(cx.listener(
                        |this, _, window, cx| pool::manage(&this.pool, window, cx),
                    )),
                ),
            )
            .when(!self.tags.is_empty(), |block| {
                block.child(chips().children(self.tags.iter().map(|tag| {
                    let removed = tag.clone();
                    Chip::new(SharedString::from(format!("own-{tag}")), tag.clone()).on_remove(cx.listener(
                        move |this, _, _, cx| {
                            this.tags.retain(|tag| *tag != removed);
                            cx.notify();
                        },
                    ))
                })))
            })
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                if event.keystroke.key == "enter" {
                                    let typed = this.typed.read(cx).value();
                                    this.add_tag(&typed, window, cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .child(TextField::of(&self.typed).small().placeholder(t!("mods.tags.addPlaceholder"))),
                    )
                    .child(
                        IconButton::new("suggest-tags", Lucide::Sparkles, t!("mods.tags.aiRecommend")).small().on_click(
                            cx.listener(|this, _, window, cx| {
                                let editor = cx.weak_entity();
                                let own = this.tags.clone();
                                let done = move |tags: Vec<String>, cx: &mut App| {
                                    let _ = editor.update(cx, |this, cx| {
                                        for tag in tags {
                                            if !this.tags.contains(&tag) {
                                                this.tags.push(tag);
                                            }
                                        }
                                        cx.notify();
                                    });
                                };
                                ai::suggest_tags(&this.mods, &this.pool, own, done, window, cx);
                            }),
                        ),
                    )
                    .child(
                        Button::new("save-tags", t!("common.actions.save"))
                            .small()
                            .loading(self.saving)
                            .disabled(!changed)
                            .on_click(cx.listener(|this, _, _, cx| this.save_tags(cx))),
                    ),
            )
            .when(!found.is_empty(), |block| {
                block.child(chips().children(found.into_iter().map(|tag| {
                    let added = tag.clone();
                    Chip::new(SharedString::from(format!("pool-{tag}")), tag).icon(Lucide::Plus).on_click(cx.listener(
                        move |this, _, window, cx| this.add_tag(&added, window, cx),
                    ))
                })))
            })
    }
}

impl Render for Developer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let running = self.naming.read(cx).is_running();
        let again = if self.suggestions.is_some() { "mods.ai.recommendAgain" } else { "mods.ai.recommend" };
        let suggestions = self.suggestions.clone().map(|found| {
            let naming = self.naming.clone();
            ai::suggestions(&found, &self.tags, cx).on_name({
                let naming = naming.clone();
                move |name, _, cx| naming.update(cx, |naming, cx| naming.use_name(None, name, cx))
            })
            .on_tags(cx.listener(|this, tags: &Vec<String>, _, cx| {
                this.tags.extend(tags.iter().filter(|tag| !this.tags.contains(tag)).cloned().collect::<Vec<_>>());
                this.save_tags(cx);
            }))
        });
        let editor = self.tag_editor(cx);
        Disclosure::new("developer", t!("desktop.mods.developer")).initially_open().child(
            div()
                .pt(px(4.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(editor)
                .child(
                    section_head(t!("mods.ai.nameTitle"), &tokens).child(
                        Button::new("suggest", t!(again)).small().icon(Lucide::Sparkles).loading(running).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.naming.update(cx, |naming, cx| naming.start(window, cx));
                            }),
                        ),
                    ),
                )
                .children(suggestions)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .child(
                            Button::new("publish", t!("mods.actions.publish"))
                                .small()
                                .icon(Lucide::Upload)
                                .on_click(cx.listener(|this, _, _, cx| this.publish(cx))),
                        )
                        .child(
                            Button::new("export", t!("mods.export.encrypted"))
                                .small()
                                .on_click(cx.listener(|this, _, _, cx| this.export(cx))),
                        )
                        .child(
                            Button::new("copy-info", t!("mods.actions.copyInfo"))
                                .small()
                                .disabled(self.busy)
                                .on_click(cx.listener(|this, _, _, cx| this.copy_info(cx))),
                        )
                        .child(
                            Button::new("import-info", t!("mods.actions.importMetadata"))
                                .small()
                                .disabled(self.busy)
                                .on_click(cx.listener(|this, _, _, cx| this.import_info(cx))),
                        ),
                ),
        )
    }
}
