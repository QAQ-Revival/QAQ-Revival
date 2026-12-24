//! The tags of the market's server, a tool of developer mode.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use qaqr_core::{
    api::market::{ServerTag, create_tag, delete_tag, tag_pool, update_tag},
    error::Result,
    prefs, task,
};
use qaqr_ui::{
    prelude::*,
    theme::{parse_hex, to_hex},
};

use super::say;

const ADMIN_KEY: &str = "qaqm-dev-admin-key";
/// A pool this young is not read again.
const FRESH: Duration = Duration::from_secs(30);
const NEW_COLOR: &str = "#6366f1";

pub fn admin_key() -> String {
    prefs::get(ADMIN_KEY).unwrap_or_default()
}

#[derive(Default)]
pub struct TagPool {
    tags: Rc<Vec<ServerTag>>,
    read_at: Option<Instant>,
    reading: bool,
}

impl TagPool {
    pub fn tags(&self) -> &Rc<Vec<ServerTag>> {
        &self.tags
    }

    /// Reads the pool unless it is fresh. What is known stays when that fails.
    pub fn read(&mut self, force: bool, cx: &mut Context<Self>) {
        let fresh = self.read_at.is_some_and(|read| read.elapsed() < FRESH);
        if self.reading || (fresh && !force) {
            return;
        }
        self.reading = true;
        cx.spawn(async move |this, cx| {
            let result = task::attempt(tag_pool).await;
            let _ = this.update(cx, |this, cx| {
                this.reading = false;
                match result {
                    Ok(tags) => this.keep(tags),
                    Err(error) => log::warn!("tags of the server: {error:#}"),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn keep(&mut self, tags: Vec<ServerTag>) {
        self.tags = tags.into();
        self.read_at = Some(Instant::now());
    }
}

/// The tag whose name or colour is being changed.
struct Edit {
    id: String,
    name: Entity<InputState>,
    color: Hsla,
}

struct Manager {
    pool: Entity<TagPool>,
    key: Entity<InputState>,
    name: Entity<InputState>,
    color: Hsla,
    edit: Option<Edit>,
    working: bool,
    _subscriptions: Vec<Subscription>,
}

fn field(value: &str, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    let value = SharedString::from(value.to_owned());
    cx.new(|cx| {
        let mut state = InputState::new(window, cx);
        state.set_value(value, window, cx);
        state
    })
}

impl Manager {
    fn work(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Result<()> + Send + 'static,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
    ) {
        self.working = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = task::attempt(work).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.working = false;
                match result {
                    Ok(()) => {
                        then(this, window, cx);
                        this.pool.update(cx, |pool, cx| pool.read(true, cx));
                    }
                    Err(error) => say::error(error.to_string(), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (name, color) = (self.name.read(cx).value().trim().to_owned(), to_hex(self.color));
        if name.is_empty() || self.working {
            return;
        }
        let work = move || create_tag(&admin_key(), &name, &color);
        self.work(cx, work, |this, window, cx| {
            this.name.update(cx, |name, cx| name.set_value("", window, cx));
            this.color = color_of(NEW_COLOR, cx);
        }, window);
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &self.edit else { return };
        let id = edit.id.clone();
        let (name, color) = (edit.name.read(cx).value().to_string(), to_hex(edit.color));
        self.work(cx, move || update_tag(&admin_key(), &id, &name, &color), |this, _, _| this.edit = None, window);
    }

    fn delete(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.work(cx, move || delete_tag(&admin_key(), &id), |_, _, _| {}, window);
    }
}

/// The colour a tag brings along. It is data, not part of the look.
fn color_of(text: &str, cx: &App) -> Hsla {
    parse_hex(text).unwrap_or(cx.tokens().fg3)
}

impl Render for Manager {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let tags = self.pool.read(cx).tags().clone();
        let working = self.working;
        let can_add = !working && !self.name.read(cx).value().trim().is_empty();
        let submit = |run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            cx.listener(move |this: &mut Self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>| {
                if event.keystroke.key == "enter" {
                    cx.stop_propagation();
                    run(this, window, cx);
                }
            })
        };
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(Labeled::new(
                "Admin Key",
                TextField::of(&self.key).password().placeholder(t!("mods.tags.adminKeyPlaceholder")),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .on_key_down(submit(Self::create))
                    .child(div().flex_1().child(TextField::of(&self.name).placeholder(t!("mods.tags.newNamePlaceholder"))))
                    .child(ColorField::new("color", self.color).plain().on_change(cx.listener(|this, color: &Hsla, _, cx| {
                        this.color = *color;
                        cx.notify();
                    })))
                    .child(
                        Button::new("add", t!("common.actions.add"))
                            .loading(working && self.edit.is_none())
                            .disabled(!can_add)
                            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
                    ),
            )
            .when(tags.is_empty(), |list| {
                list.child(EmptyState::new(Lucide::Tags, t!("mods.tags.emptyPool")))
            })
            .child(div().flex().flex_col().children(tags.iter().map(|tag| {
                let row = div().id(SharedString::from(tag.id.clone())).min_h(px(40.)).flex().items_center().gap(px(8.));
                if let Some(edit) = self.edit.as_ref().filter(|edit| edit.id == tag.id) {
                    return row
                        .on_key_down(submit(Self::save))
                        .child(div().flex_1().child(TextField::of(&edit.name).small()))
                        .child(ColorField::new("edited", edit.color).plain().on_change(cx.listener(
                            |this, color: &Hsla, _, cx| {
                                if let Some(edit) = &mut this.edit {
                                    edit.color = *color;
                                }
                                cx.notify();
                            },
                        )))
                        .child(
                            IconButton::new("save", Lucide::Check, t!("common.actions.save"))
                                .small()
                                .loading(working)
                                .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                        )
                        .child(IconButton::new("cancel", Lucide::X, t!("common.actions.cancel")).small().on_click(
                            cx.listener(|this, _, _, cx| {
                                this.edit = None;
                                cx.notify();
                            }),
                        ))
                        .into_any_element();
                }
                let (edited, deleted) = (tag.clone(), tag.id.clone());
                row.child(div().size(px(14.)).flex_none().rounded(px(4.)).bg(color_of(&tag.color, cx)))
                    .child(div().flex_1().min_w_0().truncate().child(tag.name.clone()))
                    .child(
                        div().font_family(theme::FONT_MONO).text_size(text::TINY).text_color(tokens.fg3).child(tag.color.clone()),
                    )
                    .child(
                        IconButton::new("edit", Lucide::Pencil, t!("common.actions.edit")).small().on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.edit = Some(Edit {
                                    id: edited.id.clone(),
                                    name: field(&edited.name, window, cx),
                                    color: color_of(&edited.color, cx),
                                });
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        IconButton::new("delete", Lucide::Trash, t!("common.actions.delete"))
                            .small()
                            .danger()
                            .disabled(working)
                            .on_click(cx.listener(move |this, _, window, cx| this.delete(deleted.clone(), window, cx))),
                    )
                    .into_any_element()
            })))
    }
}

/// Opens the pool to change it.
pub fn manage(pool: &Entity<TagPool>, window: &mut Window, cx: &mut App) {
    pool.update(cx, |pool, cx| pool.read(false, cx));
    let key = field(&admin_key(), window, cx);
    let name = field("", window, cx);
    let manager = cx.new(|cx| Manager {
        _subscriptions: vec![
            cx.observe(pool, |_, _, cx| cx.notify()),
            cx.observe(&name, |_, _, cx| cx.notify()),
            cx.observe(&key, |_, key, cx| {
                let key = key.read(cx).value();
                prefs::set(ADMIN_KEY, key.to_string());
            }),
        ],
        pool: pool.clone(),
        key,
        name,
        color: color_of(NEW_COLOR, cx),
        edit: None,
        working: false,
    });
    let refreshed = pool.clone();
    Sheet::new(t!("mods.tags.poolTitle"))
        .width(px(440.))
        .tools(move |_, cx| {
            let pool = refreshed.clone();
            IconButton::new("refresh", Lucide::RefreshCw, t!("mods.tags.refreshPool"))
                .loading(refreshed.read(cx).reading)
                .on_click(move |_, _, cx| pool.update(cx, |pool, cx| pool.read(true, cx)))
        })
        .body(manager)
        .open(window, cx);
}
