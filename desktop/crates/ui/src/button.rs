//! Buttons.

use std::rc::Rc;

use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels,
    RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window, base::TestSupportExt,
    component::spinner::Spinner, div, prelude::FluentBuilder, px,
};

use crate::{
    focus::{Focusable, focus_handle, focus_ring},
    icon::{Lucide, icon},
    label::{Tone, tooltip},
    menu::Menu,
    overlay::popup::{Content, MenuBuilder, PopupTrigger},
    surface::Surface,
    theme::{ThemeExt, height, radius, text},
};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonKind {
    /// An ordinary action.
    #[default]
    Quiet,
    /// The one main action of a page or dialog.
    Primary,
    /// An action in a row or toolbar, without a fill until hovered.
    Ghost,
    /// Deletes or cannot be undone.
    Danger,
}

/// A button with a text, an icon or both.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    icon: Option<Lucide>,
    picture: Option<AnyElement>,
    tone: Option<Tone>,
    trailing: Option<Lucide>,
    kind: ButtonKind,
    height: Pixels,
    disabled: bool,
    loading: bool,
    selected: bool,
    wide: bool,
    tooltip: Option<SharedString>,
    popup: Option<Content>,
    align_end: bool,
    on_click: Option<ClickHandler>,
}

/// Opens the button's menu or panel instead of calling a handler.
fn click_or_open(trigger: Option<PopupTrigger>, handler: Option<ClickHandler>) -> Option<ClickHandler> {
    match trigger {
        Some(trigger) => Some(Rc::new(move |_, window, cx| trigger.toggle(window, cx))),
        None => handler,
    }
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: Some(label.into()),
            icon: None,
            picture: None,
            tone: None,
            trailing: None,
            kind: ButtonKind::Quiet,
            height: height::CONTROL,
            disabled: false,
            loading: false,
            selected: false,
            wide: false,
            tooltip: None,
            popup: None,
            align_end: false,
            on_click: None,
        }
    }

    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }
    pub fn primary(self) -> Self {
        self.kind(ButtonKind::Primary)
    }
    pub fn ghost(self) -> Self {
        self.kind(ButtonKind::Ghost)
    }
    pub fn danger(self) -> Self {
        self.kind(ButtonKind::Danger)
    }
    pub fn icon(mut self, icon: Lucide) -> Self {
        self.icon = Some(icon);
        self
    }
    /// Something else at the place of the icon, 18 pixels in size, such as a portrait.
    pub fn picture(mut self, picture: impl IntoElement) -> Self {
        self.picture = Some(picture.into_any_element());
        self
    }
    /// Colours icon and text of a quiet button, to say that something about it needs attention.
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = Some(tone);
        self
    }
    /// An icon after the text, such as the arrow of a menu.
    pub fn trailing(mut self, icon: Lucide) -> Self {
        self.trailing = Some(icon);
        self
    }
    pub fn small(mut self) -> Self {
        self.height = height::SMALL;
        self
    }
    pub fn large(mut self) -> Self {
        self.height = height::LARGE;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Shows that the action is running and ignores clicks.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }
    /// Marks what the button stands for as on, such as filters that are set.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// Fills the width it is given. With a menu or panel it reads like a choice: the text at the
    /// left, the arrow at the right.
    pub fn wide(mut self) -> Self {
        self.wide = true;
        self
    }
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }
    /// Opens a menu, usually built with [`view_menu`](crate::menu::view_menu).
    pub fn menu(mut self, build: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        let build: MenuBuilder = Rc::new(build);
        self.popup = Some(Content::Menu(build));
        if self.trailing.is_none() {
            self.trailing = Some(Lucide::ChevronDown);
        }
        self
    }
    /// Opens a panel with any content. [`close_popup`](crate::menu::close_popup) closes it.
    pub fn popover<E: IntoElement>(mut self, content: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
        let render = Rc::new(move |window: &mut Window, cx: &mut App| content(window, cx).into_any_element());
        self.popup = Some(Content::Panel { render, focus: None });
        if self.trailing.is_none() {
            self.trailing = Some(Lucide::ChevronDown);
        }
        self
    }
    /// Lines the menu up with the right edge of the button.
    pub fn align_end(mut self) -> Self {
        self.align_end = true;
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let focus = focus_handle(&self.id, window, cx);
        let choice = self.wide && self.popup.is_some();
        let trigger = self.popup.map(|content| {
            let trigger = PopupTrigger::of(&self.id, window, cx).align_end(self.align_end);
            trigger.content(content);
            trigger
        });
        let open = trigger.as_ref().is_some_and(PopupTrigger::is_open);
        let place = trigger.as_ref().map(PopupTrigger::measure);
        let on_click = click_or_open(trigger, self.on_click);
        let small = self.height <= height::SMALL;
        let inactive = self.disabled || self.loading;
        let color = match self.kind {
            ButtonKind::Quiet | ButtonKind::Ghost if self.tone.is_some() => {
                self.tone.unwrap_or_default().color(&tokens)
            }
            ButtonKind::Quiet | ButtonKind::Ghost if self.selected => tokens.accent_text,
            ButtonKind::Primary => tokens.accent_fg,
            ButtonKind::Danger => tokens.danger,
            ButtonKind::Quiet => tokens.fg,
            ButtonKind::Ghost => tokens.fg2,
        };
        let icon_size = if small { px(14.) } else { px(16.) };
        let corner = if small { px(8.) } else { radius::CONTROL };
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .when_some(self.label.clone(), |button, label| button.aria_label(label))
            .relative()
            .h(self.height)
            .px(if small { px(10.) } else { px(14.) })
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(7.))
            .rounded(corner)
            .text_size(if small { text::SMALL } else { text::BODY })
            .when(self.kind == ButtonKind::Primary, |button| button.font_weight(FontWeight::SEMIBOLD))
            .text_color(color)
            .whitespace_nowrap()
            .when(self.wide, |button| button.w_full())
            .map(|button| match self.kind {
                ButtonKind::Primary => button.bg(tokens.accent_fill()).shadow(tokens.glow()),
                ButtonKind::Quiet | ButtonKind::Ghost if self.selected => button.bg(tokens.accent_soft),
                ButtonKind::Quiet => button.bg(tokens.control),
                ButtonKind::Danger => button.bg(tokens.danger_soft),
                ButtonKind::Ghost => button,
            })
            .when(open, |button| match self.kind {
                ButtonKind::Primary => button.bg(tokens.accent_press),
                _ => button.bg(tokens.control_press),
            })
            .when(inactive, |button| button.opacity(0.5).cursor_default())
            .when(!inactive, |button| {
                button
                    .control(&focus)
                    .cursor_pointer()
                    .hover(|style| match self.kind {
                        ButtonKind::Quiet | ButtonKind::Ghost if self.selected => style.bg(tokens.accent_soft2),
                        ButtonKind::Primary => style.bg(tokens.accent_hover),
                        ButtonKind::Quiet => style.bg(tokens.control_hover),
                        ButtonKind::Danger => style.bg(tokens.danger.opacity(0.24)),
                        ButtonKind::Ghost => style.bg(tokens.control).text_color(tokens.fg),
                    })
                    .active(|style| match self.kind {
                        ButtonKind::Primary => style.bg(tokens.accent_press),
                        ButtonKind::Danger => style.bg(tokens.danger.opacity(0.32)),
                        _ => style.bg(tokens.control_press),
                    })
                    .when_some(on_click, |button, handler| {
                        button.on_click(move |event, window, cx| {
                            cx.stop_propagation();
                            handler(event, window, cx)
                        })
                    })
            })
            .when_some(self.tooltip, |button, text| button.tooltip(tooltip(text)))
            .map(|button| {
                if self.loading {
                    button.child(Spinner::new().color(color))
                } else {
                    button
                        .children(self.picture.map(|picture| div().size(px(18.)).flex_none().child(picture)))
                        .when_some(self.icon, |button, name| button.child(icon(name, icon_size, color)))
                }
            })
            .when_some(self.label, |button, label| {
                if choice { button.child(div().flex_1().min_w_0().truncate().child(label)) } else { button.child(label) }
            })
            .when_some(self.trailing, |button, name| {
                button.child(icon(name, px(14.), color.opacity(0.7)))
            })
            .children(place)
            .child(focus_ring(&focus, corner, &tokens))
    }
}

