//! A repair program the user picks once per game and opens from the manager.

use crate::prelude::*;

/// What the starting of a repair program needs from its surroundings.
pub trait FixerHost: Send + Sync {
    fn saved_path(&self, game_id: &str) -> Option<PathBuf>;
    fn save_path(&self, game_id: &str, program: &Path) -> Result<()>;
    /// A program installed through the manager.
    fn installed(&self, game_id: &str) -> Option<PathBuf>;
    fn choose(&self, game_id: &str) -> Option<PathBuf>;
    fn launch(&self, program: &Path, folder: &Path) -> Result<()>;
}

/// The program that was chosen or started, or nothing when the user closed the picker.
pub type FixerAnswer = Result<Option<PathBuf>>;

pub struct IndependentFixer<H> {
    #[expect(dead_code, reason = "used once the bodies are written")]
    host: H,
}

impl<H: FixerHost> IndependentFixer<H> {
    pub const fn new(host: H) -> Self {
        Self { host }
    }

    /// The program for a game. A chosen program that is gone is not replaced by another one.
    pub fn resolve(&self, _game_id: &str) -> Option<PathBuf> {
        todo!()
    }

    /// Starts the program in its own folder, asking for it first when there is none. Clicks
    /// during that time share one question and one start.
    pub fn open(&self, _game_id: &str) -> FixerAnswer {
        todo!()
    }

    /// Lets the user pick another program without starting it.
    pub fn select(&self, _game_id: &str) -> FixerAnswer {
        todo!()
    }
}
