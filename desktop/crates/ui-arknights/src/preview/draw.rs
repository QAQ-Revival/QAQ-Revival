//! How a previewer looks: choices above, the thing itself, controls below.

use qaqr_core::{
    api::{arknights::ModName, arknights_preview::Replacement},
    games::arknights::view::tree::{self, Content, Shown},
};
use qaqr_ui::{choice_strip::ChoiceStrip, prelude::*, viewer::Viewer};

use super::{
    Below, Place, PreviewEvent, Previewer,
    load::Stage,
    model::{Model, Room},
};
use crate::actions::Operations;

fn clock(seconds: f64) -> String {
    let tenths = (seconds.max(0.) * 10.).floor() as u64;
    format!("{:02}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

impl Previewer {
    /// The rows of tabs. A single tab needs no row, except for a summon, whose name it is.
    pub(super) fn rows(&self, floating: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(listing) = &self.listing else { return Vec::new() };
        let items = self.items();
        let (rows, _) = tree::open(&self.tree, items, &self.path);
        let mut strips = Vec::new();
        for (depth, row) in rows.iter().enumerate() {
            let chosen = row.node();
            let tells = chosen.item().is_some_and(|at| {
                let name = if items[at].subject.is_empty() { &items[at].name } else { &items[at].subject };
                let name =
                    ["front_", "back_", "build_"].iter().find_map(|side| name.strip_prefix(side)).unwrap_or(name);
                ["token_", "trap_", "enemy_"].iter().any(|kind| name.starts_with(kind))
            });
            if row.options.len() < 2 && !tells {
                continue;
            }
            if chosen.picture {
                strips.push(self.gallery(depth, row, cx));
                continue;
            }
            let mut strip = ChoiceStrip::new(("row", depth), row.chosen);
            if floating {
                strip = strip.floating();
            }
            for option in row.options {
                let marked =
                    listing.replacements.as_ref().is_some_and(|changes| tree::is_replaced(option, items, changes));
                strip = strip.choice(option.label.clone()).marked(marked);
                if marked {
                    strip = strip.hint(t!("arknights.preview.moddedTab"));
                } else if let Some(at) = option.item().filter(|at| items[*at].name != option.label) {
                    strip = strip.hint(items[at].name.clone());
                }
            }
            strips.push(
                strip
                    .on_change(cx.listener(move |this, option: &usize, _, cx| this.choose(depth, *option, cx)))
                    .into_any_element(),
            );
        }
        strips
    }

    /// A gallery of loose pictures: its arrows lie at the sides of the picture, and all names are
    /// in a menu.
    fn gallery(&self, depth: usize, row: &tree::Row<'_>, cx: &mut Context<Self>) -> AnyElement {
        let names: Vec<SharedString> = row.options.iter().map(|option| option.label.clone().into()).collect();
        let chosen = row.chosen;
        Button::new(("gallery", depth), format!("{} / {} · {}", chosen + 1, names.len(), names[chosen]))
            .small()
            .menu(view_menu(cx, move |_, _, cx| {
                Menu::new().items(names.iter().enumerate().map(|(index, name)| {
                    MenuItem::choice(name.clone(), index == chosen)
                        .on_click(cx.listener(move |this, _, _, cx| this.choose(depth, index, cx)))
                }))
            }))
            .into_any_element()
    }

    /// The Mods that replace what is shown of the game: each leads to its page and can be switched
    /// off here.
    pub(super) fn replacements(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let listing = self.listing.as_ref()?;
        let item = match self.shown() {
            Shown::Item(item) => item,
            Shown::Sounds(sounds) => *sounds.first()?,
            Shown::Nothing => return None,
        };
        let mods = tree::replacements_of(&listing.items[item], listing.replacements.as_ref()?)?;
        if mods.is_empty() {
            return None;
        }
        let tokens = cx.tokens().clone();
        let busy = Operations::global(cx).read(cx).is_busy();
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .text_size(text::SMALL)
                .text_color(tokens.fg2)
                .child(t!("arknights.preview.replaced"))
                .children(mods.iter().enumerate().map(|(index, replacement)| {
                    let Replacement { character_name, mod_name, key } = replacement.clone();
                    let owner = ModName::new(character_name, mod_name);
                    let name = owner.mod_name.rsplit('›').next().unwrap_or_default().to_owned();
                    let link = owner.clone();
                    div()
                        .id(("replacement", index))
                        .h(px(30.))
                        .pl(px(10.))
                        .pr(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .rounded_full()
                        .bg(tokens.control)
                        .child(
                            div()
                                .id("open")
                                .max_w(px(220.))
                                .truncate()
                                .cursor_pointer()
                                .text_color(tokens.fg)
                                .hover(|style| style.text_color(tokens.accent_text))
                                .child(name)
                                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PreviewEvent::OpenMod(link.clone())))),
                        )
                        .child(Switch::new("on", true).small().disabled(busy).on_change(move |_, window, cx| {
                            let (owner, key) = (owner.clone(), key.clone());
                            Operations::global(cx)
                                .update(cx, |operations, cx| operations.release_mod(owner, key, window, cx));
                        }))
                }))
                .into_any_element(),
        )
    }

    /// The picture, model, list of sounds or text itself.
    pub(super) fn stage(&mut self, full: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(error) = &self.error {
            return centered(InlineError::new(error.clone()).on_retry(self.retrying(cx)));
        }
        if self.listing.is_none() {
            return centered(Spinner::new());
        }
        let item = match self.shown() {
            Shown::Nothing => {
                let unreadable = self.listing.as_ref().is_some_and(|listing| listing.unreadable_bundles() > 0);
                let text = match (&self.source, unreadable) {
                    (_, true) => t!("arknights.parts.unreadable"),
                    (qaqr_core::api::arknights_preview::PreviewSource::Bundle { .. }, _) => {
                        t!("arknights.parts.noMedia")
                    }
                    _ if self.options.part.is_some() => t!("arknights.parts.nothing"),
                    _ => t!("arknights.preview.empty"),
                };
                return EmptyState::new(Lucide::ImageOff, text).into_any_element();
            }
            Shown::Sounds(_) => return self.sound_list(window, cx),
            Shown::Item(item) => item,
        };
        if let Some(error) = self.failed.get(&item) {
            return centered(InlineError::new(error.clone()).on_retry(self.retrying(cx)));
        }
        let corner = if full { px(0.) } else { radius::CONTROL };
        let gallery = self.pages(cx);
        // Over the whole window the choices lie on the picture. A figure stands between them.
        let room = full.then(|| Room {
            size: window.viewport_size(),
            top: px(14.) + px(36.) * self.row_count() as f32,
            bottom: self.below().height() + px(44.),
        });
        let open_full = cx.listener(|this, (): &(), window, cx| this.open_full(window, cx));
        let Some(kept) = self.kept(item) else { return centered(Spinner::new()) };
        let state = kept.viewer.clone();
        let viewer = match &mut kept.stage {
            Stage::Text { text, note } => return text_view(text.clone(), note.clone(), cx),
            Stage::Picture { file, .. } => Viewer::new("stage", &state, Picture::file(file.clone())).checkered(),
            Stage::Portrait(portrait) => {
                let size = portrait.size();
                let element = portrait.drawing();
                Viewer::draw("stage", &state, move |view, _, _| element(view)).content_size(size).checkered()
            }
            Stage::Model(model) => {
                if model.tick() {
                    window.request_animation_frame();
                }
                let (size, element) = (model.size(room), model.drawing(corner, room));
                Viewer::draw("stage", &state, move |view, _, _| element(view)).content_size(size)
            }
        };
        let is_effect = !self.items()[item].effect_bundle.is_empty();
        let viewer = viewer.corner(corner);
        let viewer = if full { viewer.takes_wheel() } else { viewer.on_full_screen(open_full) };
        let viewer = match gallery {
            Some((shown, count, depth)) => {
                viewer.pages(shown, count, cx.listener(move |this, page: &usize, _, cx| this.choose(depth, *page, cx)))
            }
            None => viewer,
        };
        // The game draws such an effect with particles, of which only the textures are here.
        let note = is_effect.then(|| particle_note(cx.tokens()));
        div().size_full().relative().child(viewer).children(note).into_any_element()
    }

    /// The last row when it is a gallery, or over the whole window any last row of pictures.
    fn pages(&self, _: &mut Context<Self>) -> Option<(usize, usize, usize)> {
        let (rows, _) = tree::open(&self.tree, self.items(), &self.path);
        let row = rows.last()?;
        let is_gallery = row.node().picture || (self.is_full && matches!(row.node().content, Content::Item(_)));
        (is_gallery && row.options.len() > 1).then_some((row.chosen, row.options.len(), rows.len() - 1))
    }

    /// How many rows of choices there are.
    fn row_count(&self) -> usize {
        let (rows, _) = tree::open(&self.tree, self.items(), &self.path);
        rows.iter().filter(|row| row.options.len() > 1).count()
    }

    fn retrying(&self, cx: &mut Context<Self>) -> impl Fn(&mut Window, &mut App) + 'static {
        let this = cx.weak_entity();
        move |_, cx| {
            let _ = this.update(cx, |this, cx| this.retry(cx));
        }
    }

    /// Animations and time, or the faces.
    pub(super) fn controls(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Shown::Item(item) = self.shown() else { return div().into_any_element() };
        let Some(kept) = self.kept(item) else { return div().into_any_element() };
        match &kept.stage {
            Stage::Model(_) => self.playback(item, cx),
            Stage::Portrait(_) => self.faces(item, cx),
            _ => div().into_any_element(),
        }
    }

    fn with_model(&mut self, item: usize, change: impl FnOnce(&mut Model), cx: &mut Context<Self>) {
        if let Some(Stage::Model(model)) = self.kept(item).map(|kept| &mut kept.stage) {
            change(model);
            cx.notify();
        }
    }

    fn playback(&mut self, item: usize, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let Some(Stage::Model(model)) = self.kept(item).map(|kept| &kept.stage) else {
            return div().into_any_element();
        };
        let player = &model.player;
        let names: Vec<SharedString> =
            player.animations().iter().map(|animation| animation.name.clone().into()).collect();
        let chosen =
            player.animation().and_then(|shown| player.animations().iter().position(|other| other.name == shown.name));
        let (playing, time, duration) = (player.playing, player.time(), player.duration());
        let mut remarks = Vec::new();
        if model.borrowed {
            remarks.push(t!("arknights.preview.borrowed"));
        }
        if model.missing() > 0 {
            remarks.push(t!("arknights.preview.missingRegions", count = model.missing()));
        }
        let remarks = (!remarks.is_empty()).then(|| {
            div()
                .id("remarks")
                .size(px(28.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .child(icon(Lucide::Info, px(16.), tokens.fg3))
                .tooltip(qaqr_ui::label::tooltip(remarks.join("\n")))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_end()
            .gap(px(6.))
            .child(
                ChoiceStrip::new("animations", chosen.unwrap_or_default())
                    .label(t!("arknights.preview.animation"))
                    .choices(names.clone())
                    .on_change(cx.listener(move |this, index: &usize, _, cx| {
                        let name = names[*index].clone();
                        this.with_model(
                            item,
                            |model| {
                                model.player.set_animation(&name);
                                model.pose();
                            },
                            cx,
                        );
                    })),
            )
            .child(
                div()
                    .h(px(30.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .when(duration > 0., |bar| {
                        bar.child(
                            IconButton::new(
                                "play",
                                if playing { Lucide::Pause } else { Lucide::Play },
                                if playing { t!("arknights.preview.pause") } else { t!("arknights.preview.play") },
                            )
                            .small()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.with_model(item, |model| model.player.playing = !model.player.playing, cx)
                            })),
                        )
                        .child(div().flex_1().min_w_0().child(
                            Slider::new("time", time).range(0., duration).step(0.01).plain().on_change(cx.listener(
                                move |this, seconds: &f64, _, cx| {
                                    let seconds = *seconds;
                                    this.with_model(
                                        item,
                                        |model| {
                                            model.player.seek(seconds);
                                            model.pose();
                                        },
                                        cx,
                                    );
                                },
                            )),
                        ))
                        .child(
                            div()
                                .flex_none()
                                .text_size(text::TINY)
                                .font_family(theme::FONT_MONO)
                                .text_color(tokens.fg3)
                                .child(format!("{} / {}", clock(time), clock(duration))),
                        )
                    })
                    .when(duration <= 0., |bar| bar.justify_end())
                    .children(remarks),
            )
            .into_any_element()
    }

    fn faces(&mut self, item: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(Stage::Portrait(portrait)) = self.kept(item).map(|kept| &kept.stage) else {
            return div().into_any_element();
        };
        let faces = &portrait.current().expressions;
        let numbers: Vec<Option<u32>> =
            std::iter::once(None).chain(faces.iter().map(|face| Some(face.number))).collect();
        let chosen = numbers.iter().position(|number| *number == portrait.face).unwrap_or(0);
        let mut strip = ChoiceStrip::new("faces", chosen)
            .label(t!("arknights.preview.faces"))
            .choice(t!("arknights.preview.noFace"));
        for face in faces {
            strip = strip.choice(face.number.to_string());
            if face.whole {
                strip = strip.hint(t!("arknights.preview.wholeBody"));
            }
        }
        let (variant, variants) = (portrait.variant, portrait.variants());
        let change = |set: Box<dyn Fn(&mut super::portrait::Portrait, usize)>| {
            cx.listener(move |this: &mut Self, index: &usize, _: &mut Window, cx: &mut Context<Self>| {
                if let Some(Stage::Portrait(portrait)) = this.kept(item).map(|kept| &mut kept.stage) {
                    set(portrait, *index);
                    cx.notify();
                }
            })
        };
        let on_face = change(Box::new(move |portrait, index| portrait.face = numbers.get(index).copied().flatten()));
        let on_variant = change(Box::new(|portrait, index| (portrait.variant, portrait.face) = (index, None)));
        div()
            .size_full()
            .flex()
            .items_end()
            .gap(px(8.))
            .when(variants > 1, |bar| {
                let strip = ChoiceStrip::new("variants", variant)
                    .label(t!("arknights.preview.variant"))
                    .choices((1..=variants).map(|number| number.to_string()));
                bar.child(div().flex_none().child(strip.on_change(on_variant)))
            })
            .child(div().min_w_0().child(strip.on_change(on_face)))
            .into_any_element()
    }
}

fn centered(content: impl IntoElement) -> AnyElement {
    div().size_full().p(px(16.)).flex().items_center().justify_center().child(content).into_any_element()
}

fn particle_note(tokens: &Tokens) -> impl IntoElement + use<> {
    let text = div()
        .px(px(10.))
        .py(px(6.))
        .glass(tokens, radius::CONTROL)
        .text_size(text::SMALL)
        .text_color(tokens.fg2)
        .child(t!("arknights.parts.particleTextures"));
    div().absolute().left(px(8.)).right(px(48.)).bottom(px(8.)).flex().child(text)
}

fn text_view(content: SharedString, note: Option<SharedString>, cx: &mut App) -> AnyElement {
    let tokens = cx.tokens().clone();
    ScrollArea::new("text")
        .child(
            div()
                .p(px(14.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .children(note.map(|note| div().text_size(text::SMALL).text_color(tokens.fg3).child(note)))
                .child(
                    div().font_family(theme::FONT_MONO).text_size(text::SMALL).text_color(tokens.fg2).child(content),
                ),
        )
        .into_any_element()
}

impl Render for Previewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        // The same view cannot be in two places of a frame.
        if self.is_full {
            return div().size_full().rounded(radius::CONTROL).bg(tokens.sunken).into_any_element();
        }
        let is_card = self.options.place == Place::Card;
        let below = self.below();
        let rows = self.rows(is_card, cx);
        let replacements = self.replacements(cx);
        let unreadable = self.listing.as_ref().map_or(0, |listing| listing.unreadable_bundles());
        let stage = self.stage(false, window, cx);
        let controls = (below != Below::Nothing).then(|| self.controls(cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .when(!is_card, |page| {
                page.gap(px(8.)).when(unreadable > 0, |page| {
                    page.child(Notice::new(Tone::Warning, t!("arknights.preview.warnings", count = unreadable)))
                })
            })
            .map(|page| {
                if is_card {
                    page.child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .rounded(radius::CONTROL)
                            .overflow_hidden()
                            .bg(tokens.sunken)
                            .child(stage)
                            .when(!rows.is_empty(), |stage| {
                                stage.child(
                                    div()
                                        .absolute()
                                        .top(px(8.))
                                        .left(px(8.))
                                        .right(px(8.))
                                        .flex()
                                        .flex_col()
                                        .items_start()
                                        .gap(px(6.))
                                        .children(rows),
                                )
                            }),
                    )
                } else {
                    page.when(!rows.is_empty(), |page| {
                        page.child(div().flex().flex_col().items_start().gap(px(6.)).children(rows))
                    })
                    .children(replacements)
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .rounded(radius::CARD)
                            .overflow_hidden()
                            .bg(tokens.sunken)
                            .child(stage),
                    )
                }
            })
            .children(controls.map(|controls| div().flex_none().h(below.height()).child(controls)))
            .into_any_element()
    }
}
