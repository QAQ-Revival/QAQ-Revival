//! Whether pictures are drawn in high resolution: for everything, for an operator, for a part.
//! A choice further up that is off leaves the ones below as they are and does not apply them.

use std::rc::Rc;

use qaqr_core::{
    api::arknights::{Quality, QualityChange},
    games::arknights::view::stories::operator_ids,
};
use qaqr_ui::{label::tooltip, prelude::*};

use crate::library::ArknightsLibrary;

/// The choice as it is now.
pub struct Hd(Option<Rc<Quality>>);

impl Hd {
    pub fn of(cx: &mut App) -> Self {
        Self(ArknightsLibrary::global(cx).read(cx).quality().cloned())
    }

    fn global(&self) -> bool {
        self.0.as_ref().is_none_or(|quality| quality.enabled)
    }

    fn operator(&self, ids: &[String]) -> bool {
        self.global()
            && self.0.as_ref().is_none_or(|quality| !ids.iter().any(|id| quality.disabled_operators.contains(id)))
    }

    /// The operator a bundle belongs to by its name.
    fn owner(key: &str) -> Option<String> {
        let bundle = key.split("::").next()?;
        let start = bundle.find("char_")?;
        let name = &bundle[start..];
        let mut levels = name.splitn(4, ['_', '.', '/']);
        let (_, number, own) = (levels.next()?, levels.next()?, levels.next()?);
        Some(format!("char_{number}_{own}"))
    }

    fn above_part(&self, key: &str) -> bool {
        self.operator(&Self::owner(key).into_iter().collect::<Vec<_>>())
    }

    pub fn part(&self, key: &str) -> bool {
        let bundle = key.split("::").next().unwrap_or_default();
        self.above_part(key)
            && self
                .0
                .as_ref()
                .is_none_or(|quality| !quality.disabled_parts.iter().any(|part| part == key || part == bundle))
    }
}

#[derive(Clone)]
enum Scope {
    Operator(SharedString),
    Part { key: String, character: Option<SharedString> },
}

/// 「角色高清」 or 「部位高清」 with its switch.
#[derive(IntoElement)]
pub struct QualitySwitch(Scope);

impl QualitySwitch {
    pub fn operator(character: SharedString) -> Self {
        Self(Scope::Operator(character))
    }
    pub fn part(key: String, character: Option<SharedString>) -> Self {
        Self(Scope::Part { key, character })
    }
}

impl RenderOnce for QualitySwitch {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let library = ArknightsLibrary::global(cx);
        let hd = Hd::of(cx);
        let (label, on, allowed, character) = match &self.0 {
            Scope::Operator(name) => {
                let shared = library.read(cx).shared().read(cx);
                let ids: Vec<_> =
                    shared.character(name).map(|character| operator_ids(character).collect()).unwrap_or_default();
                (t!("arknights.quality.operator"), hd.operator(&ids), hd.global(), Some(name.to_string()))
            }
            Scope::Part { key, character } => (
                t!("arknights.quality.part"),
                hd.part(key),
                hd.above_part(key),
                character.as_ref().map(ToString::to_string),
            ),
        };
        let hint = if allowed { t!("arknights.quality.hint") } else { t!("arknights.quality.blocked") };
        let scope = self.0;
        div()
            .id("hd switch")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .text_size(text::SMALL)
            .text_color(tokens.fg2)
            .child(label)
            .child(Switch::new("on", on).small().disabled(!allowed).on_change(move |enabled, window, cx| {
                let change = match &scope {
                    Scope::Operator(_) => QualityChange::Operator { enabled: *enabled },
                    Scope::Part { key, .. } => QualityChange::Part { enabled: *enabled, part: key.clone() },
                };
                let done =
                    library.update(cx, |library, cx| library.read_quality(Some((character.clone(), change)), cx));
                window
                    .spawn(cx, async move |cx| {
                        if let Err(error) = done.await {
                            let _ = cx.update(|window, cx| Toast::error(&error).show_in(window, cx));
                        }
                    })
                    .detach();
            }))
            .tooltip(tooltip(hint))
    }
}

#[cfg(test)]
mod tests {
    use super::{Hd, Quality, Rc};

    #[test]
    fn a_choice_further_up_switches_everything_below_off() {
        let part = "skinpack/char_377_gdglow.ab::battle::char_377_gdglow_snow#5";
        let quality = |change: fn(&mut Quality)| {
            let mut quality = Quality::default();
            change(&mut quality);
            Hd(Some(Rc::new(quality)))
        };
        assert!(Hd(None).part(part) && quality(|_| ()).part(part));
        assert!(!quality(|quality| quality.enabled = false).part(part));
        assert!(!quality(|quality| quality.disabled_operators.push("char_377_gdglow".into())).part(part));
        assert!(!quality(|quality| quality.disabled_parts.push("skinpack/char_377_gdglow.ab".into())).part(part));
        assert!(quality(|quality| quality.disabled_parts.push("other.ab".into())).part(part));
        assert_eq!(Hd::owner("arts/dynchars/char_377_gdglow_summer#12.ab"), Some("char_377_gdglow".into()));
        assert_eq!(Hd::owner("avg/imgs/avg_img_1_0.ab::picture::x"), None);
    }
}
