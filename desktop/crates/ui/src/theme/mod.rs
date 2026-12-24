//! Colours, sizes and shapes. Every visible value in the program comes from [`Tokens`].

mod color;
mod presets;

use gpui_kit::{
    App, Background, BoxShadow, Global, Hsla, Pixels, SharedString, Window, WindowAppearance, black, linear_color_stop,
    linear_gradient, px, white,
};
use qaqr_core::{config, prefs};

pub use color::{contrast, from_hex, mix, parse_hex, to_hex};
pub use presets::{PRESETS, Preset};

/// Text has to reach this WCAG ratio.
const MIN_TEXT_CONTRAST: f32 = 4.5;

/// One mode of a preset, as `0xrrggbb`.
pub struct Palette {
    pub bg: u32,
    pub raised: u32,
    pub surface: u32,
    pub surface2: u32,
    pub surface3: u32,
    pub sunken: u32,
    pub fg: u32,
    pub fg2: u32,
    pub fg3: u32,
    pub line: u32,
    pub accent: u32,
    pub success: u32,
    pub warning: u32,
    pub danger: u32,
    pub info: u32,
    pub line_alpha: [f32; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Dark,
    Light,
    System,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Dark, Mode::Light, Mode::System];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Dark => "dark",
            Mode::Light => "light",
            Mode::System => "system",
        }
    }
}

/// What the user chose. Stored under the keys the previous manager used.
#[derive(Clone, Debug, PartialEq)]
pub struct Appearance {
    pub mode: Mode,
    pub preset: &'static str,
    /// A colour that replaces the preset's accent.
    pub accent: Option<Hsla>,
}

const MODE_KEY: &str = "qaqr.theme";
const PRESET_KEY: &str = "qaqr.theme.preset";
const ACCENT_KEY: &str = "qaqr.theme.accent";

impl Appearance {
    pub fn load() -> Self {
        let mode = prefs::get(MODE_KEY).and_then(|name| Mode::ALL.into_iter().find(|mode| mode.name() == name));
        let preset = prefs::get(PRESET_KEY)
            .and_then(|id| PRESETS.iter().find(|preset| preset.id == id))
            .unwrap_or(&PRESETS[0]);
        Self {
            mode: mode.unwrap_or_default(),
            preset: preset.id,
            accent: prefs::get(ACCENT_KEY).and_then(|text| parse_hex(&text)),
        }
    }

    pub fn save(&self) {
        prefs::set(MODE_KEY, self.mode.name());
        prefs::set(PRESET_KEY, self.preset);
        match self.accent {
            Some(accent) => prefs::set(ACCENT_KEY, to_hex(accent)),
            None => prefs::remove(ACCENT_KEY),
        }
    }

    fn preset(&self) -> &'static Preset {
        PRESETS.iter().find(|preset| preset.id == self.preset).unwrap_or(&PRESETS[0])
    }
}

/// The resolved look. Read it with [`ThemeExt::tokens`].
#[derive(Clone, Debug)]
pub struct Tokens {
    pub dark: bool,

    /// The window behind everything.
    pub bg: Hsla,
    /// Opaque surfaces, from the lowest to the most raised.
    pub sunken: Hsla,
    pub raised: Hsla,
    pub surface: Hsla,
    pub surface2: Hsla,
    pub surface3: Hsla,

    /// The panels pages are made of: translucent, over the ambient background.
    pub island: Hsla,
    /// Bars that content scrolls beneath. Blurred.
    pub bar: Hsla,
    /// Menus, dialogs and messages. Blurred.
    pub glass: Hsla,
    /// What dims the window behind a dialog.
    pub scrim: Hsla,

    /// Fills of quiet controls and of rows.
    pub control: Hsla,
    pub control_hover: Hsla,
    pub control_press: Hsla,
    pub hover: Hsla,
    pub field: Hsla,

    pub line: Hsla,
    pub line_strong: Hsla,
    /// The light edge at the top of a raised surface.
    pub highlight: Hsla,

