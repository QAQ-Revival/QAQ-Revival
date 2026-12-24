//! Pictures pasted or dropped onto a Mod.

use crate::prelude::*;

/// A picture as it is stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedImage {
    pub bytes: Vec<u8>,
    /// `png`, `webp` and so on.
    pub extension: &'static str,
}

/// The picture on the clipboard, an animated one in its own format. `None` when there is none.
pub fn from_clipboard() -> Result<Option<Vec<u8>>> {
    todo!()
}

/// Checks a picture and turns stills into WebP. Animations and WebP keep their bytes.
pub fn encode(_bytes: &[u8]) -> Result<EncodedImage> {
    todo!()
}
