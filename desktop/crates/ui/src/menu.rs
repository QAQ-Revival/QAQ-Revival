//! Menus: a list of actions or choices on glass.
//!
//! ```ignore
//! Button::new("more", "更多").menu(view_menu(cx, |this, _, cx| {
//!     Menu::new()
//!         .item(MenuItem::new("打开文件夹").icon(Lucide::FolderOpen).on_click(cx.listener(Self::open)))
//!         .separator()
//!         .item(MenuItem::new("删除").icon(Lucide::Trash).danger().on_click(cx.listener(Self::delete)))
//! }))
//! ```

use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, Role, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window,
    base::TestSupportExt, canvas, div, prelude::FluentBuilder, px,
};

use crate::{
    icon::{Lucide, icon},
    label::Tone,
    overlay::{
        Overlay,
        popup::{self, MenuBuilder, WINDOW_MARGIN},
    },
    surface::{Surface, hairline},
    theme::{ThemeExt, Tokens, radius, text},
};

pub use crate::overlay::popup::{close_popup, open_menu_at};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    None,
    /// One of several that exclude each other.
    Choice(bool),
    /// One of several that go together.
    Check(bool),
}

/// An action or a choice in a menu.
pub struct MenuItem {
    label: SharedString,
    icon: Option<Lucide>,
    icon_tone: Option<Tone>,
    picture: Option<Rc<dyn Fn() -> AnyElement>>,
    description: Option<SharedString>,
    shortcut: Option<SharedString>,
    trailing: Option<SharedString>,
    mark: Mark,
    danger: bool,
    disabled: bool,
    keep_open: bool,
    submenu: Option<MenuBuilder>,
    on_click: Option<ClickHandler>,
}

impl MenuItem {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            icon_tone: None,
            picture: None,
            description: None,
            shortcut: None,
            trailing: None,
            mark: Mark::None,
            danger: false,
            disabled: false,
            keep_open: false,
            submenu: None,
            on_click: None,
        }
    }
    /// One of several choices that exclude each other; the chosen one has a check mark.
    pub fn choice(label: impl Into<SharedString>, chosen: bool) -> Self {
        let mut item = Self::new(label);
        item.mark = Mark::Choice(chosen);
        item
    }
    /// One of several choices that go together. The menu stays open when it is clicked.
    pub fn check(label: impl Into<SharedString>, checked: bool) -> Self {
        let mut item = Self::new(label);
        item.mark = Mark::Check(checked);
        item.keep_open = true;
        item
    }
    pub fn icon(mut self, icon: Lucide) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn icon_tone(mut self, tone: Tone) -> Self {
        self.icon_tone = Some(tone);
        self
    }
    /// Something else at the place of the icon, 18 pixels in size: a game's icon, a portrait.
    pub fn picture<E: IntoElement>(mut self, picture: impl Fn() -> E + 'static) -> Self {
        self.picture = Some(Rc::new(move || picture().into_any_element()));
        self
    }
    /// A second line that explains the entry.
    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }
    /// The key that does the same, such as `Ctrl+O`.
    pub fn shortcut(mut self, keys: impl Into<SharedString>) -> Self {
        self.shortcut = Some(keys.into());
        self
    }
    /// A short remark at the right, such as a count.
    pub fn trailing(mut self, text: impl Into<SharedString>) -> Self {
        self.trailing = Some(text.into());
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Leaves the menu open when the entry is clicked.
    pub fn keep_open(mut self) -> Self {
        self.keep_open = true;
        self
    }
    pub fn submenu(mut self, build: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        self.submenu = Some(Rc::new(build));
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    pub(crate) fn is_disabled(&self) -> bool {
        self.disabled
    }
    pub(crate) fn keeps_open(&self) -> bool {
        self.keep_open
    }
    pub(crate) fn handler(&self) -> Option<ClickHandler> {
        self.on_click.clone()
    }
    pub(crate) fn submenu_builder(&self) -> Option<MenuBuilder> {
        self.submenu.clone()
    }
}

enum Entry {
    Item(MenuItem),
    Separator,
    Heading(SharedString),
}

/// The entries of a menu.
#[derive(Default)]
pub struct Menu {
    title: Option<SharedString>,
    entries: Vec<Entry>,
    width: Option<Pixels>,
}

/// Builds a menu from the state of a view. The menu is built again while it is open, so its marks
/// follow the state.
pub fn view_menu<V: 'static>(
    cx: &Context<V>,
    build: impl Fn(&mut V, &mut Window, &mut Context<V>) -> Menu + 'static,
) -> impl Fn(&mut Window, &mut App) -> Menu + 'static {
    let view = cx.entity().downgrade();
    move |window, cx| view.update(cx, |view, cx| build(view, window, cx)).unwrap_or_default()
}

