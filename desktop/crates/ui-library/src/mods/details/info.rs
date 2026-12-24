//! What is known about a Mod: its title and state, outfit, versions, tags, notes, where it is from.

use std::collections::BTreeSet;

use qaqr_core::{
    api::mods::{EffMod, Mod},
    view::sections,
};
use qaqr_ui::{
    label::{Key, tooltip},
    prelude::*,
};

use super::{ModDetails, section_head};
use crate::mods::{dialogs, menu, say};

/// How many characters notes may have.
const NOTES: usize = 500;

impl ModDetails {
    pub(super) fn head(&mut self, item: &Mod, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let mods = self.mods.read(cx);
        let state = mods.state(item);
        let name = SharedString::from(item.name.clone());
        let title = SharedString::from(item.display_name.clone());
        let hint = if state.dormant {
            Some(t!("mods.loaders.dormantHint", loader = item.loader_label.as_deref().unwrap_or_default()))
        } else {
            None
        };
        let switched = name.clone();
        let control = Switch::new("on", state.on).disabled(state.dormant).on_change(cx.listener(
            move |this, _: &bool, _, cx| this.mods.update(cx, |mods, cx| mods.switch(&switched, cx)),
        ));
        let mut badges = Vec::new();
        if state.dormant {
            let loader = item.loader_label.as_deref().unwrap_or_default();
            badges.push(Badge::new(t!("mods.loaders.dormant", loader = loader)));
        } else if let Some(label) = &item.loader_label {
            badges.push(Badge::new(label.clone()));
        }
        if state.pending {
            badges.push(Badge::new(t!("desktop.mods.pending")).tone(Tone::Warning).icon(Lucide::TriangleAlert));
        } else if state.on {
            badges.push(Badge::new(t!("desktop.mods.on")).tone(Tone::Accent).icon(Lucide::Check));
        }
        if item.pinned {
            badges.push(Badge::new(t!("mods.status.pinned")).icon(Lucide::Pin));
        }
        if item.marked {
            badges.push(Badge::new(t!("mods.marked.marked")).icon(Lucide::Bookmark));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .child(
                        div()
                            .id("title")
                            .group("title")
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_start()
                            .gap(px(4.))
                            .cursor_pointer()
                            .tooltip(tooltip(t!("mods.actions.rename")))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                dialogs::rename(&this.mods, &name, window, cx);
                            }))
                            .child(
                                div()
                                    .min_w_0()
                                    .line_clamp(3)
                                    .text_size(px(17.))
                                    .line_height(px(24.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .pt(px(6.))
                                    .invisible()
                                    .group_hover("title", |style| style.visible())
                                    .child(icon(Lucide::Pencil, px(13.), tokens.fg3)),
                            ),
                    )
                    .child(
                        div()
                            .id("switch-place")
                            .pt(px(1.))
                            .when_some(hint, |place, hint| place.tooltip(tooltip(hint)))
                            .child(control),
                    ),
            )
            .when(!badges.is_empty(), |head| head.child(div().flex().flex_wrap().gap(px(6.)).children(badges)))
            .children(self.conflicts(item, cx))
    }

    /// The Mods this one overlaps while it is on or waits.
    fn conflicts(&self, item: &Mod, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let mods = self.mods.read(cx);
        let state = mods.state(item);
        if !item.has_conflict() || !(state.on || state.pending) {
            return None;
        }
        let others: BTreeSet<SharedString> = item
            .conflicts
            .iter()
            .flat_map(|conflict| &conflict.mods)
            .filter(|name| **name != item.name)
            .map(|name| mods.title(name))
            .collect();
        let others = others.iter().map(SharedString::as_str).collect::<Vec<_>>().join(&t!("common.listSeparator"));
        let assets: usize = item.conflicts.iter().filter_map(|conflict| conflict.assets).sum();
        let text = if assets > 0 {
            t!("mods.conflicts.sharedAssets", mods = others, count = assets)
        } else {
            t!("mods.conflicts.hashConflictHint", map = others)
        };
        let notice = Notice::new(Tone::Warning, text);
        Some(if state.pending {
            notice.title(t!("mods.conflicts.awaitingConfirmation")).action(
                Button::new("confirm", t!("mods.conflicts.confirmTogether")).small().loading(mods.is_confirming()).on_click(
                    cx.listener(|this, _, _, cx| this.mods.update(cx, |mods, cx| mods.confirm_conflicts(cx))),
                ),
            )
        } else {
            notice.title(t!("desktop.mods.conflict"))
        })
    }

    /// The outfit a Mod is sorted under, and its versions.
    pub(super) fn place(&mut self, item: &Mod, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let tokens = cx.tokens().clone();
        let mods = self.mods.read(cx);
        let outfit = mods.sections().iter().find(|section| section.section_id == item.appearance_section_id);
        let outfit = outfit.or_else(|| mods.sections().first()).filter(|_| !item.companion && mods.sections().len() > 1);
        let outfit = outfit.map(sections::name);
        let collection = mods.collection_of(&item.name);
        if outfit.is_none() && collection.is_none() {
            return None;
        }
        let busy = mods.is_section_busy();
        let name = SharedString::from(item.name.clone());
        let label = |text: String| div().flex_none().w(px(72.)).text_color(tokens.fg3).child(text);
        let versions = collection.map(|collection| {
            let chosen: Vec<_> = collection
                .variants
                .iter()
                .filter_map(|variant| Some((variant.label(), mods.mods().get(variant.index)?)))
                .map(|(label, version)| (label, version.name.clone(), mods.state(version).on))
                .collect();
            let identity = collection.identity.clone();
            chips().flex_1().min_w_0().children(chosen.into_iter().map(|(label, version, on)| {
                let (identity, target) = (identity.clone(), version.clone());
                Chip::new(SharedString::from(version.clone()), label)
                    .selected(version == item.name)
                    .when(on, |chip| chip.icon(Lucide::Check))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.mods.update(cx, |mods, cx| mods.choose_version(&identity, &target, cx));
                    }))
            }))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .when_some(outfit, |place, outfit| {
                    place.child(
                        div().flex().items_center().child(label(t!("mods.sections.title"))).child(
                            Button::new("outfit", outfit).small().disabled(busy).menu(view_menu(cx, move |this, _, cx| {
                                menu::outfit_menu(&this.mods, vec![name.clone()], true, cx)
                            })),
                        ),
                    )
                })
                .when_some(versions, |place, versions| {
                    place.child(
                        div()
                            .flex()
                            .items_start()
                            .child(label(t!("mods.collections.versionHeading")).pt(px(4.)))
                            .child(versions),
                    )
                }),
        )
    }

    /// The tags of a Mod. A click filters the list by one.
    pub(super) fn tags(&mut self, item: &Mod, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if item.tags.is_empty() {
            return None;
        }
        let filter = self.mods.read(cx).tag_filter().clone();
        Some(chips().children(item.tags.iter().map(|tag| {
            let chosen = filter.contains(&tag.trim().to_lowercase());
            let clicked = tag.clone();
            Chip::new(SharedString::from(format!("tag-{tag}")), format!("#{tag}")).selected(chosen).on_click(cx.listener(
                move |this, _, _, cx| this.mods.update(cx, |mods, cx| mods.toggle_tag(&clicked, cx)),
            ))
        })))
    }

    fn edit_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let notes = self.mods.read(cx).selected().map(|item| item.notes.clone()).unwrap_or_default();
        let state = cx.new(|cx| TextareaState::new(window, cx).default_value(notes));
        window.focus(&state.focus_handle(cx), cx);
        self.notes = Some(state);
        cx.notify();
    }

    fn save_notes(&mut self, cx: &mut Context<Self>) {
        let (Some(state), Some(name)) = (self.notes.clone(), self.name.clone()) else { return };
        let notes: String = state.read(cx).value().chars().take(NOTES).collect();
        let is_empty = notes.is_empty();
        self.saving_notes = true;
        let saved = self.mods.update(cx, |mods, cx| mods.set_notes(&name, notes, cx));
        cx.spawn(async move |this, cx| {
            let result = saved.await;
            let _ = this.update(cx, |this, cx| {
                this.saving_notes = false;
                match result {
                    Ok(()) => {
                        if this.notes.as_ref() == Some(&state) {
                            this.notes = None;
                        }
                        say::success(t!(if is_empty { "mods.notes.cleared" } else { "mods.notes.saved" }), cx);
                    }
                    Err(error) => say::error(t!("mods.notes.saveFailed", error = error), cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn notes(&mut self, item: &Mod, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let block = div().flex().flex_col().gap(px(6.));
        if let Some(state) = &self.notes {
            return block
                .child(section_head(t!("mods.notes.title"), &tokens))
                .child(TextArea::new(state).rows(4).limit(NOTES).disabled(self.saving_notes))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(6.))
                        .child(
                            Button::new("cancel-notes", t!("common.actions.cancel"))
                                .ghost()
                                .small()
                                .disabled(self.saving_notes)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.notes = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("save-notes", t!("mods.notes.save"))
                                .primary()
                                .small()
                                .loading(self.saving_notes)
                                .on_click(cx.listener(|this, _, _, cx| this.save_notes(cx))),
                        ),
                );
        }
        let is_empty = item.notes.trim().is_empty();
        let edit = IconButton::new("edit-notes", if is_empty { Lucide::Plus } else { Lucide::Pencil }, {
            t!(if is_empty { "desktop.mods.addNotes" } else { "common.actions.edit" })
        })
        .small()
        .on_click(cx.listener(|this, _, window, cx| this.edit_notes(window, cx)));
        block.child(section_head(t!("mods.notes.title"), &tokens).child(edit)).when(!is_empty, |block| {
            block.child(
                div()
                    .id("notes")
                    .text_color(tokens.fg2)
                    .line_height(px(20.))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| this.edit_notes(window, cx)))
                    .child(item.notes.clone()),
            )
        })
    }

    /// The page a Mod was downloaded from, and the archive with its password.
    pub(super) fn origin(&mut self, item: &Mod, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if item.source_url.is_none() && item.archive_info.is_none() {
            return None;
        }
        let tokens = cx.tokens().clone();
        let row = |id: &'static str, label: String, value: String, symbol: Lucide, hint: String| {
            div()
                .id(id)
                .h(px(34.))
                .mx(px(-8.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(radius::CONTROL)
                .cursor_pointer()
                .hover(|style| style.bg(tokens.hover))
                .tooltip(tooltip(hint))
                .child(div().w(px(64.)).flex_none().text_color(tokens.fg3).child(label))
                .child(div().flex_1().min_w_0().truncate().text_color(tokens.fg2).child(value))
                .child(icon(symbol, px(14.), tokens.fg3))
        };
        let copied = |value: String| {
            cx.listener(move |_: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                say::success(t!("desktop.mods.copied"), cx);
            })
        };
        let link = item.source_url.clone().map(|address| {
            let shown = address.split_once("://").map_or(address.as_str(), |(_, rest)| rest);
            let shown = shown.trim_start_matches("www.").trim_end_matches('/').to_owned();
            row("source", t!("mods.source.title"), shown, Lucide::ExternalLink, address.clone())
                .on_click(move |_, _, cx| cx.open_url(&address))
        });
        let archive = item.archive_info.clone().map(|archive| {
            let copy = || t!("settings.logs.copy");
            div()
                .child(
                    row("archive", t!("settings.logs.from"), archive.file.clone(), Lucide::Copy, copy())
                        .on_click(copied(archive.file)),
                )
                .when(!archive.password.is_empty(), |block| {
                    block.child(
                        row("password", t!("settings.logs.password"), archive.password.clone(), Lucide::Copy, copy())
                            .on_click(copied(archive.password)),
                    )
                })
        });
        Some(div().flex().flex_col().children(link).children(archive))
    }

    /// EFF binds keys in a panel of its own, so there is nothing to edit.
    pub(super) fn eff(&mut self, eff: &EffMod, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let quiet = |text: String| div().text_size(text::SMALL).line_height(px(18.)).text_color(tokens.fg3).child(text);
        let old = eff.format.as_deref() != Some("3");
        let format = eff.format.clone().unwrap_or_else(|| "?".into());
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(section_head(t!("mods.hotkeys.title"), &tokens))
            .when(old, |block| {
                block.child(Notice::new(Tone::Warning, t!("mods.eff.oldFormat", format = format)))
            })
            .map(|block| {
                if eff.keys.is_empty() {
                    return block.child(quiet(t!("mods.eff.noKeys")));
                }
                block
                    .child(div().flex().flex_wrap().gap(px(4.)).children(eff.keys.iter().map(|key| Key::new(key.clone()))))
                    .when(!eff.key_switch, |block| block.child(quiet(t!("mods.eff.keysOff"))))
            })
            .child(quiet(t!("mods.eff.hint")))
    }
}
