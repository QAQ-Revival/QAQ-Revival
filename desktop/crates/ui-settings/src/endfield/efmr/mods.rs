//! How EFMR draws Mods.

use qaqr_core::api::endfield::{NativeOptions, OptionField, TEXTURE_SIZES};
use qaqr_ui::prelude::*;

use super::{
    state::{Efmr, unavailable},
    switch_row,
};
use crate::registry::{Head, SettingsPart, groups};

const MODEL: [OptionField; 4] = [OptionField::Menu, OptionField::Proportions, OptionField::Lod0, OptionField::NoFade];
const MATERIAL: [OptionField; 3] = [OptionField::Glow, OptionField::Rain, OptionField::Translucency];

fn text(key: &str) -> String {
    t!(format!("settings.efmr.options.{key}"))
}

pub struct ModsPage {
    efmr: Entity<Efmr>,
}

impl ModsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { efmr: Efmr::of(window, cx) }
    }

    fn texture_size(&self, options: &NativeOptions, cx: &mut Context<Self>) -> Option<SettingRow> {
        let field = OptionField::TextureMaxSize;
        let value = options.get(field)?.to_owned();
        let choices = TEXTURE_SIZES.into_iter().fold(Segmented::new(field.name(), value), |choices, size| {
            choices.option(size.to_owned(), if size == "off" { text("unlimited") } else { size.to_owned() })
        });
        Some(SettingRow::new(field.name(), text(field.name())).description(text("hints.texture_max_size")).control(
            choices.on_change(cx.listener(move |page, size: &String, _, cx| {
                page.efmr.update(cx, |efmr, cx| efmr.set_option(field, size.clone(), cx));
            })),
        ))
    }
}

/// Whether the installed runtime has anything for this page.
fn supported(options: Option<&NativeOptions>) -> bool {
    let any = |options: &NativeOptions| {
        MODEL.iter().chain(&MATERIAL).chain(&[OptionField::TextureMaxSize]).any(|field| options.has(*field))
    };
    options.is_some_and(|options| options.read_only || any(options))
}

impl SettingsPart for ModsPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        Efmr::head(&self.efmr, head.description(t!("settings.efmr.pages.modsSummary")), cx)
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.efmr.update(cx, |efmr, cx| efmr.show(shown, cx));
    }
}

impl Render for ModsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(instead) = unavailable(&self.efmr, |status| supported(status.options.as_ref()), cx) {
            return groups().child(instead);
        }
        let options = self.efmr.read(cx).read(cx).and_then(|status| status.options.clone()).unwrap_or_default();
        if options.read_only {
            return groups().child(Notice::new(Tone::Warning, t!("backend.efmr.optionsProtected")));
        }
        let rows = |fields: &[OptionField]| {
            let known = fields.iter().filter(|field| options.has(**field));
            known.map(|field| switch_row(&self.efmr, *field, &options, cx)).collect::<Vec<_>>()
        };
        let (model, material) = (rows(&MODEL), rows(&MATERIAL));
        let size = self.texture_size(&options, cx);
        groups()
            .when(!model.is_empty(), |page| page.child(SettingGroup::new(text("groups.model")).children(model)))
            .when(!material.is_empty() || size.is_some(), |page| {
                page.child(SettingGroup::new(text("groups.material")).children(material).children(size))
            })
    }
}
