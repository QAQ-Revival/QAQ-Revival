//! One version: its name, what can be done with it, and its preview.

use qaqr_core::games::arknights::view::parts::Version;
use qaqr_ui::{label::tooltip, prelude::*};

use super::{Card, Hd, PartView};
use crate::{actions::Operations, compare, preview::set_preview_height};

const PADDING: Pixels = px(10.);
const HEAD: Pixels = px(40.);
const GAP: Pixels = px(8.);
/// Everything of a card but its preview: the edge, the padding, the head and the gap below it.
pub(super) const FRAME: Pixels = px(70.);
/// A line below the preview that says why a version cannot be used, or what is folded into it.
const REMARK: Pixels = px(34.);
/// The round buttons of a card.
const ACTION: Pixels = px(32.);

/// What the round button that uses a version shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    /// Can be taken into use.
    Free,
    /// In use, a click releases it.
    On,
    /// The game's own is in use because nothing else is.
    Fixed,
}

fn action(id: &'static str, label: String, color: Hsla) -> Stateful<Div> {
    div()
        .id(id)
        .size(ACTION)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(color.opacity(0.12))
        .tooltip(tooltip(label))
}

impl PartView {
    fn version_of(&self, card: &Card) -> Option<&Version> {
        if let Card::Version(id) = card { self.part.version(id) } else { None }
    }

    fn remark(&self, card: &Card) -> Option<String> {
        let version = self.version_of(card).filter(|version| version.is_blocked())?;
        let voice = self.part.kind.is_sound();
        let hint = if voice { "arknights.parts.voiceHint" } else { "arknights.parts.convertHint" };
        Some(version.game_mod.issue.clone().unwrap_or_else(|| t!(hint)))
    }

    fn group_of(&self, card: &Card) -> Option<&super::Group> {
        let Card::Version(id) = card else { return None };
        self.groups.iter().find(|group| group.base == *id && self.folded(group).next().is_some())
    }

    /// The room for remarks below the preview.
    pub(super) fn extra_height(&self, card: &Card) -> Pixels {
        let lines = usize::from(self.remark(card).is_some()) + usize::from(self.group_of(card).is_some());
        REMARK * lines as f32
    }

