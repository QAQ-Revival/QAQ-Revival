//! Until the kit's viewer is there.

use qaqr_ui::prelude::*;

#[derive(Clone)]
pub struct ViewerState;
impl ViewerState {
    pub fn new(_: &mut App) -> Self {
        Self
    }
    pub fn reset(&self) {}
}
#[derive(IntoElement)]
pub struct Viewer(Picture, Vec<AnyElement>);
impl Viewer {
    pub fn new(_: &'static str, _: &ViewerState, picture: Picture) -> Self {
        Self(picture, Vec::new())
    }
    pub fn corner(self, _: Pixels) -> Self {
        self
    }
    pub fn pages(self, _: usize, _: usize, _: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self
    }
    pub fn on_full_screen(self, _: impl Fn(&(), &mut Window, &mut App) + 'static) -> Self {
        self
    }
    pub fn action(mut self, element: impl IntoElement) -> Self {
        self.1.push(element.into_any_element());
        self
    }
}
impl RenderOnce for Viewer {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        div().relative().size_full().child(self.0.contain()).child(
            div().absolute().right(px(10.)).bottom(px(10.)).p(px(2.)).flex().rounded_full().plate(&tokens).children(self.1),
        )
    }
}
pub struct LightboxPage;
impl LightboxPage {
    pub fn new(_: Picture) -> Self {
        Self
    }
    pub fn name(self, _: SharedString) -> Self {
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