    pub fg: Hsla,
    pub fg2: Hsla,
    pub fg3: Hsla,

    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_press: Hsla,
    /// Text on the accent.
    pub accent_fg: Hsla,
    /// The accent as text on a surface.
    pub accent_text: Hsla,
    pub accent_soft: Hsla,
    pub accent_soft2: Hsla,

    pub success: Hsla,
    pub success_soft: Hsla,
    pub warning: Hsla,
    pub warning_soft: Hsla,
    pub danger: Hsla,
    pub danger_fg: Hsla,
    pub danger_soft: Hsla,
    pub info: Hsla,
    pub info_soft: Hsla,

    /// False when the user asked for fewer effects: surfaces become opaque and nothing blurs.
    pub effects: bool,
}

pub const FONT: &str = "Segoe UI Variable Text";
pub const FONT_DISPLAY: &str = "Segoe UI Variable Display";
pub const FONT_CJK: &str = "Microsoft YaHei UI";
pub const FONT_MONO: &str = "Cascadia Mono";

/// The smallest main window, in logical pixels: the rail, a list, three whole cards, the details and the margins.
pub const MIN_WINDOW: (f32, f32) = (1280., 760.);

/// Corner radii.
pub mod radius {
    use gpui_kit::{Pixels, px};
    pub const CHIP: Pixels = px(6.);
    pub const CONTROL: Pixels = px(9.);
    pub const CARD: Pixels = px(12.);
    pub const ISLAND: Pixels = px(16.);
    pub const DIALOG: Pixels = px(20.);
}

/// Control heights.
pub mod height {
    use gpui_kit::{Pixels, px};
    pub const SMALL: Pixels = px(28.);
    pub const CONTROL: Pixels = px(34.);
    pub const LARGE: Pixels = px(40.);
}

/// Text sizes.
pub mod text {
    use gpui_kit::{Pixels, px};
    pub const TINY: Pixels = px(11.);
    pub const SMALL: Pixels = px(12.);
    pub const BODY: Pixels = px(13.);
    pub const LARGE: Pixels = px(15.);
    pub const TITLE: Pixels = px(20.);
    pub const DISPLAY: Pixels = px(28.);
}

impl Tokens {
    fn resolve(appearance: &Appearance, dark: bool, effects: bool) -> Self {
        let preset = appearance.preset();
        let palette = if dark { &preset.dark } else { &preset.light };
        let hex = from_hex;
        let line = hex(palette.line);
        let accent = appearance.accent.unwrap_or(hex(palette.accent));
        let surface = hex(palette.surface);
        let raised = hex(palette.raised);
        let fg = hex(palette.fg);
        let translucent = |color: Hsla, alpha: f32| if effects { color.opacity(alpha) } else { color };
        let soft = |color: Hsla| color.opacity(if dark { 0.14 } else { 0.11 });
        // On a light surface a bright accent is darkened until it can be read, on a dark one lightened.
        let toward = if dark { white() } else { black() };
        let mut accent_text = accent;
        for step in 1..=16 {
            if contrast(accent_text, surface) >= MIN_TEXT_CONTRAST + 0.6 {
                break;
            }
            accent_text = mix(accent, toward, step as f32 * 0.05);
        }
        let on = |fill: Hsla| {
            let ink = mix(fill, black(), 0.84);
            if contrast(white(), fill) >= contrast(ink, fill) { white() } else { ink }
        };
        let danger = hex(palette.danger);
        Self {
            dark,
            bg: hex(palette.bg),
            sunken: hex(palette.sunken),
            raised,
            surface,
            surface2: hex(palette.surface2),
            surface3: hex(palette.surface3),
            island: translucent(raised, if dark { 0.72 } else { 0.78 }),
            bar: translucent(raised, if dark { 0.62 } else { 0.7 }),
            // A shadow lies beneath its element too, so light glass has to cover more of it.
            glass: translucent(surface, if dark { 0.7 } else { 0.88 }),
            scrim: if dark { black().opacity(0.46) } else { fg.opacity(0.26) },
            control: line.opacity(if dark { 0.07 } else { 0.055 }),
            control_hover: line.opacity(if dark { 0.115 } else { 0.09 }),
            control_press: line.opacity(if dark { 0.16 } else { 0.13 }),
            hover: line.opacity(if dark { 0.05 } else { 0.04 }),
            field: if dark { black().opacity(0.26) } else { white().opacity(0.8) },
            line: line.opacity(palette.line_alpha[0]),
            line_strong: line.opacity(palette.line_alpha[1]),
            highlight: white().opacity(if dark { 0.09 } else { 0.9 }),
            fg,
            fg2: hex(palette.fg2),
            fg3: hex(palette.fg3),
            accent,
            accent_hover: mix(accent, white(), 0.14),
            accent_press: mix(accent, black(), 0.1),
            accent_fg: on(accent),
            accent_text,
            accent_soft: accent.opacity(if dark { 0.15 } else { 0.1 }),
            accent_soft2: accent.opacity(if dark { 0.24 } else { 0.17 }),
            success: hex(palette.success),
            success_soft: soft(hex(palette.success)),
            warning: hex(palette.warning),
            warning_soft: soft(hex(palette.warning)),
            danger,
            danger_fg: on(danger),
            danger_soft: soft(danger),
            info: hex(palette.info),
            info_soft: soft(hex(palette.info)),
            effects,
        }
    }