/// A round button that is only an icon. Its name is told by a tooltip.
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: Lucide,
    label: SharedString,
    size: Pixels,
    active: bool,
    filled: bool,
    disabled: bool,
    loading: bool,
    danger: bool,
    red: bool,
    on_image: bool,
    badge: Option<AnyElement>,
    popup: Option<Content>,
    align_end: bool,
    request_open: bool,
    on_click: Option<ClickHandler>,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, icon: Lucide, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon,
            label: label.into(),
            size: height::CONTROL,
            active: false,
            filled: false,
            disabled: false,
            loading: false,
            danger: false,
            red: false,
            on_image: false,
            badge: None,
            popup: None,
            align_end: false,
            request_open: false,
            on_click: None,
        }
    }
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }
    pub fn small(self) -> Self {
        self.size(height::SMALL)
    }
    /// Marks the state the button switches as on.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
    /// A light disc behind the icon even when not hovered.
    pub fn filled(mut self) -> Self {
        self.filled = true;
        self
    }
    /// Turns red beneath the pointer.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    /// Is red all the time, beside a button with a harmless likeness.
    pub fn red(mut self) -> Self {
        self.red = true;
        self.danger()
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }
    /// For a button that lies on a picture: a dark plate with a white icon.
    pub fn on_image(mut self) -> Self {
        self.on_image = true;
        self
    }
    /// A small mark over the upper right corner.
    pub fn badge(mut self, badge: impl IntoElement) -> Self {
        self.badge = Some(badge.into_any_element());
        self
    }
    /// Opens a menu, usually built with [`view_menu`](crate::menu::view_menu).
    pub fn menu(mut self, build: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        let build: MenuBuilder = Rc::new(build);
        self.popup = Some(Content::Menu(build));
        self
    }
    /// Opens a panel with any content. [`close_popup`](crate::menu::close_popup) closes it.
    pub fn popover<E: IntoElement>(mut self, content: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
        let render = Rc::new(move |window: &mut Window, cx: &mut App| content(window, cx).into_any_element());
        self.popup = Some(Content::Panel { render, focus: None });
        self
    }
    /// Opens the panel from outside: when `true` in a frame and the panel is closed, it opens after that frame.
    pub fn request_open(mut self, open: bool) -> Self {
        self.request_open = open;
        self
    }
    /// Lines the menu up with the right edge of the button.
    pub fn align_end(mut self) -> Self {
        self.align_end = true;
        self
    }
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let focus = focus_handle(&self.id, window, cx);
        let trigger = self.popup.map(|content| {
            let trigger = PopupTrigger::of(&self.id, window, cx).align_end(self.align_end);
            trigger.content(content);
            if self.request_open && !trigger.is_open() {
                let trigger = trigger.clone();
                // The panel hangs from where the button is, which is known after this frame.
                window.on_next_frame(move |window, cx| {
                    if !trigger.is_open() {
                        // The button is not in the panel that may be open now.
                        crate::menu::close_popup(window, cx);
                        trigger.toggle(window, cx);
                    }
                });
            }
            trigger
        });
        let open = trigger.as_ref().is_some_and(PopupTrigger::is_open);
        let place = trigger.as_ref().map(PopupTrigger::measure);
        let on_click = click_or_open(trigger, self.on_click);
        let color = match (self.on_image, self.active) {
            (true, false) => gpui_kit::white().opacity(0.92),
            // The accent as it is: the plate is dark in both themes.
            (true, true) => tokens.accent,
            (false, true) => tokens.accent_text,
            (false, false) if self.red => tokens.danger,
            (false, false) => tokens.fg2,
        };
        let hover_color = if self.danger {
            tokens.danger
        } else if self.on_image || self.active {
            color
        } else {
            tokens.fg
        };
        let inactive = self.disabled || self.loading;
        let group = SharedString::from(format!("{:?}", self.id));
        let icon_size = (self.size * 0.52).round();
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(self.label.clone())
            .group(group.clone())
            .relative()
            .size(self.size)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_full()
            .when(self.filled, |button| button.bg(tokens.control))
            .when(self.active && !self.on_image, |button| button.bg(tokens.accent_soft))
            .when(self.on_image, |button| {
                button.child(div().absolute().inset_0().rounded_full().plate(&tokens))
            })
            .when(open, |button| button.bg(tokens.control_press))
            .when(inactive, |button| button.opacity(0.42).cursor_default())
            .when(!inactive, |button| {
                button
                    .control(&focus)
                    .cursor_pointer()
                    .hover(|style| {
                        style.bg(match (self.on_image, self.active) {
                            (true, _) => gpui_kit::black().opacity(0.34),
                            (false, true) => tokens.accent_soft2,
                            (false, false) => tokens.control_hover,
                        })
                    })
                    .active(|style| style.bg(tokens.control_press))
                    .when_some(on_click, |button, handler| {
                        button.on_click(move |event, window, cx| {
                            cx.stop_propagation();
                            handler(event, window, cx)
                        })
                    })
            })
            .when(!open, |button| button.tooltip(tooltip(self.label)))
            .map(|button| {
                if self.loading {
                    button.child(Spinner::new().color(color))
                } else {
                    button.child(
                        gpui_kit::svg()
                            .path(self.icon.path())
                            .flex_none()
                            .size(icon_size)
                            .text_color(color)
                            .when(!inactive, |icon| icon.group_hover(group, |style| style.text_color(hover_color))),
                    )
                }
            })
            .when_some(self.badge, |button, badge| {
                button.child(div().absolute().top(px(-2.)).right(px(-2.)).child(badge))
            })
            .children(place)
            .child(focus_ring(&focus, px(99.), &tokens))
    }
}