    pub(super) fn card(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(card) = self.cards.get(index).cloned() else { return div().into_any_element() };
        let previewer = self.previewer(&card, cx);
        let tokens = cx.tokens().clone();
        let version = self.version_of(&card);
        let used = match &card {
            Card::Merged => true,
            Card::Original => self.part.effective().is_none(),
            Card::Version(_) => version.is_some_and(|version| version.enabled),
        };
        let (remark, group) = (self.remark(&card), self.group_line(&card, cx));
        let picture = self.picture_height(window);
        div()
            .id("card")
            .size_full()
            .p(PADDING)
            .flex()
            .flex_col()
            .gap(GAP)
            .rounded(radius::CARD + px(2.))
            .bg(tokens.control)
            .border_1()
            .border_color(if used { tokens.accent.opacity(0.7) } else { tokens.line })
            .child(self.head(&card, used, cx))
            .child(
                div().relative().flex_1().min_h_0().child(AnyView::from(previewer).cached(filled())).child(
                    // The lower edge of the picture is dragged for all cards alike.
                    div()
                        .id("height")
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(picture - px(3.))
                        .h(px(8.))
                        .cursor(CursorStyle::ResizeUpDown)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                if event.click_count == 2 {
                                    set_preview_height(None, window);
                                } else {
                                    this.resizing = Some((event.position.y, picture));
                                }
                                cx.notify();
                            }),
                        ),
                ),
            )
            .children(remark.map(|remark| {
                div()
                    .h(REMARK - GAP)
                    .flex_none()
                    .flex()
                    .items_center()
                    .text_size(text::SMALL)
                    .text_color(tokens.warning)
                    .child(remark)
            }))
            .children(group)
            .into_any_element()
    }

    fn head(&self, card: &Card, used: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let version = self.version_of(card).cloned();
        let (title, from) = match card {
            Card::Merged => {
                (t!("arknights.views.game"), Some(t!("arknights.parts.activeVersions", count = self.part.in_use())))
            }
            Card::Original => (t!("arknights.parts.gameVersion"), None),
            Card::Version(_) => {
                let version = version.as_ref();
                let title = version.map(|version| version.title().to_owned()).unwrap_or_default();
                let package = version.and_then(|version| version.game_mod.package_name.clone());
                let from = package.filter(|name| !name.is_empty() && *name != title);
                (title, from.map(|name| t!("arknights.version.package", name = name)))
            }
        };
        let title = SharedString::from(title);
        let menu = version.clone().map(|version| {
            let (part, links) = (self.part.clone(), self.links.clone());
            move |_: &mut Window, cx: &mut App| {
                Operations::global(cx).update(cx, |operations, cx| operations.menu(&part, &version, &links, cx))
            }
        });
        let name = div()
            .id("name")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .justify_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .id("title")
                            .min_w_0()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title.clone())
                            .tooltip(tooltip(title)),
                    )
                    .children(menu.clone().map(|menu| {
                        IconButton::new("more", Lucide::Ellipsis, t!("arknights.version.more")).size(px(24.)).menu(menu)
                    })),
            )
            .children(from.map(|from| div().truncate().text_size(text::SMALL).text_color(tokens.fg3).child(from)));
        let head = div()
            .h(HEAD)
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(name)
            .children(self.actions(card, used, cx));
        match menu {
            Some(menu) => head.id("head").context_menu(menu).into_any_element(),
            None => head.into_any_element(),
        }
    }

    /// Compare, high resolution, use: round buttons of one size.
    fn actions(&self, card: &Card, used: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if *card == Card::Merged {
            return Vec::new();
        }
        let tokens = cx.tokens().clone();
        let version = self.version_of(card);
        let blocked = version.is_some_and(Version::is_blocked);
        let id = version.map(|version| version.id.clone());
        let operations = Operations::global(cx);
        let busy = operations.read(cx).is_busy();
        let running = operations.read(cx).is_running(id.as_deref().unwrap_or(&self.part.key));
        let mut buttons = Vec::new();
        if self.has_pictures() && !blocked {
            if !used {
                let id = id.clone();
                buttons.push(
                    action("compare", t!("arknights.parts.compare"), tokens.fg2)
                        .cursor_pointer()
                        .hover(|style| style.bg(tokens.accent_soft2))
                        .child(icon(Lucide::GitCompareArrows, px(17.), tokens.fg2))
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.compare(id.as_deref(), false, window, cx)),
                        )
                        .into_any_element(),
                );
            }
            let sharp = Hd::of(cx).part(&self.part.key);
            let (color, label) = if sharp {
                (tokens.success, "arknights.parts.compareHDOn")
            } else {
                (tokens.fg2, "arknights.parts.compareHDOff")
            };
            let id = id.clone();
            buttons.push(
                action("hd", t!(label), color)
                    .cursor_pointer()
                    .hover(|style| style.bg(color.opacity(0.2)))
                    .child(icon(Lucide::Hd, px(18.), color))
                    .on_click(cx.listener(move |this, _, window, cx| this.compare(id.as_deref(), true, window, cx)))
                    .into_any_element(),
            );
        }
        if blocked {
            return buttons;
        }
        let state = match (used, version.is_some()) {
            (true, true) => Use::On,
            (true, false) => Use::Fixed,
            (false, _) => Use::Free,
        };
        let (label, color) = match state {
            Use::Free => ("arknights.parts.use", tokens.info),
            Use::On => ("arknights.parts.stopUsing", tokens.success),
            Use::Fixed => ("arknights.parts.inUse", tokens.success),
        };
        let mark = if running {
            Spinner::new().color(color).into_any_element()
        } else if state == Use::Free {
            div().size(px(18.)).rounded_full().border_2().border_color(color).into_any_element()
        } else {
            div()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(tokens.success)
                .child(icon(Lucide::Check, px(13.), white()))
                .into_any_element()
        };
        let active = state != Use::Fixed && !busy;
        buttons.push(
            action("use", t!(label), color)
                .child(mark)
                .when(busy && !running, |button| button.opacity(0.45))
                .when(active, |button| {
                    let part = self.part.clone();
                    button.cursor_pointer().hover(|style| style.bg(color.opacity(0.2))).on_click(
                        move |_, window, cx| {
                            operations.update(cx, |operations, cx| operations.choose(&part, id.as_deref(), window, cx));
                        },
                    )
                })
                .into_any_element(),
        );
        buttons
    }

    /// Opens the comparison of a version with the one in use, or with itself in both resolutions.
    fn compare(&self, chosen: Option<&str>, quality: bool, window: &mut Window, cx: &mut Context<Self>) {
        let sides = self.part.sides(chosen);
        if quality || sides[0] != sides[1] {
            compare::open(&self.part, &self.scope, sides, quality, window, cx);
        }
    }

    /// 「展开 3 个 MOD · 主画面相同」 below the version others look like.
    fn group_line(&self, card: &Card, cx: &mut Context<Self>) -> Option<AnyElement> {
        let group = self.group_of(card)?;
        let tokens = cx.tokens().clone();
        let open = self.expanded.contains(&group.base);
        let names: Vec<_> = self.folded(group).filter_map(|id| self.part.version(id)).map(Version::title).collect();
        let count = names.len();
        let base = group.base.clone();
        Some(
            div()
                .id("similar")
                .h(REMARK - GAP)
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(text::SMALL)
                .child(
                    Button::new(
                        "expand",
                        if open {
                            t!("arknights.parts.hideSimilar")
                        } else {
                            t!("arknights.parts.showSimilar", count = count)
                        },
                    )
                    .small()
                    .trailing(if open { Lucide::ChevronUp } else { Lucide::ChevronDown })
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_group(&base, cx))),
                )
                .child(div().min_w_0().truncate().text_color(tokens.fg3).child(format!(
                    "{} · {}",
                    t!(group.remark),
                    names.join(&t!("common.listSeparator"))
                )))
                .tooltip(tooltip(t!("arknights.parts.groupHint")))
                .into_any_element(),
        )
    }
}

fn filled() -> StyleRefinement {
    let mut style = StyleRefinement::default();
    style.size.width = Some(relative(1.).into());
    style.size.height = Some(relative(1.).into());
    style
}
