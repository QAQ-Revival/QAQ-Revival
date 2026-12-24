//! Importing Mods: choosing files, looking into them, filing what they hold, installing it.
//!
//! One import runs at a time. It is a sheet; while it works it can be put aside.
//!
//! ```ignore
//! imports::start(paths, ImportTarget { character: Some("佩丽卡".into()), ..Default::default() }, window, cx);
//! ```

mod flow;

use gpui_kit::SharedString;

pub use flow::{FlowEvent, ImportFlow, Phase, Section};

/// What is known about an import before it begins.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportTarget {
    /// Every Mod goes to this character. The user can still change it.
    pub character: Option<SharedString>,
    /// The character to start from instead of guessing by name. Each Mod can go elsewhere.
    pub suggested: Option<SharedString>,
    /// The outfit of `character`. Without one the Mod's name decides.
    pub section: Option<SharedString>,
    /// The loader to install to; the one that fits when missing.
    pub loader: Option<SharedString>,
    /// The Mod's name when only one is found.
    pub name: Option<SharedString>,
}
