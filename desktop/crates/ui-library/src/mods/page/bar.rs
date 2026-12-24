//! The bar above the Mods: whose they are, search, the outfits, and what is chosen.

use qaqr_core::{
    characters::skins::SectionKind,
    view::{overlap::ExclusiveMode, sections},
};
use qaqr_ui::{label::tooltip, prelude::*, strip::ThumbStrip};

use super::{Look, ModsView};
use crate::mods::{dialogs, menu};

/// Below this width the search gets a line of its own.
const ROOMY: Pixels = px(620.);

impl ModsView {
    pub(super) fn bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let choosing = self.mods.read(cx).is_choosing();
        let roomy = self.width.get() == px(0.) || self.width.get() >= ROOMY;
        let width = self.width.clone();
        let measure = canvas(
            move |bounds, window, _| {
                let before = width.replace(bounds.size.width);
                if (before >= ROOMY) != (bounds.size.width >= ROOMY) {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        );
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(measure.absolute().inset_0())
            .map(|bar| if choosing { bar.child(self.choice_row(cx)) } else { bar.child(self.title_row(roomy, cx)) })
            .when(!roomy && !choosing, |bar| {
                let search = div().flex_1().min_w_0().mr(px(2.)).child(self.search_field());
                bar.child(div().flex().items_center().gap(px(2.)).child(search).children(self.tools(cx)))
            })
            .children(self.outfits(cx))
            .children(self.tag_row(cx))
            .children(self.notices(cx))
    }

    fn search_field(&self) -> TextField {
        SearchField::of(&self.search).placeholder(t!("mods.library.searchPlaceholder"))
    }

    fn title(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let mods = self.mods.read(cx);
        let open = mods.sections().iter().position(|section| *section.section_id == **mods.section());
        let shown = open.and_then(|index| mods.section_counts().get(index)).map(|counts| counts.shown).unwrap_or_default();
        div()
            .flex_1()
            .min_w(px(64.))
            .flex()
            .items_baseline()
            .gap(px(10.))
            .child(
                div()
                    .id("character")
                    .min_w_0()
                    .truncate()
                    .font_family(theme::FONT_DISPLAY)
                    .text_size(text::TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .tooltip(tooltip(mods.character().clone()))
                    .child(mods.character().clone()),
            )
            .when(mods.is_loaded(), |title| {
                let on = if shown.enabled_count > 0 { tokens.accent_text } else { tokens.fg3 };
                title.child(
                    div()
                        .id("count")
                        .flex()
                        .flex_none()
                        .text_color(tokens.fg3)
                        .tooltip(tooltip(t!("mods.library.enabledCount", filterCount = shown.enabled_count)))
                        .child(div().text_color(on).child(shown.enabled_count.to_string()))
                        .child(format!(" / {}", shown.mod_count)),
                )
            })
    }

    /// The name, and the tools beside it while there is room.
    fn title_row(&mut self, roomy: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let exclusive = self.mods.read(cx).exclusive();
        let look = Segmented::new("look", self.look)
            .icon(Look::Pictures, Lucide::LayoutGrid, t!("mods.library.galleryHint"))
            .icon(Look::Rows, Lucide::List, t!("mods.library.listView"))
            .on_change(cx.listener(|this, look: &Look, _, cx| this.set_look(*look, cx)));
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(self.title(cx))
            .when(exclusive != ExclusiveMode::Off, |row| {
                let part = exclusive == ExclusiveMode::Part;
                let name = if part { "mods.library.partSelect" } else { "mods.library.singleSelect" };
                row.child(Chip::new("exclusive", t!(name)).selected(true).on_remove(cx.listener(|this, _, _, cx| {
                    this.mods.update(cx, |mods, cx| mods.set_exclusive(ExclusiveMode::Off, cx));
                })))
            })
            .when(roomy, |row| {
                row.child(div().w(px(200.)).mr(px(2.)).flex_none().child(self.search_field())).children(self.tools(cx))
            })
            .child(look)
    }

    fn tools(&mut self, cx: &mut Context<Self>) -> [IconButton; 4] {
        let mods = self.mods.read(cx);
        let filters = usize::from(!mods.loaders().filter.is_empty()) + mods.tag_filter().len();
        let can_filter = mods.loaders().loaders.len() > 1 || !mods.tags().is_empty();
        [
            IconButton::new("filter", Lucide::ListFilter, t!("desktop.lists.filter"))
                .active(filters > 0)
                .disabled(!can_filter)
                .when(filters > 0, |button| button.badge(count_badge(filters, cx)))
                .popover(self.filter_panel()),
            IconButton::new("sort", Lucide::ArrowUpDown, t!("mods.library.sortLabel"))
                .menu(view_menu(cx, |this, _, cx| this.sort_menu(cx))),
            IconButton::new("add", Lucide::Plus, t!("desktop.mods.add"))
                .on_click(cx.listener(|this, _, _, cx| this.pick_files(cx))),
            IconButton::new("more", Lucide::Ellipsis, t!("common.actions.more"))
                .menu(view_menu(cx, |this, _, cx| this.more_menu(cx))),
        ]
    }

    /// The outfits as tabs. Mods can be dropped on one. Nothing while there is only the original.
    fn outfits(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let mods = self.mods.read(cx);
        if mods.sections().len() < 2 {
            return None;
        }
        let open = mods.sections().iter().position(|section| *section.section_id == **mods.section()).unwrap_or(0);
        let mut strip = ThumbStrip::new("outfits", open).size(px(30.));
        for (section, counts) in mods.sections().iter().zip(mods.section_counts()) {
            strip = strip
                .picture(section.cover.as_ref().map(|cover| Picture::source(cover).focus(0.5, 0.12)))
                .label(sections::name(section))
                .count(format!("{} / {}", counts.shown.enabled_count, counts.shown.mod_count));
        }
        let own = mods.sections().get(open).filter(|section| section.kind == SectionKind::Custom);
        let own = own.map(|section| SharedString::from(section.section_id.clone()));
        let target = self.mods.clone();
        let strip = strip
            .on_change(cx.listener(|this, index: &usize, _, cx| {
                this.mods.update(cx, |mods, cx| {
                    if let Some(id) = mods.sections().get(*index).map(|section| section.section_id.clone()) {
                        mods.open_section(&id, cx);
                    }
                });
            }))
            .on_drop(move |drag: &ItemDrag, index, _, cx| {
                let Some(names) = drag.payload::<Vec<SharedString>>().cloned() else { return };
                target.update(cx, |mods, cx| {
                    if let Some(id) = mods.sections().get(index).map(|section| section.section_id.clone()) {
                        mods.move_to_section(names, &id, false, cx);
                    }
                });
            });
        let edit = own.map(|id| {
            IconButton::new("edit-outfit", Lucide::Pencil, t!("mods.sections.editHint")).small().on_click(cx.listener(
                move |this, _, window, cx| dialogs::edit_section(&this.mods, Some(&id), window, cx),
            ))
        });
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(div().flex_1().min_w_0().child(strip))
                .children(edit)
                .child(
                    IconButton::new("add-outfit", Lucide::Plus, t!("mods.sections.createCustom")).small().on_click(
                        cx.listener(|this, _, window, cx| dialogs::edit_section(&this.mods, None, window, cx)),
                    ),
                ),
        )
    }

    /// What can be done with the chosen Mods. It takes the place of the title.
    fn choice_row(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mods = self.mods.read(cx);
        let count = mods.chosen().len();
        let none = count == 0;
        let has_outfits = mods.sections().len() > 1;
        let switch = |enable: bool| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                let names = this.targets(cx);
                this.mods.update(cx, |mods, cx| mods.switch_many(&names, enable, cx));
            })
        };
        div()
            .h(height::CONTROL)
            .flex()
            .items_center()
            .gap(px(6.))
            .child(IconButton::new("done", Lucide::X, t!("common.actions.cancel")).on_click(cx.listener(
                |this, _, _, cx| this.mods.update(cx, |mods, cx| mods.choose_none(cx)),
            )))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(text::LARGE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t!("desktop.mods.chosen", count = count)),
            )
            .child(Button::new("all", t!("common.actions.selectAll")).ghost().on_click(cx.listener(
                |this, _, _, cx| this.mods.update(cx, |mods, cx| mods.choose_all(cx)),
            )))
            .child(Button::new("on", t!("common.actions.enable")).disabled(none).on_click(switch(true)))
            .child(Button::new("off", t!("common.actions.disable")).disabled(none).on_click(switch(false)))
            .when(has_outfits, |row| {
                row.child(
                    IconButton::new("outfit", Lucide::Shirt, t!("desktop.mods.moveToOutfit")).filled().disabled(none).menu(
                        view_menu(cx, |this, _, cx| {
                            let names = this.targets(cx);
                            menu::outfit_menu(&this.mods, names, false, cx)
                        }),
                    ),
                )
            })
            .child(
                IconButton::new("delete", Lucide::Trash, t!("common.actions.recycle"))
                    .filled()
                    .danger()
                    .disabled(none)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let names = this.targets(cx);
                        dialogs::delete(&this.mods, names, window, cx);
                    })),
            )
    }
}

fn count_badge(count: usize, cx: &App) -> impl IntoElement + use<> {
    let tokens = cx.tokens();
    div()
        .min_w(px(15.))
        .h(px(15.))
        .px(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(tokens.accent)
        .text_color(tokens.accent_fg)
        .text_size(px(10.))
        .child(count.to_string())
}
