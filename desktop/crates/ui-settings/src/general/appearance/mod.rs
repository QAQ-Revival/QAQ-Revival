//! How the program looks. Every choice shows at once, in the window itself.

mod presets;
mod share;
mod wallpaper;

use qaqr_core::api::{
    desktop::{self, IMAGE_RATIOS, Settings},
    maintenance,
};
use qaqr_ui::{
    prelude::*,
    theme::{Appearance, Mode, PRESETS},
    wallpaper::Wallpaper,
};

use crate::{
    registry::{SettingsPart, groups},
    status::handler,
    work::{Loaded, act, read},
};

pub struct AppearancePage {
    settings: Loaded<Settings>,
    wallpaper: Wallpaper,
    editor: wallpaper::Editor,
}

impl AppearancePage {
    pub const FINDS: &[&str] = &[
        "settings.theme.mode",
        "settings.palette.presets",
        "settings.palette.accent",
        "settings.wallpaper.image",
        "settings.wallpaper.overlay",
        "settings.wallpaper.blur",
        "settings.scale.sidebar",
        "settings.scale.marketCards",
        "settings.cards.coverRatio",
        "settings.compatibility.mode",
        "settings.themeShare.title",
    ];

    pub fn new() -> Self {
        Self { settings: Loaded::Reading, wallpaper: Wallpaper::default(), editor: Default::default() }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.load_wallpaper(cx);
        read(cx, || Ok(desktop::get_config()), |page| &mut page.settings);
    }

    fn choose(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        theme::choose(appearance, cx);
        cx.notify();
    }

    fn change(
        &mut self,
        show: impl FnOnce(&mut Settings),
        save: impl FnOnce() -> qaqr_core::error::Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = self.settings.get_mut() {
            show(settings);
        }
        cx.notify();
        act(cx, save, |page, saved, cx| {
            if saved.is_none() {
                page.read(cx);
            }
        });
    }

    fn set_compatibility(&mut self, level: &u8, _: &mut Window, cx: &mut Context<Self>) {
        let level = *level;
        if let Some(settings) = self.settings.get_mut() {
            settings.compatibility_level = level;
        }
        cx.notify();
        act(
            cx,
            move || desktop::set_compatibility_level(level),
            |page, restart, cx| match restart {
                Some(restart) => {
                    // Fewer effects apply to the colours at once.
                    theme::apply(cx.appearance().clone(), cx);
                    if restart {
                        Toast::new(t!("settings.randomLaunch.managerRestart")).info().show(cx);
                    }
                }
                None => page.read(cx),
            },
        );
    }

    fn colours(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let appearance = cx.appearance().clone();
        let usual = appearance.preset == PRESETS[0].id && appearance.accent.is_none();
        SettingGroup::new(t!("settings.theme.title"))
            .when(!usual, |group| {
                group.action(
                    Button::new("palette-reset", t!("common.actions.restoreDefault")).small().ghost().on_click(
                        cx.listener(|page, _, _, cx| {
                            let mode = cx.appearance().mode;
                            page.choose(Appearance { mode, preset: PRESETS[0].id, accent: None }, cx);
                        }),
                    ),
                )
            })
            .child(
                SettingRow::new("mode", t!("settings.theme.mode")).control(
                    Segmented::new("theme-mode", appearance.mode)
                        .option(Mode::Dark, t!("settings.theme.dark"))
                        .option(Mode::Light, t!("settings.theme.light"))
                        .option(Mode::System, t!("settings.theme.system"))
                        .on_change(cx.listener(|page, mode: &Mode, _, cx| {
                            let appearance = Appearance { mode: *mode, ..cx.appearance().clone() };
                            page.choose(appearance, cx);
                        })),
                ),
            )
            .child(self.presets(tokens, cx))
            .child(self.accent(tokens, cx))
    }

