//! Questions and short forms about Mods and outfits.

use std::path::PathBuf;

use qaqr_core::{
    api::{characters::ImageSource, presets::IniBackup},
    dialogs::{FileFilter, PickOptions, pick_file},
    task,
};
use qaqr_ui::prelude::*;

use super::character::{CharacterMods, SectionEdit};

/// Pictures a Mod or an outfit can show, by their extension.
pub const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];

/// Asks for a picture.
pub fn pick_picture(title: String) -> impl Future<Output = Option<PathBuf>> {
    let filters = vec![FileFilter {
        name: t!("desktop.mods.pictures"),
        extensions: PICTURES.map(str::to_owned).to_vec(),
    }];
    task::run(move || pick_file(&PickOptions { title, filters, ..Default::default() }))
}

fn field(value: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    let value = value.into();
    cx.new(|cx| {
        let mut state = InputState::new(window, cx);
        state.set_value(value, window, cx);
        state
    })
}

struct Rename {
    mods: Entity<CharacterMods>,
    name: SharedString,
    title: Entity<InputState>,
    saving: bool,
    layer: Option<LayerHandle>,
}

impl Rename {
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.saving, true) {
            return;
        }
        let title = self.title.read(cx).value();
        let renamed = self.mods.update(cx, |mods, cx| mods.rename(&self.name, &title, cx));
        cx.spawn_in(window, async move |this, cx| {
            let done = renamed.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                if let Some(layer) = this.layer.take_if(|_| done) {
                    layer.close(window, cx);
                }
                window.refresh();
            });
        })
        .detach();
        window.refresh();
    }
}

/// Asks for another title.
pub fn rename(mods: &Entity<CharacterMods>, name: &SharedString, window: &mut Window, cx: &mut App) {
    let title = field(mods.read(cx).title(name), window, cx);
    title.update(cx, |title, cx| title.select_all(window, cx));
    let focus = title.focus_handle(cx);
    let form = cx.new(|_| Rename { mods: mods.clone(), name: name.clone(), title: title.clone(), saving: false, layer: None });
    let shown = form.clone();
    let layer = Dialog::new(t!("mods.actions.rename"))
        .small()
        .focus(&focus)
        .body_with(move |_, _| TextField::of(&title))
        .buttons(move |_, cx| {
            let form = shown.read(cx);
            let is_empty = form.title.read(cx).value().trim().is_empty();
            let save = shown.clone();
            vec![
                DialogButton::cancel(),
                DialogButton::new(t!("common.actions.save"))
                    .primary()
                    .keep_open()
                    .busy(form.saving)
                    .disabled(is_empty)
                    .on_click(move |window, cx| save.update(cx, |form, cx| form.save(window, cx))),
            ]
        })
        .open(window, cx);
    form.update(cx, |form, _| form.layer = Some(layer));
}

/// Asks before Mods go to the recycle bin.
pub fn delete(mods: &Entity<CharacterMods>, names: Vec<SharedString>, window: &mut Window, cx: &mut App) {
    let data = mods.read(cx);
    let titles: Vec<_> = names.iter().map(|name| data.title(name)).collect();
    let question = match titles.as_slice() {
        [] => return,
        [title] => Question::new(t!("desktop.mods.deleteOne", name = title)),
        titles => Question::new(t!("mods.delete.confirmSelected", size = titles.len())).lines(titles.to_vec()),
    };
    let mods = mods.clone();
    question
        .detail(t!("mods.delete.recycleHint"))
        .danger()
        .action(t!("common.actions.recycle"))
        .run(move |_, _, cx| {
            let deleted = mods.update(cx, |mods, cx| mods.delete(names.clone(), cx));
            Some(cx.spawn(async move |_| {
                deleted.await;
                Ok(())
            }))
        })
        .then(window, cx, |_, _| {});
}

/// Asks before a backup is written to an archive.
pub fn export_backup(
    mods: &Entity<CharacterMods>,
    name: &SharedString,
    backup: &IniBackup,
    window: &mut Window,
    cx: &mut App,
) {
    let title = mods.read(cx).title(name);
    let label = if backup.label.is_empty() { backup.stamp.clone() } else { backup.label.clone() };
    let (mods, name, stamp) = (mods.clone(), name.clone(), backup.stamp.clone());
    Question::new(t!("mods.rollback.confirmTitle", name = title))
        .detail(t!("mods.rollback.description", label = label, fileCount = backup.file_count))
        .action(t!("mods.rollback.confirm"))
        .run(move |_, _, cx| {
            let written = mods.update(cx, |mods, cx| mods.export_backup(&name, &stamp, cx));
            Some(cx.spawn(async move |_| {
                written.await;
                Ok(())
            }))
        })
        .then(window, cx, |_, _| {});
}

/// The form of an outfit the user made.
struct SectionForm {
    mods: Entity<CharacterMods>,
    id: Option<SharedString>,
    name: Entity<InputState>,
    name_en: Entity<InputState>,
    /// The cover it has, and the one chosen instead.
    cover: Option<ImageSource>,
    chosen: Option<PathBuf>,
    error: Option<SharedString>,
    layer: Option<LayerHandle>,
}

