//! The stories and the operator a part is shown with, below its versions. Each leads to its page.

use qaqr_core::games::arknights::view::relations::relations;
use qaqr_ui::prelude::*;

use crate::{
    library::ArknightsLibrary,
    page::{Links, Target},
};

/// Stories listed before the rest is folded.
const LISTED: usize = 3;

#[derive(IntoElement)]
pub struct Related {
    part: String,
    /// The story whose page this is on.
    story: Option<SharedString>,
    /// The operator whose page this is on.
    character: Option<SharedString>,
    links: Links,
}

impl Related {
    pub fn new(part: String, story: Option<SharedString>, character: Option<SharedString>, links: Links) -> Self {
        Self { part, story, character, links }
    }
}

impl RenderOnce for Related {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if !self.part.starts_with("avg/") {
            return div().into_any_element();
        }
        let tokens = cx.tokens().clone();
        let library = ArknightsLibrary::global(cx);
        let links = {
            let directory = library.read(cx).directory();
            relations(&directory.book, &directory.operators, &self.part, self.story.as_deref())
        };
        let operators: Vec<_> =
            links.operators.into_iter().filter(|(_, name)| self.character.as_deref() != Some(name.as_str())).collect();
        if operators.is_empty() && links.stories.is_empty() {
            return div().into_any_element();
        }
        let open = window.use_keyed_state(SharedString::from(format!("related {}", self.part)), cx, |_, _| false);
        let is_open = *open.read(cx);
        let count = links.stories.len();
        let shown = if is_open { count } else { count.min(LISTED) };
        let open_page = self.links.open.clone();
        let link = |id: String, name: String, target: Target| {
            let open_page = open_page.clone();
            div()
                .id(SharedString::from(id))
                .h(px(34.))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(radius::CONTROL)
                .bg(tokens.control)
                .cursor_pointer()
                .hover(|style| style.bg(tokens.control_hover))
                .child(div().min_w_0().truncate().child(name))
                .child(icon(Lucide::ChevronRight, px(14.), tokens.fg3))
                .on_click(move |_, window, cx| open_page(target.clone(), None, window, cx))
        };
        div()
            .pt(px(18.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .when(!operators.is_empty(), |section| {
                section.child(heading(t!("arknights.storyRelations.operators"))).child(
                    div().flex().flex_wrap().gap(px(8.)).children(
                        operators.into_iter().map(|(id, name)| link(id, name.clone(), Target::Operator(name.into()))),
                    ),
                )
            })
            .when(count > 0, |section| {
                section
                    .child(heading(t!("arknights.storyRelations.title", count = count)))
                    .child(
                        div().flex().flex_wrap().gap(px(8.)).children(
                            links
                                .stories
                                .into_iter()
                                .take(shown)
                                .map(|story| link(story.id.clone(), story.title, Target::Story(story.id.into()))),
                        ),
                    )
                    .when(count > LISTED, |section| {
                        let text = if is_open {
                            t!("arknights.storyRelations.collapse")
                        } else {
                            t!("arknights.storyRelations.expand", count = count)
                        };
                        section.child(div().flex().child(Button::new("all stories", text).ghost().small().on_click(
                            move |_, _, cx| {
                                open.update(cx, |open, cx| {
                                    *open = !*open;
                                    cx.notify();
                                });
                            },
                        )))
                    })
            })
            .into_any_element()
    }
}

fn heading(text: String) -> Div {
    div().text_size(text::LARGE).font_weight(FontWeight::SEMIBOLD).child(text)
}