    fn sizes(&self, settings: &Settings, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let zoom = (settings.ui_zoom * 100.).round();
        let cards = settings.mod_market_card_size;
        let slider = |id: &'static str, value: f64| Slider::new(id, value).unit("%").field();
        let ratio = IMAGE_RATIOS.into_iter().fold(
            Segmented::new("cover-ratio", SharedString::from(settings.mod_download_image_ratio.clone())),
            |choice, ratio| choice.option(ratio.into(), ratio),
        );
        SettingGroup::new(t!("settings.scale.title"))
            .when(zoom != 100. || cards != 100, |group| {
                group.action(Button::new("scale-reset", t!("settings.scale.restoreFull")).small().ghost().on_click(
                    cx.listener(|page, _, _, cx| {
                        let show = |settings: &mut Settings| {
                            (settings.ui_zoom, settings.mod_market_card_size) = (1., 100);
                        };
                        page.change(
                            show,
                            || {
                                desktop::set_ui_zoom(1.)?;
                                desktop::set_mod_market_card_size(100).map(|_| ())
                            },
                            cx,
                        );
                    }),
                ))
            })
            .child(SettingRow::new("zoom", t!("settings.scale.sidebar")).control(div().w(px(300.)).child(
                slider("ui-zoom", zoom).range(70., 140.).step(5.).on_commit(cx.listener(
                    |page, percent: &f64, _, cx| {
                        let zoom = *percent / 100.;
                        page.change(
                            |settings| settings.ui_zoom = zoom,
                            move || desktop::set_ui_zoom(zoom).map(|_| ()),
                            cx,
                        );
                    },
                )),
            )))
            .child(SettingRow::new("cards", t!("settings.scale.marketCards")).control(div().w(px(300.)).child(
                slider("market-cards", f64::from(cards)).range(80., 140.).step(1.).on_commit(cx.listener(
                    |page, percent: &f64, _, cx| {
                        let percent = *percent as u32;
                        page.change(
                            |settings| settings.mod_market_card_size = percent,
                            move || desktop::set_mod_market_card_size(percent).map(|_| ()),
                            cx,
                        );
                    },
                )),
            )))
            .child(
                SettingRow::new("ratio", t!("settings.cards.coverRatio"))
                    .description(t!("settings.cards.coverRatioHint"))
                    .control(ratio.on_change(cx.listener(|page, ratio: &SharedString, _, cx| {
                        let (shown, ratio) = (ratio.to_string(), ratio.to_string());
                        page.change(
                            |settings| settings.mod_download_image_ratio = shown,
                            move || desktop::set_mod_download_image_ratio(&ratio),
                            cx,
                        );
                    }))),
            )
    }

    fn compatibility(&self, level: u8, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        SettingGroup::new(t!("settings.compatibility.title")).child(
            SettingRow::new("compatibility", t!("settings.compatibility.mode"))
                .description(t!("settings.compatibility.description"))
                .control(
                    Segmented::new("compatibility-level", level)
                        .option(0, t!("common.actions.close"))
                        .option(1, t!("settings.compatibility.light"))
                        .hint(t!("settings.compatibility.lightHint"))
                        .option(2, t!("settings.compatibility.medium"))
                        .hint(t!("settings.compatibility.mediumHint"))
                        .option(3, t!("settings.compatibility.minimal"))
                        .hint(t!("settings.compatibility.minimalHint"))
                        .on_change(cx.listener(Self::set_compatibility)),
                ),
        )
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        let text = share::export(cx.appearance(), &self.wallpaper);
        act(
            cx,
            move || maintenance::appearance_export(&text),
            |_, path, cx| {
                if let Some(Some(_)) = path {
                    Toast::new(t!("settings.themeShare.exported")).success().show(cx);
                }
            },
        );
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        act(cx, maintenance::appearance_import, |page, text, cx| {
            let Some(Some(text)) = text else { return };
            match share::parse(&text, cx.appearance(), &page.wallpaper) {
                Err(reason) => Toast::new(reason).danger().show(cx),
                Ok(shared) => {
                    page.wallpaper = shared.wallpaper;
                    page.wallpaper.store(cx);
                    page.choose(shared.appearance, cx);
                    let toast = match shared.ignored.is_empty() {
                        true => Toast::new(t!("settings.themeShare.imported")).success(),
                        false => {
                            let fields = shared.ignored.join(", ");
                            Toast::new(t!("settings.themeShare.importedIgnored", fields = fields)).warning()
                        }
                    };
                    toast.show(cx);
                }
            }
        });
    }

    fn sharing(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        SettingGroup::new(t!("settings.themeShare.title")).child(
            SettingRow::new("share", t!("settings.themeShare.file"))
                .description(t!("settings.themeShare.description"))
                .control(
                    Button::new("export-appearance", t!("common.actions.export"))
                        .on_click(cx.listener(|page, _, _, cx| page.export(cx))),
                )
                .control(
                    Button::new("import-appearance", t!("common.actions.import"))
                        .on_click(cx.listener(|page, _, _, cx| page.import(cx))),
                ),
        )
    }
}

impl SettingsPart for AppearancePage {
    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        if shown {
            self.read(cx);
        }
    }
}

impl Render for AppearancePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let level = self.settings.get().map_or(0, |settings| settings.compatibility_level);
        let page = groups().child(self.colours(&tokens, cx)).child(self.wallpaper(&tokens, level >= 3, cx));
        match self.settings.get() {
            Some(settings) => page.child(self.sizes(settings, cx)).child(self.compatibility(level, cx)),
            None => page.child(self.settings.placeholder(handler(cx, |page, _, cx| page.read(cx)))),
        }
        .child(self.sharing(cx))
    }
}
