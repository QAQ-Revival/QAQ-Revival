//! Names and tags a model suggests for a Mod, a tool of developer mode.
//!
//! A question takes long. Its dialog can be closed meanwhile; a message then says how it went and
//! brings the dialog back.

use std::{
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use qaqr_core::{
    api::{
        developer::{MissingTags, ModSuggestions, NamingTarget, dev_get_mod_preview, dev_suggest_names, dev_suggest_tags},
        market::{ServerTag, tag_pool},
    },
    error::{Result, bail},
    task,
};
use qaqr_ui::prelude::*;

use super::{character::CharacterMods, pool::TagPool, say};

const KEY: &str = "ai-names";
/// After this time a model is called slow.
const SLOW: u64 = 20;

/// How far a question is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Reading,
    Tags,
    Asking { with_picture: bool },
}

struct Question<T> {
    target: NamingTarget,
    title: SharedString,
    stage: Stage,
    since: Instant,
    answer: Option<Result<T, SharedString>>,
}

impl<T> Question<T> {
    fn new(target: NamingTarget, title: SharedString) -> Self {
        Self { target, title, stage: Stage::Reading, since: Instant::now(), answer: None }
    }
}

/// The names of the server's tags. Without any there is nothing to choose from.
fn pool_names(known: Rc<Vec<ServerTag>>) -> impl FnOnce() -> Result<(Vec<String>, Option<Vec<ServerTag>>)> {
    let known: Vec<_> = known.iter().map(|tag| tag.name.clone()).collect();
    move || {
        let (names, read) = if known.is_empty() {
            let tags = tag_pool().unwrap_or_default();
            (tags.iter().map(|tag| tag.name.clone()).collect(), Some(tags))
        } else {
            (known, None)
        };
        let names: Vec<_> = names.into_iter().filter(|name| !name.is_empty()).collect();
        if names.is_empty() {
            bail!(t!("mods.ai.tagPoolUnavailable"));
        }
        Ok((names, read))
    }
}

fn target_of(mods: &Entity<CharacterMods>, cx: &App) -> Option<(NamingTarget, SharedString)> {
    let mods = mods.read(cx);
    let item = mods.selected()?;
    let target = NamingTarget {
        game_id: mods.game_id().to_string(),
        character_name: mods.character().to_string(),
        mod_name: item.name.clone(),
        path: item.path.clone(),
    };
    Some((target, item.display_name.clone().into()))
}

/// The one question for names that runs or was answered last.
pub struct Naming {
    mods: Entity<CharacterMods>,
    pool: Entity<TagPool>,
    question: Option<Question<ModSuggestions>>,
    layer: Option<LayerHandle>,
    clock: Option<Task<()>>,
}

impl Naming {
    pub fn new(mods: &Entity<CharacterMods>, pool: &Entity<TagPool>) -> Self {
        Self { mods: mods.clone(), pool: pool.clone(), question: None, layer: None, clock: None }
    }

    pub fn is_running(&self) -> bool {
        self.question.as_ref().is_some_and(|question| question.answer.is_none())
    }

    /// The Mod that was asked about last, and what was suggested for it.
    pub fn found(&self) -> Option<(&PathBuf, &ModSuggestions)> {
        let question = self.question.as_ref()?;
        Some((&question.target.path, question.answer.as_ref()?.as_ref().ok()?))
    }