/// What the overlay knows about an open menu.
pub(crate) struct Shown {
    pub overlay: Entity<Overlay>,
    pub level: usize,
    pub selected: Option<usize>,
    pub expanded: Option<usize>,
    pub entry: Rc<Cell<Bounds<Pixels>>>,
    pub scroll: ScrollHandle,
    pub min_width: Option<Pixels>,
}

impl Menu {
    pub(crate) const PADDING: Pixels = px(5.);

    pub fn new() -> Self {
        Self::default()
    }
    /// A short line on top that says what the menu is about.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }
    pub fn item(mut self, item: MenuItem) -> Self {
        self.entries.push(Entry::Item(item));
        self
    }
    pub fn items(mut self, items: impl IntoIterator<Item = MenuItem>) -> Self {
        self.entries.extend(items.into_iter().map(Entry::Item));
        self
    }
    /// A line between groups. At the start, at the end and next to another line it is left out.
    pub fn separator(mut self) -> Self {
        self.entries.push(Entry::Separator);
        self
    }
    /// The name of the entries that follow.
    pub fn heading(mut self, text: impl Into<SharedString>) -> Self {
        self.entries.push(Entry::Heading(text.into()));
        self
    }
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    pub(crate) fn item_at(&self, index: usize) -> Option<&MenuItem> {
        match self.entries.get(index)? {
            Entry::Item(item) => Some(item),
            _ => None,
        }
    }

    pub(crate) fn into_item(mut self, index: usize) -> Option<MenuItem> {
        if index >= self.entries.len() {
            return None;
        }
        match self.entries.swap_remove(index) {
            Entry::Item(item) => Some(item),
            _ => None,
        }
    }

    fn selectable(&self, index: usize) -> bool {
        self.item_at(index).is_some_and(|item| !item.disabled)
    }

    /// The entry below `from`, at the end the first one.
    pub(crate) fn next(&self, from: Option<usize>) -> Option<usize> {
        let count = self.entries.len();
        let start = from.map_or(0, |index| index + 1);
        (0..count).map(|offset| (start + offset) % count).find(|index| self.selectable(*index))
    }

    pub(crate) fn previous(&self, from: Option<usize>) -> Option<usize> {
        let count = self.entries.len();
        let start = from.unwrap_or(0) + count;
        (1..=count).map(|offset| (start - offset) % count).find(|index| self.selectable(*index))
    }

    /// The next entry whose name begins with what was typed.
    pub(crate) fn starting_with(&self, typed: &str, selected: Option<usize>) -> Option<usize> {
        let count = self.entries.len();
        let start = selected.map_or(0, |index| if typed.chars().count() > 1 { index } else { index + 1 });
        (0..count).map(|offset| (start + offset) % count).find(|index| {
            self.selectable(*index)
                && self.item_at(*index).is_some_and(|item| item.label.to_lowercase().starts_with(typed))
        })
    }

    /// Lines that separate nothing are not drawn, but keep their index.
    fn hidden_separators(&self) -> Vec<bool> {
        let mut hidden = vec![false; self.entries.len()];
        let mut open = false;
        let mut last = None;
        for (index, entry) in self.entries.iter().enumerate() {
            if let Entry::Separator = entry {
                hidden[index] = !open;
                if open {
                    last = Some(index);
                }
                open = false;
            } else {
                open = true;
                last = None;
            }
        }
        if let Some(index) = last {
            hidden[index] = true;
        }
        hidden
    }

