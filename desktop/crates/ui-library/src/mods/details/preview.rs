//! The large picture of a Mod: its other pictures, choosing a new one, and the model in 3D.

use qaqr_core::api::mods::{PreviewImage, ShownPreview};
use qaqr_ui::{
    prelude::*,
    viewer::{Lightbox, LightboxPage, Viewer},
};
use qaqr_ui_extras::preview3d;

use super::ModDetails;
use crate::{mods::dialogs, overview::cover};

impl ModDetails {
    fn gallery(&self) -> Option<(&[PreviewImage], usize)> {
        let gallery = &self.read.as_ref()?.gallery;
        if gallery.images.is_empty() {
            return None;
        }
        let selected = gallery.selected.as_deref();
        let shown = gallery.images.iter().position(|image| Some(image.id.as_str()) == selected).unwrap_or(0);
        Some((&gallery.images, shown))
    }

    /// Build only the current picture during a redraw. The lightbox needs the whole gallery.
    fn current_picture(&self, cx: &App) -> Option<(Picture, usize, usize)> {
        if let Some((images, shown)) = self.gallery() {
            return Some((Picture::source(&images[shown].image), shown, images.len()));
        }
        let mods = self.mods.read(cx);
        Some((mods.cover(mods.selected()?)?, 0, 1))
    }

    /// Shows another picture, which the card shows from now on as well.
    fn turn_to(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(read) = &mut self.read else { return };
        let Some(image) = read.gallery.images.get(index).cloned() else { return };
        read.gallery.selected = Some(image.id.clone());
        self.viewer.reset();
        if let Some(name) = self.name.clone() {
            let shown = ShownPreview { image: image.image, image_id: image.id };
            self.mods.update(cx, |mods, cx| mods.choose_preview(&name, shown, cx));
        }
        cx.notify();
    }

    fn open_full(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.name.as_ref().map(|name| self.mods.read(cx).title(name)).unwrap_or_default();
        let page = |picture| LightboxPage::new(picture).name(title.clone());
        let (pages, shown) = if let Some((images, shown)) = self.gallery() {
            (images.iter().map(|image| page(Picture::source(&image.image))).collect(), shown)
        } else {
            let Some((picture, _, _)) = self.current_picture(cx) else { return };
            (vec![page(picture)], 0)
        };
        Lightbox::new(pages)
            .at(shown)
            .on_page(cx.listener(|this, index: &usize, _, cx| this.turn_to(*index, cx)))
            .open(window, cx);
    }