    /// Asks about the selected Mod, or shows the question that is still running.
    pub fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_running() {
            let Some((target, title)) = target_of(&self.mods, cx) else { return };
            self.ask(Question::new(target, title), cx);
        }
        self.open(window, cx);
    }

    fn ask(&mut self, question: Question<ModSuggestions>, cx: &mut Context<Self>) {
        let target = question.target.clone();
        self.question = Some(question);
        self.clock = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        }));
        let pool = pool_names(self.pool.read(cx).tags().clone());
        cx.spawn(async move |this, cx| {
            let result = Self::answer(&this, target, pool, cx).await;
            let _ = this.update(cx, |this, cx| {
                this.clock = None;
                if let Some(question) = &mut this.question {
                    question.answer = Some(result.map_err(|error| error.to_string().into()));
                }
                this.tell(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    async fn answer(
        this: &WeakEntity<Self>,
        target: NamingTarget,
        pool: impl FnOnce() -> Result<(Vec<String>, Option<Vec<ServerTag>>)> + Send + 'static,
        cx: &mut AsyncApp,
    ) -> Result<ModSuggestions> {
        let step = |stage: Stage, cx: &mut AsyncApp| {
            let _ = this.update(cx, |this, cx| {
                if let Some(question) = &mut this.question {
                    question.stage = stage;
                }
                cx.notify();
            });
        };
        let path = target.path.clone();
        let cover = task::attempt(move || dev_get_mod_preview(&path)).await.unwrap_or_default();
        step(Stage::Tags, cx);
        let (names, read) = task::attempt(pool).await?;
        if let Some(tags) = read {
            let _ = this.update(cx, |this, cx| this.pool.update(cx, |pool, _| pool.keep(tags)));
        }
        step(Stage::Asking { with_picture: cover.is_some() }, cx);
        let answer = task::attempt(move || dev_suggest_names(&target, &names, cover)).await?;
        if let Some(missing) = answer.missing_tags {
            let _ = this.update(cx, |_, cx| say::warning(why_no_tags(missing), cx));
        }
        Ok(answer.suggestions)
    }

    /// Says that the answer is there when nobody looks at the dialog.
    fn tell(&mut self, cx: &mut Context<Self>) {
        if self.layer.as_ref().is_some_and(|layer| layer.is_open(cx)) {
            return cx.refresh_windows();
        }
        let failed = self.question.as_ref().and_then(|question| question.answer.as_ref()?.as_ref().err()).cloned();
        let toast = match &failed {
            Some(error) => Toast::new(t!("mods.ai.failed")).danger().detail(error.clone()),
            None => Toast::new(t!("mods.ai.completed")).success(),
        };
        let this = cx.weak_entity();
        toast
            .key(KEY)
            .action(t!("common.actions.expand"), move |window, cx| {
                let _ = this.update(cx, |this, cx| this.open(window, cx));
            })
            .show(cx);
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(question) = &self.question else { return };
        if self.layer.as_ref().is_some_and(|layer| layer.is_open(cx)) {
            return;
        }
        Toast::dismiss(KEY, cx);
        let (body, foot, closed) = (cx.entity(), cx.entity(), cx.weak_entity());
        let layer = Dialog::new(t!("mods.ai.nameTitle"))
            .subtitle(question.title.clone())
            .width(px(480.))
            .body_with(move |_, cx| body.update(cx, |this, cx| this.dialog(cx)))
            .buttons(move |_, cx| {
                let this = foot.read(cx);
                let running = this.is_running();
                let again = foot.clone();
                let mut buttons =
                    vec![DialogButton::new(t!(if running { "mods.ai.runInBackground" } else { "common.actions.close" }))];
                if !running {
                    buttons.push(DialogButton::new(t!("mods.ai.recommendAgain")).primary().keep_open().on_click(
                        move |_, cx| {
                            again.update(cx, |this, cx| {
                                if let Some(question) = this.question.take() {
                                    this.ask(Question::new(question.target, question.title), cx);
                                }
                            });
                        },
                    ));
                }
                buttons
            })
            .on_closed(move |_, cx| {
                let _ = closed.update(cx, |this, cx| {
                    if this.is_running() {
                        Toast::new(t!("mods.ai.backgroundRunning")).key(KEY).progress(None).show(cx);
                    }
                });
            })
            .open(window, cx);
        self.layer = Some(layer);
    }

    fn dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(question) = &self.question else { return div().into_any_element() };
        match &question.answer {
            None => waiting(question.stage, question.since, true, cx),
            Some(Err(error)) => {
                Notice::new(Tone::Danger, t!("mods.ai.nameFailed", aiNameTaskError = error)).into_any_element()
            }
            Some(Ok(found)) => {
                let path = question.target.path.clone();
                let own = self.mods.read(cx).mods().iter().find(|item| item.path == path).map(|item| item.tags.clone());
                let (named, tagged) = (path.clone(), path);
                suggestions(found, &own.unwrap_or_default(), cx)
                    .on_name(cx.listener(move |this, name: &String, window, cx| {
                        this.use_name(Some(&named), name, cx);
                        if let Some(layer) = this.layer.take() {
                            layer.close(window, cx);
                        }
                    }))
                    .on_tags(cx.listener(move |this, tags: &Vec<String>, _, cx| this.add_tags(&tagged, tags, cx)))
                    .into_any_element()
            }
        }
    }

    /// Gives a Mod a suggested name; the selected one without a path.
    pub fn use_name(&mut self, path: Option<&PathBuf>, name: &str, cx: &mut Context<Self>) {
        self.mods.update(cx, |mods, cx| {
            let item = match path {
                Some(path) => mods.mods().iter().find(|item| item.path == *path),
                None => mods.selected(),
            };
            if let Some(mod_name) = item.map(|item| item.name.clone()) {
                mods.rename(&mod_name, name, cx).detach();
            }
        });
    }

    fn add_tags(&mut self, path: &PathBuf, tags: &[String], cx: &mut Context<Self>) {
        let saved = self.mods.update(cx, |mods, cx| {
            let item = mods.mods().iter().find(|item| item.path == *path)?;
            let (name, mut own) = (item.name.clone(), item.tags.clone());
            own.extend(tags.iter().filter(|tag| !item.tags.contains(tag)).cloned());
            Some(mods.set_tags(&name, own, cx))
        });
        let (Some(saved), count) = (saved, tags.len()) else { return };
        cx.spawn(async move |_, cx| {
            let result = saved.await;
            cx.update(|cx| match result {
                Ok(()) => say::success(t!("mods.tags.recommendedSaved", validTagsCount = count), cx),
                Err(error) => say::error(t!("mods.tags.saveException", message = error), cx),
            });
        })
        .detach();
    }
}

fn why_no_tags(missing: MissingTags) -> String {
    t!(match missing {
        MissingTags::EmptyPool => "mods.ai.noTagPool",
        MissingTags::NoneReturned => "mods.ai.noTagsInResponse",
        MissingTags::NoneMatched => "mods.ai.noMatchingTags",
    })
}

fn waiting(stage: Stage, since: Instant, names: bool, cx: &App) -> AnyElement {
    let tokens = cx.tokens();
    let seconds = since.elapsed().as_secs();
    let text = t!(match (stage, names) {
        (Stage::Reading, _) => "mods.ai.readingMod",
        (Stage::Tags, _) => "mods.ai.preparingTags",
        (Stage::Asking { with_picture: true }, true) => "mods.ai.analyzingImageAndName",
        (Stage::Asking { with_picture: false }, true) => "mods.ai.analyzingName",
        (Stage::Asking { with_picture: true }, false) => "mods.ai.analyzingImageTags",
        (Stage::Asking { with_picture: false }, false) => "mods.ai.analyzingNameTags",
    });
    div()
        .py(px(16.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.))
        .child(Spinner::new().color(tokens.accent))
        .child(text)
        .child(
            div()
                .text_size(text::SMALL)
                .text_color(tokens.fg3)
                .child(t!("mods.ai.nameElapsed", aiNameElapsedSeconds = seconds)),
        )
        .when(seconds >= SLOW, |block| {
            block.child(div().text_size(text::SMALL).text_color(tokens.fg3).child(t!("mods.ai.slowResponse")))
        })
        .into_any_element()
}

type On<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

/// The suggested names by style, and the tags.
#[derive(IntoElement)]
pub struct Suggestions {
    found: ModSuggestions,
    own: Vec<String>,
    on_name: Option<On<String>>,
    on_tags: Option<On<Vec<String>>>,
}

/// `own` are the tags the Mod has already.
pub fn suggestions(found: &ModSuggestions, own: &[String], _: &App) -> Suggestions {
    Suggestions { found: found.clone(), own: own.to_vec(), on_name: None, on_tags: None }
}

impl Suggestions {
    pub fn on_name(mut self, handler: impl Fn(&String, &mut Window, &mut App) + 'static) -> Self {
        self.on_name = Some(Rc::new(handler));
        self
    }
    pub fn on_tags(mut self, handler: impl Fn(&Vec<String>, &mut Window, &mut App) + 'static) -> Self {
        self.on_tags = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Suggestions {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let heading = |text: String| div().flex_1().text_size(text::SMALL).text_color(tokens.fg3).child(text);
        let missing: Vec<String> = self.found.tags.iter().filter(|tag| !self.own.contains(tag)).cloned().collect();
        let mut index = 0usize;
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .children(self.found.groups.iter().map(|group| {
                div().flex().flex_col().gap(px(2.)).child(heading(group.label.clone())).children(group.items.iter().map(
                    |item| {
                        index += 1;
                        let (name, handler) = (item.full_name.clone(), self.on_name.clone());
                        div()
                            .min_h(px(32.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().flex_1().min_w_0().child(item.full_name.clone()))
                            .child(Button::new(("use", index), t!("common.actions.use")).small().on_click(
                                move |_, window, cx| {
                                    if let Some(handler) = &handler {
                                        handler(&name, window, cx);
                                    }
                                },
                            ))
                    },
                ).collect::<Vec<_>>())
            }).collect::<Vec<_>>())
            .when(!self.found.tags.is_empty(), |list| {
                let all = self.on_tags.clone();
                let rest = missing.clone();
                list.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(div().flex().items_center().child(heading(t!("mods.ai.recommendedTags"))).when(
                            !missing.is_empty(),
                            |row| {
                                row.child(Button::new("all-tags", t!("mods.ai.addAll")).ghost().small().on_click(
                                    move |_, window, cx| {
                                        if let Some(handler) = &all {
                                            handler(&rest, window, cx);
                                        }
                                    },
                                ))
                            },
                        ))
                        .child(chips().children(self.found.tags.iter().map(|tag| {
                            let has = self.own.contains(tag);
                            let (one, handler) = (vec![tag.clone()], self.on_tags.clone());
                            Chip::new(SharedString::from(format!("suggested-{tag}")), tag.clone())
                                .icon(if has { Lucide::Check } else { Lucide::Plus })
                                .selected(has)
                                .disabled(has)
                                .on_click(move |_, window, cx| {
                                    if let Some(handler) = &handler {
                                        handler(&one, window, cx);
                                    }
                                })
                        }))),
                )
            })
    }
}

/// The dialog that suggests tags only.
struct TagQuestion {
    question: Question<Vec<(String, bool)>>,
    pool: Entity<TagPool>,
    own: Vec<String>,
}

impl TagQuestion {
    fn ask(&mut self, cx: &mut Context<Self>) {
        self.question.stage = Stage::Reading;
        self.question.since = Instant::now();
        self.question.answer = None;
        let target = self.question.target.clone();
        let pool = pool_names(self.pool.read(cx).tags().clone());
        cx.spawn(async move |this, cx| {
            let work = async {
                let path = target.path.clone();
                let cover = task::attempt(move || dev_get_mod_preview(&path)).await.unwrap_or_default();
                let _ = this.update(cx, |this, _| this.question.stage = Stage::Tags);
                let (names, _) = task::attempt(pool).await?;
                let with_picture = cover.is_some();
                let _ = this.update(cx, |this, _| this.question.stage = Stage::Asking { with_picture });
                let (tags, missing) = task::attempt(move || dev_suggest_tags(&target, &names, cover)).await?;
                match missing.filter(|_| tags.is_empty()) {
                    Some(missing) => Err(anyhow::Error::msg(why_no_tags(missing))),
                    None => Ok(tags),
                }
            };
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                let own = &this.own;
                let marked = |tags: Vec<String>| tags.into_iter().map(|tag| (tag.clone(), !own.contains(&tag))).collect();
                this.question.answer = Some(result.map(marked).map_err(|error: anyhow::Error| error.to_string().into()));
                cx.notify();
                cx.refresh_windows();
            });
        })
        .detach();
        // Counts the seconds while the model thinks.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let running = this.update(cx, |this, cx| {
                    cx.refresh_windows();
                    this.question.answer.is_none()
                });
                if !running.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        match &self.question.answer {
            None => waiting(self.question.stage, self.question.since, false, cx),
            Some(Err(error)) => Notice::new(Tone::Warning, error.clone()).into_any_element(),
            Some(Ok(tags)) => div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(t!("mods.ai.selectExistingTagsHint"))
                .child(chips().children(tags.iter().enumerate().map(|(index, (tag, chosen))| {
                    Chip::new(("tag", index), tag.clone()).selected(*chosen).on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Ok(tags)) = &mut this.question.answer {
                            tags[index].1 = !tags[index].1;
                        }
                        cx.notify();
                    }))
                })))
                .into_any_element(),
        }
    }
}

