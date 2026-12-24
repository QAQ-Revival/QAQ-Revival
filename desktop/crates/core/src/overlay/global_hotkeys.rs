//! Keys that work while another program is in front.
//!
//! ```ignore
//! let hotkey = global_hotkeys::register("Alt+F", || window::toggle())?;
//! // Released when `hotkey` is dropped.
//! ```

use std::{fmt, str::FromStr};

use anyhow::{Error, Result};

/// A key with modifiers as the configuration writes it: `Alt+F`, `Ctrl + Shift + M`, `Super+F8`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Accelerator {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// The virtual key code.
    pub key: u16,
}

impl FromStr for Accelerator {
    type Err = Error;
    fn from_str(_text: &str) -> Result<Self> {
        todo!()
    }
}

impl fmt::Display for Accelerator {
    fn fmt(&self, _formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!()
    }
}

/// The code of the error when another program holds the key.
pub const TAKEN: &str = "hotkeyTaken";
/// The code of the error when the text names no key.
pub const INVALID: &str = "hotkeyInvalid";

/// A registered key. Dropping it gives the key back.
#[must_use = "the hotkey is released when the registration is dropped"]
pub struct Registration {}

/// Takes a key for the whole system. `action` runs on the hotkey thread and must return quickly.
pub fn register(_accelerator: &str, _action: impl Fn() + Send + Sync + 'static) -> Result<Registration> {
    todo!()
}
