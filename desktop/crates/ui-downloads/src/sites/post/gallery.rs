//! The pictures of a post, and its neighbours in the wall.

use qaqr_core::api::sites::{PostImage, Source};
use qaqr_ui::{
    collection::VirtualList,
    prelude::*,
    strip::ThumbStrip,
};

use super::{PostEvent, PostSheet};
use crate::sites::art::{art, art_or};

/// The large form of a picture. When it cannot be had, the small one is shown.
fn large(source: Source, game_id: &str, image: &PostImage) -> Picture {
    art_or(source, game_id, &image.url, &image.thumbnail)
}

fn small(source: Source, game_id: &str, image: &PostImage) -> Picture {
    art(source, game_id, if image.thumbnail.is_empty() { &image.url } else { &image.thumbnail })
}

impl PostSheet {
    fn pictures(&self) -> &[PostImage] {
        self.detail.as_ref().map(|detail| &*detail.gallery).filter(|gallery| !gallery.is_empty()).unwrap_or(&self.preview)
    }

    pub(super) fn show_picture(&mut self, index: usize, cx: &mut Context<Self>) {
        self.picture = index;
        self.viewer.reset();
        cx.notify();
    }

    pub(super) fn render_gallery(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let pictures = self.pictures();
        let shown = self.picture.min(pictures.len().saturating_sub(1));
        let game = self.game_id().to_owned();
        let stage = div().flex_1().min_h_0().w_full();
        let stage = match pictures.get(shown) {
            Some(image) => {
                let url = SharedString::from(image.url.clone());
                stage.child(
                    Viewer::new("picture", &self.viewer, large(self.source, &game, image).animated(true).exchange("stage"))
                        .corner(px(0.))
                        .pages(
                            shown,
                            pictures.len(),
                            cx.listener(|this, index: &usize, _, cx| this.show_picture(*index, cx)),
                        )
                        .on_full_screen(cx.listener(|this, _: &(), window, cx| this.open_lightbox(window, cx)))
                        .action(
                            IconButton::new("original", Lucide::ExternalLink, t!("downloads.post.viewImage"))
                                .small()
                                .on_image()
                                .on_click(cx.listener(move |this, _, _, cx| this.link(url.clone(), cx))),
                        ),
                )
            }
            None => stage.flex().items_center().justify_center().child(if self.loading {
                Spinner::new().into_any_element()
            } else {
                EmptyState::new(Lucide::ImageOff, t!("downloads.post.noImages")).into_any_element()
            }),
        };
        let strip = (pictures.len() > 1).then(|| {
            let strip = ThumbStrip::new("pictures", shown).size(px(56.)).on_change(cx.listener(
                |this, index: &usize, _, cx| this.show_picture(*index, cx),
            ));
            let strip = pictures.iter().fold(strip, |strip, image| strip.picture(Some(small(self.source, &game, image))));
            div().flex_none().w_full().px(px(12.)).py(px(8.)).border_t_1().border_color(tokens.line).child(strip)
        });
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            // Without the neighbours this is the left edge of the sheet.
            .when(self.posts.len() < 2, |gallery| gallery.rounded_l(radius::ISLAND - px(1.)))
            .bg(tokens.sunken.opacity(0.6))
            .child(stage)
            .children(strip)
    }

    /// Has the next pictures ready before the user goes there.
    pub(super) fn prefetch(&mut self, extent: Pixels, window: &Window, cx: &mut App) {
        let place = (self.index, self.picture, self.pictures().len());
        if self.prefetched != Some(place) {
            self.prefetched = Some(place);
            let next = self.pictures().iter().skip(self.picture + 1).take(2);
            let next: Vec<Picture> = next.map(|image| large(self.source, self.game_id(), image).animated(true)).collect();
            qaqr_ui::picture::prefetch(next, extent, window, cx);
        }
    }

    fn open_lightbox(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (source, game) = (self.source, self.game_id().to_owned());
        let pages = self.pictures().iter().map(|image| {
            LightboxPage::new(large(source, &game, image)).thumb(small(source, &game, image)).name(image.name.clone())
        });
        let view = cx.weak_entity();
        Lightbox::new(pages.collect())
            .at(self.picture)
            // The sheet stands at the same picture when full screen ends.
            .on_page(move |index: &usize, _, cx| {
                let _ = view.update(cx, |this, cx| this.show_picture(*index, cx));
            })
            .open(window, cx);
    }

    /// The posts before and after this one, small, to go through them without closing the sheet.
    pub(super) fn render_neighbours(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        div().w(px(92.)).h_full().flex_none().border_r_1().border_color(tokens.line).child(
            VirtualList::new(
                "neighbours",
                &self.neighbours,
                self.posts.len(),
                cx.processor(|this, item: usize, _, cx| this.neighbour(item, cx)),
            )
            .item_height(px(58.))
            .gap(px(6.))
            .padding(px(8.))
            .current(Some(self.index))
            .on_select(cx.listener(|this, item: &usize, _, cx| this.step_to(*item, cx))),
        )
    }

    fn neighbour(&mut self, item: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let current = item == self.index;
        let post = &self.posts[item];
        let game = post.game_id.clone().unwrap_or_default();
        div()
            .id("neighbour")
            .relative()
            .size_full()
            .rounded(px(9.))
            .cursor_pointer()
            .child(
                div()
                    .size_full()
                    .when(!current, |cover| cover.opacity(0.62).hover(|style| style.opacity(1.)))
                    .child(art(self.source, &game, &post.thumbnail).rounded(px(9.)).focus(0.5, 0.12)),
            )
            .when(current, |cell| {
                cell.child(div().absolute().inset_0().rounded(px(9.)).border_2().border_color(tokens.accent))
            })
            .tooltip(qaqr_ui::label::tooltip(post.title.clone()))
            .on_click(cx.listener(move |this, _, _, cx| this.step_to(item, cx)))
    }

    pub(super) fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(PostEvent::Close);
    }
}
