//! Adding, renaming and deleting characters and groups.

use std::{cell::RefCell, rc::Rc};

use gpui_kit::component::input::InputEvent;
use qaqr_core::{api::characters, task, view::categories::LibraryPlace};
use qaqr_ui::prelude::*;

use crate::library::LibraryExt as _;

/// A dialog with a field for a name. It stays until the name was accepted.
struct NameForm {
    name: Entity<InputState>,
    category: Option<Option<LibraryPlace>>,
    error: Option<SharedString>,
    busy: bool,
}

impl NameForm {
    /// `category` is the choice of a category, for a new group.
    fn new(name: &str, category: Option<Option<LibraryPlace>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| InputState::new(window, cx).default_value(name.to_owned()));
        cx.subscribe(&state, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.error = None;
                cx.notify();
            }
        })
        .detach();
        Self { name: state, category, error: None, busy: false }
    }

    fn typed(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    fn categories(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Menu {
        let chosen = self.category.flatten();
        let entry = |label: String, kind: Option<LibraryPlace>, cx: &mut Context<Self>| {
            MenuItem::choice(label, kind == chosen).on_click(cx.listener(move |this, _, _, cx| {
                this.category = Some(kind);
                cx.notify();
            }))
        };
        let places = cx.library().read(cx).layout().places.clone();
        let mut menu = Menu::new().item(entry(t!("characters.categories.auto"), None, cx)).separator();
        for place in places {
            menu = menu.item(entry(place.label(), Some(place), cx));
        }
        menu
    }
}

impl Render for NameForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let category = self.category.map(|kind| {
            let label = kind.map_or_else(|| t!("characters.categories.auto"), LibraryPlace::label);
            Labeled::new(
                t!("characters.categories.choose"),
                Button::new("category", label).menu(view_menu(cx, Self::categories)),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                TextField::of(&self.name)
                    .placeholder(t!(if category.is_some() {
                        "characters.categories.name"
                    } else {
                        "characters.create.namePlaceholder"
                    }))
                    .disabled(self.busy)
                    .error(self.error.clone()),
            )
            .children(category)
    }
}

/// Shows the form. `save` runs on a worker; `done` follows with the accepted name.
fn ask(
    title: String,
    action: String,
    form: Entity<NameForm>,
    save: impl Fn(&str) -> qaqr_core::error::Result<()> + Clone + Send + 'static,
    done: impl FnOnce(String, Option<LibraryPlace>, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let focus = form.read(cx).name.read(cx).focus_handle(cx);
    let done = Rc::new(RefCell::new(Some(done)));
    let layer: Rc<RefCell<Option<LayerHandle>>> = Rc::default();
    let opened = layer.clone();
    let buttons = {
        let form = form.clone();
        move |_: &mut Window, cx: &mut App| {
            let (busy, empty) = (form.read(cx).busy, form.read(cx).typed(cx).is_empty());
            let submit = {
                let (form, save, done, layer) = (form.clone(), save.clone(), done.clone(), layer.clone());
                move |window: &mut Window, cx: &mut App| {
                    let name = form.read(cx).typed(cx);
                    form.update(cx, |form, cx| {
                        form.busy = true;
                        cx.notify();
                    });
                    let (form, done, layer) = (form.clone(), done.clone(), layer.clone());
                    let work = save.clone();
                    window
                        .spawn(cx, async move |cx| {
                            let given = name.clone();
                            let result = task::attempt(move || work(&given)).await;
                            let _ = cx.update(|window, cx| match result {
                                Err(error) => form.update(cx, |form, cx| {
                                    form.busy = false;
                                    form.error = Some(error.to_string().into());
                                    cx.notify();
                                }),
                                Ok(()) => {
                                    let category = form.read(cx).category.flatten();
                                    if let Some(layer) = layer.borrow_mut().take() {
                                        layer.close(window, cx);
                                    }
                                    let done = done.borrow_mut().take();
                                    if let Some(done) = done {
                                        done(name, category, window, cx);
                                    }
                                }
                            });
                        })
                        .detach();
                }
            };
            vec![
                DialogButton::cancel().disabled(busy),
                DialogButton::new(action.clone()).primary().keep_open().busy(busy).disabled(empty).on_click(submit),
            ]
        }
    };
    let handle = Dialog::new(title).small().body(form).focus(&focus).buttons(buttons).open(window, cx);
    *opened.borrow_mut() = Some(handle);
}

/// Adds a character, or a folder of another tab. Nothing leaves the tab to its name.
pub(super) fn add(category: Option<LibraryPlace>, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| NameForm::new("", Some(category), window, cx));
    ask(
        t!("characters.categories.add"),
        t!("characters.create.confirm"),
        form,
        |name| characters::add_character(name, None),
        |name, category, window, cx| {
            let library = cx.library();
            library.update(cx, |library, cx| {
                library.categorize(|categories| categories.assign(&name, category), cx);
                // It has no Mods yet, so only the whole list shows it.
                library.select_loader("", cx);
                library.arrange(|preferences| preferences.set_show_all(true), cx);
                let tab = library.categories().map(|categories| categories.of(&name));
                library.select_category(tab, cx);
            });
            Toast::new(t!("characters.create.success")).success().show_in(window, cx);
        },
        window,
        cx,
    );
}

pub(super) fn rename(name: SharedString, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| NameForm::new(&name, None, window, cx));
    let old = name.to_string();
    let before = old.clone();
    ask(
        t!("common.actions.rename"),
        t!("common.actions.save"),
        form,
        move |name| if name == old { Ok(()) } else { characters::rename_character(&old, name) },
        move |name, _, window, cx| {
            if name == before {
                return;
            }
            cx.library().update(cx, |library, cx| {
                library.categorize(|categories| categories.rename(&before, Some(&name)), cx);
            });
            Toast::new(t!("common.status.renamed", newName = name)).success().show_in(window, cx);
        },
        window,
        cx,
    );
}

pub(super) fn delete(name: SharedString, window: &mut Window, cx: &mut App) {
    let title = t!("desktop.library.deleteQuestion", name = name);
    Question::new(title)
        .detail(t!("characters.delete.contentsHint"))
        .danger()
        .action(t!("common.actions.recycle"))
        .run(move |_, window, cx| {
            let name = name.clone();
            Some(window.spawn(cx, async move |cx| {
                let deleted = name.clone();
                task::attempt(move || characters::delete_character(&deleted)).await?;
                let _ = cx.update(|window, cx| {
                    cx.library().update(cx, |library, cx| {
                        library.categorize(|categories| categories.rename(&name, None), cx);
                    });
                    Toast::new(t!("characters.delete.recycled", charName = name)).success().show_in(window, cx);
                });
                Ok(())
            }))
        })
        .then(window, cx, |_, _| {});
}