    pub(crate) fn render(self, shown: Shown, window: &mut Window, cx: &mut App) -> AnyElement {
        let tokens = cx.tokens().clone();
        let room = window.viewport_size().height - WINDOW_MARGIN * 2.;
        let hidden = self.hidden_separators();
        let leading = self.entries.iter().any(|entry| {
            matches!(entry, Entry::Item(item) if item.icon.is_some() || item.picture.is_some() || matches!(item.mark, Mark::Check(_)))
        });
        let trailing =
            self.entries.iter().any(|entry| matches!(entry, Entry::Item(item) if matches!(item.mark, Mark::Choice(_))));
        let rows = self.entries.into_iter().zip(hidden).enumerate().map(|(index, (entry, hidden))| match entry {
            Entry::Separator if hidden => div().h(px(0.)).into_any_element(),
            Entry::Separator => div().py(px(5.)).px(px(8.)).flex_none().child(hairline(&tokens)).into_any_element(),
            Entry::Heading(label) => div()
                .flex_none()
                .px(px(9.))
                .pt(px(if index == 0 { 5. } else { 9. }))
                .pb(px(4.))
                .text_size(text::TINY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.fg3)
                .child(label)
                .into_any_element(),
            Entry::Item(item) => row(item, index, leading, trailing, &shown, &tokens).into_any_element(),
        });
        div()
            .glass(&tokens, px(13.))
            .flex()
            .flex_col()
            .min_w(shown.min_width.unwrap_or(px(168.)))
            .map(|menu| match self.width {
                Some(width) => menu.w(width),
                None => menu.max_w(px(380.)),
            })
            .max_h(room)
            .text_size(text::BODY)
            .text_color(tokens.fg)
            .when_some(self.title, |menu, title| {
                menu.child(
                    div()
                        .flex_none()
                        .px(px(14.))
                        .pt(px(10.))
                        .pb(px(8.))
                        .border_b_1()
                        .border_color(tokens.line)
                        .text_size(text::SMALL)
                        .text_color(tokens.fg2)
                        .truncate()
                        .child(title),
                )
            })
            .child(
                div()
                    .id("entries")
                    .role(Role::Menu)
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .p(Self::PADDING)
                    .overflow_y_scroll()
                    .track_scroll(&shown.scroll)
                    .children(rows),
            )
            .into_any_element()
    }
}

/// A small square with a check mark, for menus and check boxes.
pub(crate) fn check_square(checked: bool, size: Pixels, tokens: &Tokens) -> impl IntoElement + use<> {
    div().size(size).flex().flex_none().items_center().justify_center().rounded(size * 0.3).map(|square| {
        if checked {
            square.bg(tokens.accent).child(icon(Lucide::Check, size * 0.75, tokens.accent_fg))
        } else {
            square.bg(tokens.field).border_1().border_color(tokens.fg3.opacity(0.55))
        }
    })
}

