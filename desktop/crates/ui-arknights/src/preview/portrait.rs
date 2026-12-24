//! A story portrait: its figures, and the faces each can have. A face replaces the whole figure
//! or goes where the figure shows its own.

use std::sync::Arc;

use qaqr_core::api::arknights_preview::{ItemFiles, PortraitVariant};
use qaqr_ui::{prelude::*, viewer::ViewTransform};

pub(super) struct Portrait {
    files: Arc<ItemFiles>,
    pub variant: usize,
    /// The number of the chosen face, nothing for the figure as it is.
    pub face: Option<u32>,
}

impl Portrait {
    pub fn new(files: Arc<ItemFiles>) -> Self {
        Self { files, variant: 0, face: None }
    }

    pub fn variants(&self) -> usize {
        self.files.variants.len()
    }

    pub fn current(&self) -> &PortraitVariant {
        &self.files.variants[self.variant.min(self.files.variants.len() - 1)]
    }

    pub fn size(&self) -> Size<Pixels> {
        let current = self.current();
        size(px(current.width.max(1) as f32), px(current.height.max(1) as f32))
    }

    /// Draws the figure with a zoom and lays the chosen face over it.
    pub fn drawing(&self) -> impl FnOnce(ViewTransform) -> AnyElement + 'static {
        let current = self.current();
        let face = self.face.and_then(|number| current.expressions.iter().find(|face| face.number == number));
        let whole = face.filter(|face| face.whole).map_or(&current.image, |face| &face.image);
        let figure = Picture::file(self.files.path(whole)).contain().bare();
        let whole = self.size();
        let part = face.filter(|face| !face.whole).map(|face| {
            let place = current.face;
            let share = |value: f64, of: u32| (value / f64::from(of.max(1))) as f32;
            let place = [
                share(place.x, current.width),
                share(place.y, current.height),
                share(place.width, current.width),
                share(place.height, current.height),
            ];
            // The game keeps faces in squares, whatever the shape of their place.
            (Picture::file(self.files.path(&face.image)).stretch().bare(), place)
        });
        move |view| {
            canvas(
                move |bounds, window, cx| {
                    let scale = (bounds.size.width / whole.width).min(bounds.size.height / whole.height);
                    let fitted = whole.map(|length| length * scale);
                    // The transform is about the whole viewer, so it is applied to the viewer's bounds.
                    let area = view.apply(bounds);
                    let scale = area.size.width / bounds.size.width;
                    let drawn = fitted.map(|length| length * scale);
                    let origin = area.origin
                        + point((area.size.width - drawn.width) / 2., (area.size.height - drawn.height) / 2.);
                    let mut lay = |picture: Picture, at: Point<Pixels>, extent: Size<Pixels>| {
                        let mut element = div().w(extent.width).h(extent.height).child(picture).into_any_element();
                        element.prepaint_as_root(at, extent.map(AvailableSpace::Definite), window, cx);
                        element
                    };
                    let mut layers = vec![lay(figure, origin, drawn)];
                    if let Some((picture, [x, y, width, height])) = part {
                        let at = origin + point(drawn.width * x, drawn.height * y);
                        layers.push(lay(picture, at, size(drawn.width * width, drawn.height * height)));
                    }
                    layers
                },
                |_, layers, window, cx| {
                    for mut layer in layers {
                        layer.paint(window, cx);
                    }
                },
            )
            .size_full()
            .into_any_element()
        }
    }
}
