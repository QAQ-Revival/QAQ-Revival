//! Minimise, maximise and close. The system draws its snap menu over the middle one.

use qaqr_ui::prelude::*;

pub fn window_buttons(window: &Window, cx: &App) -> impl IntoElement {
    let tokens = cx.tokens().clone();
    let restore = window.is_maximized();
    let (middle, label) = match restore {
        true => (Lucide::Copy, t!("native.window.restore")),
        false => (Lucide::Square, t!("native.window.maximize")),
    };
    let dim = !window.is_window_active();
    let buttons = [
        (WindowControlArea::Min, "minimize", Lucide::Minus, px(16.), t!("native.window.minimize")),
        (WindowControlArea::Max, "maximize", middle, px(if restore { 13. } else { 12. }), label),
        (WindowControlArea::Close, "close", Lucide::X, px(16.), t!("native.window.close")),
    ];
    div().flex().flex_none().children(buttons.map(|(area, id, name, size, label)| {
        let close = matches!(area, WindowControlArea::Close);
        let hovered = if close { white() } else { tokens.fg };
        let color = if dim { tokens.fg3 } else { tokens.fg2 };
        div()
            .id(id)
            .group(id)
            .role(Role::Button)
            .aria_label(label)
            .w(px(42.))
            .h(px(34.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(9.))
            .hover(|style| style.bg(if close { tokens.danger } else { tokens.control_hover }))
            .window_control_area(area)
            .child(
                svg()
                    .path(name.path())
                    .size(size)
                    .text_color(color)
                    .group_hover(id, move |style| style.text_color(hovered)),
            )
    }))
}