    /// The fill of the page's main action.
    pub fn accent_fill(&self) -> Background {
        linear_gradient(
            180.,
            linear_color_stop(mix(self.accent, white(), 0.1), 0.),
            linear_color_stop(mix(self.accent, black(), 0.06), 1.),
        )
    }

    /// Behind a picture that is missing or still loading.
    pub fn placeholder(&self) -> Background {
        linear_gradient(
            160.,
            linear_color_stop(self.surface3.opacity(0.7), 0.),
            linear_color_stop(self.surface.opacity(0.5), 1.),
        )
    }

    /// Keeps white text on the lower part of a picture readable.
    pub fn image_scrim(&self) -> Background {
        linear_gradient(180., linear_color_stop(black().opacity(0.), 0.), linear_color_stop(black().opacity(0.88), 1.))
    }

    pub fn shadow_card(&self) -> Vec<BoxShadow> {
        let alpha = if self.dark { 0.34 } else { 0.1 };
        vec![shadow(0., 1., 2., alpha * 0.8), shadow(0., 6., 18., alpha)]
    }

    pub fn shadow_popover(&self) -> Vec<BoxShadow> {
        let alpha = if self.dark { 0.42 } else { 0.16 };
        vec![shadow(0., 2., 6., alpha * 0.6), shadow(0., 16., 40., alpha)]
    }

    pub fn shadow_dialog(&self) -> Vec<BoxShadow> {
        let alpha = if self.dark { 0.55 } else { 0.24 };
        vec![shadow(0., 4., 12., alpha * 0.5), shadow(0., 32., 80., alpha)]
    }

    /// A soft light of the accent around the main action.
    pub fn glow(&self) -> Vec<BoxShadow> {
        let strength = if !self.effects {
            0.
        } else if self.dark {
            0.34
        } else {
            0.26
        };
        vec![BoxShadow::new(px(0.), px(4.), self.accent.opacity(strength)).blur_radius(px(18.))]
    }

    /// The blur behind menus and dialogs, none when effects are off.
    pub fn glass_blur(&self) -> Pixels {
        if self.effects { px(32.) } else { px(0.) }
    }

    pub fn bar_blur(&self) -> Pixels {
        if self.effects { px(20.) } else { px(0.) }
    }
}

fn shadow(x: f32, y: f32, blur: f32, alpha: f32) -> BoxShadow {
    BoxShadow::new(px(x), px(y), black().opacity(alpha)).blur_radius(px(blur))
}

struct Look {
    appearance: Appearance,
    tokens: Tokens,
}

impl Global for Look {}

pub trait ThemeExt {
    fn tokens(&self) -> &Tokens;
    fn appearance(&self) -> &Appearance;
}

impl ThemeExt for App {
    fn tokens(&self) -> &Tokens {
        &self.global::<Look>().tokens
    }
    fn appearance(&self) -> &Appearance {
        &self.global::<Look>().appearance
    }
}