    fn choose_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.name.clone() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let Some(file) = dialogs::pick_picture(t!("desktop.mods.choosePreview")).await else { return };
            let _ = this.update(cx, |this, cx| {
                this.mods.update(cx, |mods, cx| mods.set_preview_file(&name, file, cx));
            });
        })
        .detach();
    }

    /// Cuts the shown picture and keeps the result as a new one.
    fn crop_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(name), Some(read)) = (self.name.clone(), &self.read) else { return };
        let Some(source) = read.gallery.selected_image().or(read.preview.as_ref()).cloned() else { return };
        let mods = self.mods.clone();
        cover::crop(source, None, window, cx, move |bytes, _, cx| {
            mods.update(cx, |mods, cx| mods.set_preview_bytes(&name, bytes, cx));
        });
    }

    fn preview_menu(&mut self, cx: &mut Context<Self>) -> Menu {
        let has_picture = self.current_picture(cx).is_some();
        Menu::new()
            .item(
                MenuItem::new(t!("desktop.mods.choosePreview"))
                    .icon(Lucide::ImagePlus)
                    .on_click(cx.listener(|this, _, window, cx| this.choose_picture(window, cx))),
            )
            .item(
                MenuItem::new(t!("mods.actions.pastePreview"))
                    .icon(Lucide::ClipboardPaste)
                    .shortcut("Ctrl+V")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(name) = this.name.clone() {
                            this.mods.update(cx, |mods, cx| mods.paste_preview(&name, cx));
                        }
                    })),
            )
            .item(
                MenuItem::new(t!("desktop.mods.cropPreview"))
                    .icon(Lucide::Crop)
                    .disabled(!has_picture)
                    .on_click(cx.listener(|this, _, window, cx| this.crop_picture(window, cx))),
            )
    }

    fn toggle_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.model = match self.model.take() {
            Some(_) => None,
            None => {
                let mods = self.mods.read(cx);
                let target = mods.selected().map(|item| preview3d::PreviewTarget {
                    character: mods.character().clone(),
                    name: item.name.clone().into(),
                    title: item.display_name.clone().into(),
                });
                target.map(|target| cx.new(|cx| preview3d::ModelPreview::new(target, window, cx)))
            }
        };
        cx.notify();
    }

    pub(super) fn preview(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let mods = self.mods.read(cx);
        let has_model = mods.selected().is_some_and(preview3d::supports);
        let menu = |button: IconButton, cx: &mut Context<Self>| button.menu(view_menu(cx, |this, _, cx| this.preview_menu(cx)));
        let model = |active: bool, cx: &mut Context<Self>| {
            IconButton::new("model", Lucide::Rotate3d, t!("mods.efmr3d.title"))
                .small()
                .on_image()
                .active(active)
                .on_click(cx.listener(|this, _, window, cx| this.toggle_model(window, cx)))
        };
        let frame = div().relative().w_full().overflow_hidden().rounded(radius::CARD);

        if let Some(preview) = self.model.clone() {
            let button = model(true, cx);
            return frame
                .h(px(360.))
                .bg(tokens.sunken)
                .child(preview)
                .child(div().absolute().top(px(8.)).left(px(8.)).p(px(2.)).rounded_full().plate(&tokens).child(button))
                .into_any_element();
        }
        let Some((picture, shown, count)) = self.current_picture(cx) else {
            let button = menu(IconButton::new("preview", Lucide::ImagePlus, t!("desktop.mods.changePreview")).filled(), cx);
            return frame
                .h(px(148.))
                .bg(tokens.field)
                .border_1()
                .border_dashed()
                .border_color(tokens.line_strong)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .text_size(text::SMALL)
                .text_color(tokens.fg3)
                .child(div().flex().gap(px(6.)).child(button).when(has_model, |row| {
                    row.child(
                        IconButton::new("model", Lucide::Rotate3d, t!("mods.efmr3d.title"))
                            .filled()
                            .on_click(cx.listener(|this, _, window, cx| this.toggle_model(window, cx))),
                    )
                }))
                .child(t!("desktop.mods.noPreview"))
                .into_any_element();
        };

        let behind = picture.clone().focus(0.5, 0.3);
        let change = menu(
            IconButton::new("preview", Lucide::ImagePlus, t!("desktop.mods.changePreview")).small().on_image(),
            cx,
        );
        let viewer = Viewer::new("preview", &self.viewer, picture)
            .corner(radius::CARD)
            .pages(shown, count, cx.listener(|this, index: &usize, _, cx| this.turn_to(*index, cx)))
            .on_full_screen(cx.listener(|this, _: &(), window, cx| this.open_full(window, cx)))
            .when(has_model, |viewer| viewer.action(model(false, cx)))
            .action(change);
        // Pictures of any shape sit whole in the same frame, on a blurred copy of themselves.
        frame
            .h(self.preview_height())
            .bg(tokens.sunken)
            .when(tokens.effects, |frame| {
                frame
                    .child(div().absolute().inset_0().child(behind.rounded(radius::CARD)))
                    .child(div().absolute().inset_0().rounded(radius::CARD).bg(black().opacity(0.34)).backdrop_blur(px(30.)))
            })
            .child(viewer)
            .into_any_element()
    }

    /// Grows with the panel, so that a wide panel shows a large picture.
    pub(in crate::mods) fn preview_height(&self) -> Pixels {
        let width = self.width.get();
        if width == px(0.) { px(310.) } else { (width * 0.94).clamp(px(240.), px(520.)).round() }
    }
}
