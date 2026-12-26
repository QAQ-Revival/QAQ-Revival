//! How QAQ-Revival looks. See `desktop/DESIGN.md`.
//!
//! Pages `use qaqr_ui::prelude::*;` and build from these parts; they set no colours, radii or
//! text sizes of their own.

pub mod ambient;
pub mod button;
pub mod card;
pub mod chart;
pub mod check;
pub mod choice;
pub mod choice_strip;
pub mod collection;
pub mod color_field;
pub mod dialog;
pub mod feedback;
pub mod field;
pub mod file_drop;
pub mod focus;
pub mod game;
pub mod gpu;
pub mod icon;
pub mod keys;
pub mod label;
pub mod log_view;
pub mod menu;
pub mod motion;
pub mod nav;
pub mod number;
pub mod overlay;
pub mod panes;
pub mod picture;
pub mod rich_text;
pub mod scroll;
pub mod select;
pub mod session;
pub mod settings;
pub mod split;
pub mod strip;
pub mod surface;
#[cfg(test)]
mod testing;
pub mod theme;
pub mod toast;
pub mod updates;
pub mod viewer;
pub mod wallpaper;

pub mod prelude {
    pub use crate::{
        button::{Button, IconButton},
        card::{CharacterCard, CoverCard, ThumbRow},
        chart::{BarChart, LineChart, RankBars, ShareBar},
        check::{CheckList, Checkbox, Chip, RadioList, Stepper, chips},
        choice::{Segmented, Switch},
        choice_strip::ChoiceStrip,
        collection::{ItemDrag, Lift, Moved, Received, Selection, VirtualGrid, VirtualList, VirtualState},
        color_field::ColorField,
        dialog::{Dialog, DialogButton, LayerHandle, ProgressDialog, Question, Sheet, close_layer, confirm, finish},
        feedback::{EmptyState, InlineError, Notice, ProgressBar, ProgressRing, Skeleton, StatusDot},
        field::{InputState, Labeled, SearchField, TextArea, TextField, TextareaState},
        file_drop::{DropPlan, FileDrop},
        game::GameIcon,
        icon::{Lucide, icon},
        keys::{Chord, KeyCapture},
        label::{Badge, Key, Tone},
        log_view::{LogState, LogView},
        menu::{ContextMenu as _, Menu, MenuItem, close_popup, open_menu_at, view_menu},
        motion::animate,
        nav::{Breadcrumb, Tabs},
        number::{NumberField, Slider},
        panes::Panes,
        picture::{Picture, PictureState, Veil},
        rich_text::{MarkdownView, RichTextView},
        scroll::{Insets, ScrollArea, ScrollPage, scrollbar},
        select::{Combobox, FilterMenu, Select, SuggestField, Suggestion},
        session::{self, Route, Session, SessionEvent, SessionExt as _},
        settings::{Disclosure, InfoRow, PageHead, PathRow, PathText, SettingGroup, SettingRow, TitleMenu},
        split::SplitButton,
        strip::ThumbStrip,
        surface::Surface as _,
        theme::{self, ThemeExt as _, Tokens, height, radius, text},
        toast::Toast,
        updates::{self, UpdatesExt as _},
        viewer::{
            Comparison, Cropper, CropperState, FullWindow, Lightbox, LightboxPage, ViewTransform, Viewer, ViewerState,
        },
        wallpaper::Wallpaper,
    };
    pub use gpui_kit::{component::spinner::Spinner, prelude::FluentBuilder as _, *};
    pub use qaqr_core::t;
}

use gpui_kit::{App, AssetSource, Result, SharedString};

/// The complete icon catalogue, plus the program's own pictures.
pub struct Assets;

#[derive(rust_embed::RustEmbed)]
#[folder = "assets"]
struct Own;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some(file) = Own::get(path) {
            return Ok(Some(file.data));
        }
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::AllAssets.list(path)
    }
}

/// Read preferences and start image workers in parallel with Windows graphics setup.
/// Apply the returned initializer on the UI thread after `gpui_kit::init`.
pub fn prepare() -> impl FnOnce(&mut App) + Send {
    let appearance = theme::Appearance::load();
    let pictures = picture::prepare();
    move |cx| {
        theme::apply(appearance, cx);
        pictures(cx);
        viewer::init(cx);
        field::init(cx);
        overlay::init(cx);
        dialog::init(cx);
        session::init(cx);
        updates::init(cx);
    }
}

/// Call after `gpui_kit::init` when there is no separate startup thread.
pub fn init(cx: &mut App) {
    prepare()(cx);
}