fn system_is_dark(cx: &App) -> bool {
    matches!(cx.window_appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark)
}

/// Loads the stored appearance and hands the colours to the component library.
pub fn init(cx: &mut App) {
    apply(Appearance::load(), cx);
}

/// Shows a look without storing it, for a preview while the user is choosing.
pub fn apply(appearance: Appearance, cx: &mut App) {
    let dark = match appearance.mode {
        Mode::Dark => true,
        Mode::Light => false,
        Mode::System => system_is_dark(cx),
    };
    let tokens = Tokens::resolve(&appearance, dark, config::compatibility_level() == 0);
    sync_components(&tokens, cx);
    cx.set_global(Look { appearance, tokens });
    cx.refresh_windows();
}

/// Applies and stores a look.
pub fn choose(appearance: Appearance, cx: &mut App) {
    appearance.save();
    apply(appearance, cx);
}

/// Follows the system when the user chose to. Call it from the window's appearance observer.
pub fn system_changed(_: &mut Window, cx: &mut App) {
    if cx.appearance().mode == Mode::System {
        apply(cx.appearance().clone(), cx);
    }
}

fn sync_components(tokens: &Tokens, cx: &mut App) {
    use gpui_kit::component::{Theme, ThemeMode};
    let mode = if tokens.dark { ThemeMode::Dark } else { ThemeMode::Light };
    Theme::change(mode, None, cx);
    let tokens = tokens.clone();
    Theme::update(cx, |theme| {
        theme.font_family = SharedString::from(FONT);
        theme.mono_font_family = SharedString::from(FONT_MONO);
        theme.font_size = text::BODY;
        theme.radius = radius::CONTROL;
        theme.radius_lg = radius::CARD;
        theme.shadow = false;
        let colors = &mut theme.colors;
        colors.background = tokens.bg.into();
        colors.foreground = tokens.fg.into();
        colors.border = tokens.line_strong.into();
        colors.input = tokens.line_strong.into();
        colors.caret = tokens.accent.into();
        colors.selection = tokens.accent.opacity(0.34).into();
        colors.ring = tokens.accent.opacity(0.6).into();
        colors.muted = tokens.control.into();
        colors.muted_foreground = tokens.fg3.into();
        colors.accent = tokens.control_hover.into();
        colors.accent_foreground = tokens.fg.into();
        colors.primary = tokens.accent.into();
        colors.primary_hover = tokens.accent_hover.into();
        colors.primary_active = tokens.accent_press.into();
        colors.primary_foreground = tokens.accent_fg.into();
        colors.secondary = tokens.control.into();
        colors.secondary_hover = tokens.control_hover.into();
        colors.secondary_active = tokens.control_press.into();
        colors.secondary_foreground = tokens.fg.into();
        colors.popover = tokens.surface.into();
        colors.popover_foreground = tokens.fg.into();
        colors.list_hover = tokens.hover.into();
        colors.list_active = tokens.accent_soft.into();
        colors.link = tokens.accent_text.into();
        colors.link_hover = tokens.accent_hover.into();
        colors.link_active = tokens.accent_press.into();
        colors.danger = tokens.danger.into();
        colors.danger_foreground = tokens.danger_fg.into();
        colors.warning = tokens.warning.into();
        colors.success = tokens.success.into();
        colors.info = tokens.info.into();
        colors.scrollbar = gpui_kit::transparent_black().into();
        colors.scrollbar_thumb = tokens.control_press.into();
        colors.scrollbar_thumb_hover = tokens.fg3.opacity(0.5).into();
        colors.slider_bar = tokens.accent.into();
        colors.slider_thumb = white().into();
        colors.switch = tokens.control_press.into();
        colors.progress_bar = tokens.accent.into();
        colors.skeleton = tokens.control.into();
        colors.overlay = tokens.scrim.into();
        colors.window_border = tokens.line.into();
        colors.table_head = tokens.control.into();
        colors.table_head_foreground = tokens.fg2.into();
    });
}
