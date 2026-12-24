//! Pictures and texts in their simplest form, with the shape of the controls that will replace them.

use std::{rc::Rc, sync::Arc};

use qaqr_core::api::sites::{Block, RichText};
use qaqr_ui::prelude::*;

#[derive(Clone)]
pub struct ViewerState(FocusHandle);
impl ViewerState {
    pub fn new(cx: &mut App) -> Self {
        Self(cx.focus_handle())
    }
    pub fn focus_handle(&self) -> FocusHandle {
        self.0.clone()
    }
    pub fn reset(&self) {}
}
#[derive(IntoElement)]
pub struct Viewer {
    id: ElementId,
    state: ViewerState,
    picture: Picture,
    pages: Option<(usize, usize, Rc<dyn Fn(&usize, &mut Window, &mut App)>)>,
    actions: Vec<AnyElement>,
    corner: Pixels,
}
impl Viewer {
    pub fn new(id: impl Into<ElementId>, state: &ViewerState, picture: Picture) -> Self {
        Self { id: id.into(), state: state.clone(), picture, pages: None, actions: vec![], corner: radius::CARD }
    }
    pub fn pages(mut self, shown: usize, count: usize, on: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.pages = Some((shown, count, Rc::new(on)));
        self
    }
    pub fn on_full_screen(self, _: impl Fn(&(), &mut Window, &mut App) + 'static) -> Self {
        self
    }
    pub fn action(mut self, button: impl IntoElement) -> Self {
        self.actions.push(button.into_any_element());
        self
    }
    pub fn corner(mut self, corner: Pixels) -> Self {
        self.corner = corner;
        self
    }
}
impl RenderOnce for Viewer {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let pages = self.pages;
        div()
            .id(self.id)
            .size_full()
            .relative()
            .track_focus(&self.state.0)
            .on_key_down(move |event, window, cx| {
                if let Some((shown, count, on)) = &pages {
                    match event.keystroke.key.as_str() {
                        "right" if shown + 1 < *count => on(&(shown + 1), window, cx),
                        "left" if *shown > 0 => on(&(shown - 1), window, cx),
                        _ => {}
                    }
                }
            })
            .child(self.picture.contain())
            .child(div().absolute().right(px(12.)).bottom(px(12.)).flex().children(self.actions))
    }
}
pub struct LightboxPage;
impl LightboxPage {
    pub fn new(_: Picture) -> Self {
        Self
    }
    pub fn thumb(self, _: Picture) -> Self {
        self
    }
    pub fn name(self, _: impl Into<SharedString>) -> Self {
        self
    }
}
pub struct Lightbox;
impl Lightbox {
    pub fn new(_: Vec<LightboxPage>) -> Self {
        Self
    }
    pub fn at(self, _: usize) -> Self {
        self
    }
    pub fn on_page(self, _: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self
    }
    pub fn open(self, _: &mut Window, _: &mut App) {}
}


#[derive(IntoElement)]
pub struct RichTextView(Arc<RichText>);
impl RichTextView {
    pub fn new(_: impl Into<ElementId>, text: Arc<RichText>) -> Self {
        Self(text)
    }
    pub fn picture(self, _: impl Fn(&str) -> Picture + 'static) -> Self {
        self
    }
    pub fn on_link(self, _: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self
    }
}
impl RenderOnce for RichTextView {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().flex().flex_col().gap(px(8.)).children(self.0.blocks.iter().map(|block| match block {
            Block::Paragraph { text } | Block::Heading { text, .. } => {
                div().child(text.iter().map(|run| run.text.as_str()).collect::<String>())
            }
            _ => div(),
        }))
    }
}
