//! What the settings page does with the tuning presets.

use std::sync::{Mutex, TryLockError};

use super::{
    CLIENT, GAME_ID, LAUNCHER, game_root,
    tuning::{Preset, Tuner, Tuning},
};
use crate::{
    dialogs::{self, FileFilter, PickOptions},
    games::{running_programs::running_programs, settings},
    prelude::*,
};

macro_rules! text {
    ($name:literal) => {
        t!(concat!("backend.games.wuwaServices.", $name))
    };
}

fn tuner() -> Result<Tuner> {
    let game = settings::settings_game(Some(GAME_ID))?;
    Ok(Tuner {
        game_root: game_root(&PathBuf::from(game.text("gamePath"))),
        backup_dir: paths::profile_dir().join("game-settings-backups").join(GAME_ID),
    })
}

fn assert_stopped() -> Result<()> {
    ensure!(running_programs(&[LAUNCHER, CLIENT])?.is_empty(), text!("closeBeforeTuning"));
    Ok(())
}

/// Runs one change at a time; another one is refused meanwhile.
fn change(action: impl FnOnce(Tuner) -> Result<Tuning>) -> Result<Tuning> {
    static CHANGING: Mutex<()> = Mutex::new(());
    let _changing = match CHANGING.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(guard)) => guard.into_inner(),
        Err(TryLockError::WouldBlock) => bail!(t!("backend.wuwaTuning.operationInProgress")),
    };
    action(tuner()?)
}

pub fn tuning() -> Result<Tuning> {
    tuner()?.get()
}

pub fn apply_tuning(preset: Preset, revision: &str) -> Result<Tuning> {
    change(|tuner| tuner.apply(preset, None, revision, assert_stopped))
}

pub fn restore_tuning(revision: &str) -> Result<Tuning> {
    change(|tuner| tuner.restore(revision, assert_stopped))
}

pub fn import_device_profile(revision: &str) -> Result<Option<Tuning>> {
    let picked = dialogs::pick_file(&PickOptions {
        title: text!("chooseDeviceProfile"),
        default_path: None,
        filters: vec![FileFilter { name: text!("deviceProfileFilter"), extensions: vec!["ini".into()] }],
    });
    let Some(file) = picked else { return Ok(None) };
    change(|tuner| tuner.apply(Preset::DeviceProfile, Some(&file), revision, assert_stopped)).map(Some)
}