fn row(
    item: MenuItem,
    index: usize,
    leading: bool,
    trailing: bool,
    shown: &Shown,
    tokens: &Tokens,
) -> impl IntoElement + use<> {
    let selected = shown.selected == Some(index);
    let expanded = shown.expanded == Some(index);
    let label = item.label.clone();
    let color: Hsla = if item.danger { tokens.danger } else { tokens.fg };
    let chosen = item.mark == Mark::Choice(true);
    let icon_color = match item.icon_tone {
        Some(tone) => tone.color(tokens),
        None if item.danger => tokens.danger,
        None => tokens.fg2,
    };
    let fill = if item.danger { tokens.danger_soft } else { tokens.control_hover };
    let submenu = item.submenu.clone();
    let (disabled, level) = (item.disabled, shown.level);
    let hint = |text: SharedString| {
        div().flex_none().pl(px(18.)).text_size(text::SMALL).text_color(tokens.fg3).child(text)
    };
    let mut line = div()
        .id(("entry", index))
        .test_support()
        .role(match item.mark {
            Mark::None => Role::MenuItem,
            Mark::Choice(_) => Role::MenuItemRadio,
            Mark::Check(_) => Role::MenuItemCheckBox,
        })
        .aria_label(label.clone())
        .relative()
        .min_h(px(32.))
        .py(px(if item.description.is_some() { 6. } else { 0. }))
        .px(px(9.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(9.))
        .rounded(radius::CONTROL - px(1.))
        .when(selected || expanded, |row| row.bg(fill))
        .map(|row| if disabled { row.opacity(0.42).cursor_default() } else { row.cursor_pointer() });
    if leading {
        line = line.child(match (item.mark, &item.picture, item.icon) {
            (Mark::Check(checked), ..) => check_square(checked, px(16.), tokens).into_any_element(),
            (_, Some(picture), _) => div().size(px(18.)).flex_none().child(picture()).into_any_element(),
            (_, None, Some(name)) => icon(name, px(16.), icon_color).into_any_element(),
            _ => div().size(px(16.)).flex_none().into_any_element(),
        });
        if let (Mark::Check(_), Some(name)) = (item.mark, item.icon) {
            line = line.child(icon(name, px(16.), icon_color));
        }
    }
    line = line.child(
        div()
            .min_w_0()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(1.))
            .child(
                div()
                    .truncate()
                    .text_color(if chosen { tokens.accent_text } else { color })
                    .when(chosen, |label| label.font_weight(FontWeight::SEMIBOLD))
                    .child(label),
            )
            .when_some(item.description.clone(), |label, description| {
                label.child(div().text_size(text::SMALL).text_color(tokens.fg3).child(description))
            }),
    );
    if let Some(text) = item.trailing.clone() {
        line = line.child(hint(text));
    }
    if let Some(keys) = item.shortcut.clone() {
        line = line.child(hint(keys));
    }
    if item.submenu.is_some() {
        line = line.child(div().flex_none().ml(px(6.)).child(icon(Lucide::ChevronRight, px(14.), tokens.fg3)));
    } else if trailing {
        line = line.child(
            div()
                .size(px(16.))
                .flex_none()
                .ml(px(4.))
                .when(chosen, |mark| mark.child(icon(Lucide::Check, px(16.), tokens.accent_text))),
        );
    }
    if selected || expanded {
        let entry = shown.entry.clone();
        line = line.child(canvas(move |bounds, _, _| entry.set(bounds), |_, _, _, _| {}).absolute().inset_0());
    }
    let overlay = shown.overlay.clone();
    let hovering = overlay.clone();
    let item = Rc::new(Cell::new(Some(item)));
    line.on_mouse_move(move |event, _, cx| {
        if !disabled {
            popup::hover(&hovering, level, index, submenu.clone(), event.position, cx);
        }
    })
    .on_click(move |event, window, cx| {
        cx.stop_propagation();
        if let Some(item) = item.take() {
            popup::choose(&overlay, level, index, item, false, event, window, cx);
        }
    })
}

/// Opens a menu at the pointer on a right click.
///
/// ```ignore
/// div().id(("mod", index)).context_menu(view_menu(cx, move |this, _, cx| this.mod_menu(index, cx)))
/// ```
pub trait ContextMenu: InteractiveElement + Sized {
    fn context_menu(self, build: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        let build: MenuBuilder = Rc::new(build);
        self.on_mouse_down(gpui_kit::MouseButton::Right, move |event, window, cx| {
            cx.stop_propagation();
            window.prevent_default();
            let build = build.clone();
            open_menu_at(event.position, move |window, cx| build(window, cx), window, cx);
        })
    }
}

impl<E: InteractiveElement> ContextMenu for E {}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> Menu {
        Menu::new()
            .separator()
            .heading("one")
            .item(MenuItem::new("Alpha").disabled(true))
            .item(MenuItem::new("Beta"))
            .separator()
            .separator()
            .item(MenuItem::new("Gamma"))
            .separator()
    }

    #[test]
    fn arrows_skip_what_cannot_be_chosen_and_wrap() {
        let menu = menu();
        assert_eq!(menu.next(None), Some(3));
        assert_eq!(menu.next(Some(3)), Some(6));
        assert_eq!(menu.next(Some(6)), Some(3));
        assert_eq!(menu.previous(None), Some(6));
        assert_eq!(menu.previous(Some(3)), Some(6));
        assert_eq!(menu.starting_with("g", None), Some(6));
        assert_eq!(Menu::new().next(None), None);
    }

    #[test]
    fn lines_that_separate_nothing_are_hidden() {
        assert_eq!(menu().hidden_separators(), [true, false, false, false, false, true, false, true]);
    }
}