impl SectionForm {
    fn choose_cover(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let Some(file) = pick_picture(t!("mods.sections.chooseCover")).await else { return };
            let _ = this.update(cx, |this, cx| {
                this.chosen = Some(file);
                cx.notify();
            });
        })
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        let edit = SectionEdit {
            id: self.id.as_ref().map(ToString::to_string),
            name: text(&self.name),
            name_en: text(&self.name_en),
            cover: self.chosen.clone(),
        };
        let saved = self.mods.update(cx, |mods, cx| mods.save_section(edit, cx));
        self.wait(saved, window, cx);
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.id.clone() else { return };
        let mods = self.mods.read(cx);
        let index = mods.sections().iter().position(|section| *section.section_id == *id);
        let count = index.and_then(|index| mods.section_counts().get(index)).map_or(0, |counts| counts.total);
        let name = mods.section_name(&id);
        let this = cx.weak_entity();
        Question::new(t!("mods.sections.confirmDelete", sectionName = name))
            .detail(t!("mods.sections.deleteHint", number = count))
            .danger()
            .action(t!("mods.sections.returnAndDelete"))
            .then(window, cx, move |window, cx| {
                let _ = this.update(cx, |this, cx| {
                    let deleted = this.mods.update(cx, |mods, cx| mods.delete_section(&id, cx));
                    this.wait(deleted, window, cx);
                });
            });
    }

    /// Closes the form once the work is done, or says why it was not.
    fn wait(&mut self, work: Task<anyhow::Result<()>>, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(()) => {
                        if let Some(layer) = this.layer.take() {
                            layer.close(window, cx);
                        }
                    }
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
                window.refresh();
            });
        })
        .detach();
        window.refresh();
    }
}

impl Render for SectionForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let picture = match (&self.chosen, &self.cover) {
            (Some(file), _) => Some(Picture::file(file.clone())),
            (None, Some(cover)) => Some(Picture::source(cover)),
            _ => None,
        };
        let has_picture = picture.is_some();
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    .child(
                        div()
                            .id("cover")
                            .size(px(132.))
                            .flex_none()
                            .relative()
                            .rounded(radius::CARD)
                            .bg(tokens.field)
                            .border_1()
                            .border_color(tokens.line_strong)
                            .cursor_pointer()
                            .hover(|style| style.border_color(tokens.accent))
                            .on_click(cx.listener(|this, _, _, cx| this.choose_cover(cx)))
                            .children(picture.map(|picture| picture.rounded(radius::CARD - px(1.)).focus(0.5, 0.12)))
                            .when(!has_picture, |cover| {
                                cover
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(8.))
                                    .text_size(text::SMALL)
                                    .text_color(tokens.fg3)
                                    .child(icon(Lucide::ImagePlus, px(20.), tokens.fg3))
                                    .child(t!("mods.sections.addCover"))
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .child(Labeled::new(
                                t!("mods.sections.name"),
                                TextField::of(&self.name).placeholder(t!("mods.sections.namePlaceholder")).max_length(60),
                            ))
                            .child(Labeled::new(
                                t!("mods.sections.optionalSubtitle"),
                                TextField::of(&self.name_en).max_length(80),
                            )),
                    ),
            )
            .children(self.error.clone().map(|error| Notice::new(Tone::Danger, error)))
    }
}

/// Changes an outfit the user made, or makes a new one.
pub fn edit_section(mods: &Entity<CharacterMods>, id: Option<&SharedString>, window: &mut Window, cx: &mut App) {
    let section = id.and_then(|id| mods.read(cx).sections().iter().find(|section| *section.section_id == **id).cloned());
    let is_new = section.is_none();
    let section = section.unwrap_or_default();
    let title = if section.name_zh.is_empty() { section.name.clone() } else { section.name_zh.clone() };
    let name = field(title, window, cx);
    let name_en = field(section.name_en.clone(), window, cx);
    let focus = name.focus_handle(cx);
    let form = cx.new(|cx| {
        cx.observe(mods, |_, _, cx| cx.notify()).detach();
        SectionForm {
            mods: mods.clone(),
            id: id.cloned(),
            name,
            name_en,
            cover: section.cover,
            chosen: None,
            error: None,
            layer: None,
        }
    });
    let shown = form.clone();
    let layer = Dialog::new(t!(if is_new { "mods.sections.createTitle" } else { "mods.sections.editTitle" }))
        .subtitle(t!("mods.sections.description"))
        .width(px(500.))
        .focus(&focus)
        .body(form.clone())
        .buttons(move |_, cx| {
            let form = shown.read(cx);
            let is_empty = form.name.read(cx).value().trim().is_empty();
            let busy = form.mods.read(cx).is_section_busy();
            let (save, delete) = (shown.clone(), shown.clone());
            let mut buttons = Vec::new();
            if !is_new {
                buttons.push(
                    DialogButton::new(t!("mods.sections.delete"))
                        .leading()
                        .keep_open()
                        .disabled(busy)
                        .on_click(move |window, cx| delete.update(cx, |form, cx| form.delete(window, cx))),
                );
            }
            buttons.push(DialogButton::cancel());
            buttons.push(
                DialogButton::new(t!(if is_new { "mods.sections.create" } else { "common.actions.saveChanges" }))
                    .primary()
                    .keep_open()
                    .busy(busy)
                    .disabled(is_empty)
                    .on_click(move |window, cx| save.update(cx, |form, cx| form.save(window, cx))),
            );
            buttons
        })
        .open(window, cx);
    form.update(cx, |form, _| form.layer = Some(layer));
}