/// Asks for tags of the pool that fit the selected Mod, and hands the chosen ones to `done`.
pub fn suggest_tags(
    mods: &Entity<CharacterMods>,
    pool: &Entity<TagPool>,
    own: Vec<String>,
    done: impl Fn(Vec<String>, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let Some((target, title)) = target_of(mods, cx) else { return };
    let form = cx.new(|cx| {
        let mut form = TagQuestion { question: Question::new(target, title.clone()), pool: pool.clone(), own };
        form.ask(cx);
        form
    });
    let (body, done) = (form.clone(), Rc::new(done));
    Dialog::new(t!("mods.ai.tagTitle"))
        .subtitle(title)
        .small()
        .body_with(move |_, cx| body.update(cx, |form, cx| form.body(cx)))
        .buttons(move |_, cx| {
            let chosen: Option<Vec<String>> = match &form.read(cx).question.answer {
                Some(Ok(tags)) => Some(tags.iter().filter(|tag| tag.1).map(|tag| tag.0.clone()).collect()),
                Some(Err(_)) => None,
                None => return vec![DialogButton::cancel()],
            };
            let main = match chosen {
                Some(chosen) => {
                    let done = done.clone();
                    DialogButton::new(t!("mods.ai.addSelected"))
                        .primary()
                        .disabled(chosen.is_empty())
                        .on_click(move |_, cx| done(chosen.clone(), cx))
                }
                None => {
                    let form = form.clone();
                    DialogButton::new(t!("mods.ai.recommendAgain"))
                        .primary()
                        .keep_open()
                        .on_click(move |_, cx| form.update(cx, |form, cx| form.ask(cx)))
                }
            };
            vec![DialogButton::cancel(), main]
        })
        .open(window, cx);
}
