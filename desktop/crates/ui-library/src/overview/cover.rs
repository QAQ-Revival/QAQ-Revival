//! Cutting a picture to the shape it is shown in.

use std::path::PathBuf;

use qaqr_core::{
    api::characters::{self, NewImage},
    characters::images::{ImageSource, crop_picture},
    task,
};
use qaqr_ui::{
    prelude::*,
    viewer::{Cropper, CropperState},
};

use super::{CoverShape, report};
use crate::library::LibraryExt as _;

struct Form {
    busy: bool,
    error: Option<SharedString>,
}

/// Lets the user choose a part of a picture and hands it over as JPEG. `aspect` is its height as a
/// multiple of its width; without one the shape is free.
pub fn crop(
    source: ImageSource,
    aspect: Option<f32>,
    window: &mut Window,
    cx: &mut App,
    then: impl Fn(Vec<u8>, &mut Window, &mut App) + 'static,
) {
    let state = CropperState::new(cx);
    let form = cx.new(|_| Form { busy: false, error: None });
    let then = std::rc::Rc::new(then);
    let body = {
        let (state, form, source) = (state.clone(), form.clone(), source.clone());
        move |_: &mut Window, cx: &mut App| {
            let cropper = Cropper::new(&state, Picture::source(&source));
            let cropper = match aspect {
                Some(aspect) => cropper.aspect(1. / aspect),
                None => cropper,
            };
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(div().h(px(400.)).child(cropper))
                .children(form.read(cx).error.clone().map(|error| Notice::new(Tone::Danger, error)))
        }
    };
    let buttons = move |_: &mut Window, cx: &mut App| {
        let busy = form.read(cx).busy;
        let (state, form, then, source) = (state.clone(), form.clone(), then.clone(), source.clone());
        let cut = move |window: &mut Window, cx: &mut App| {
            form.update(cx, |form, cx| {
                (form.busy, form.error) = (true, None);
                cx.notify();
            });
            let (area, source, form, then) = (state.area(), source.clone(), form.clone(), then.clone());
            window
                .spawn(cx, async move |cx| {
                    let result = task::attempt(move || crop_picture(&source.load()?, area)).await;
                    let _ = cx.update(|window, cx| match result {
                        Ok(part) => {
                            close_layer(window, cx);
                            then(part, window, cx);
                        }
                        Err(error) => form.update(cx, |form, cx| {
                            (form.busy, form.error) = (false, Some(error.to_string().into()));
                            cx.notify();
                        }),
                    });
                })
                .detach();
        };
        vec![
            DialogButton::cancel().disabled(busy),
            DialogButton::new(t!("characters.cover.confirmCrop")).primary().keep_open().busy(busy).on_click(cut),
        ]
    };
    Dialog::new(t!("desktop.library.crop")).width(px(520.)).body_with(body).buttons(buttons).open(window, cx);
}

/// Gives a character a part of this picture as its cover.
pub fn edit_character(name: SharedString, picture: PathBuf, window: &mut Window, cx: &mut App) {
    let Some(source) = ImageSource::file(picture) else { return };
    let shape = CoverShape::of(cx.library().read(cx).game_id());
    crop(source, Some(shape.aspect()), window, cx, move |part, window, cx| {
        let name = name.to_string();
        let library = cx.library();
        let saved = library.update(cx, |_, cx| {
            cx.spawn(async move |library, cx| {
                let image = NewImage::Bytes { mime: "image/jpeg".into(), bytes: part };
                let shown = name.clone();
                task::attempt(move || characters::set_character_cover(&name, image)).await?;
                let _ = library.update(cx, |library, cx| library.reload(cx));
                Ok(t!("characters.cover.updated", editingCharName = shown))
            })
        });
        report(saved, window, cx);
    });
}
