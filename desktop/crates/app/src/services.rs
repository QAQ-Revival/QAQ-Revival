//! What runs beside the window from the start of the program to its end.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::atomic::{AtomicBool, Ordering},
};

use qaqr_core::{
    api::{sites, wuwa},
    characters,
    desktop::lifecycle,
    error::Result,
    games::{self, arknights, genshin},
    market, overlay,
    runtime::software_updates,
    task,
};

/// One service that fails must not keep the others from starting or stopping.
fn step(name: &str, work: impl FnOnce() -> Result<()>) {
    match catch_unwind(AssertUnwindSafe(work)) {
        Ok(Ok(())) => {}
        Ok(Err(error)) => log::error!("{name}: {error:#}"),
        Err(_) => log::error!("{name}: panicked"),
    }
}

/// What the window needs to know at once. It reads the configuration and little more.
pub fn prepare() {
    step("games", games::settings::initialize);
    step("Endfield", games::endfield::service::initialize);
    // Before anything reads a library. Every loader is known by now.
    step("libraries", || {
        characters::libraries::initialize();
        Ok(())
    });
    // After the libraries: older Mods are moved into one that has to be sorted first.
    step("Pak games", || {
        games::pak::initialize();
        Ok(())
    });
    // The list of downloads is asked for as soon as there is a window.
    step("downloads", || {
        market::initialize();
        Ok(())
    });
}

/// The hotkey of the in-game window and what belongs to it.
pub fn start_overlay() {
    step("in-game window", || {
        overlay::start();
        Ok(())
    });
}

/// Everything else. The window is there already.
pub fn start() {
    task::detach("services", || {
        let done = |work: fn()| {
            move || {
                work();
                Ok(())
            }
        };
        step("path report", done(lifecycle::started));
        step("Arknights", done(open_arknights));
        step("Steam", done(games::steam::bridge::initialize));
        step("Genshin Impact", done(genshin::anticrash::recover_orphan));
        step("software updates", done(software_updates::start));
        step("favourite authors", done(sites::start_daily_checks));
    });
}

fn open_arknights() {
    if games::settings::active_game_id() == games::definitions::ARKNIGHTS {
        // Start the preview process while the operator list is being prepared. A first
        // selection can then use it without paying for interpreter startup on the same click.
        task::detach("arknights-preview-warm", arknights::preview::warm);
        arknights::service::initialize();
        arknights::thumbnails::sweep();
    }
}

/// Another game is current.
pub fn game_switched() {
    task::detach("game", || {
        step("Arknights", || {
            open_arknights();
            Ok(())
        });
    });
}

/// Ends what must not outlive the program. Only the first call does something: the end of the session and that of the
/// program may both come.
pub fn stop(with_overlay: bool) {
    static STOPPED: AtomicBool = AtomicBool::new(false);
    if STOPPED.swap(true, Ordering::SeqCst) {
        return;
    }
    let done = |work: fn()| {
        move || {
            work();
            Ok(())
        }
    };
    if with_overlay {
        step("in-game window", done(overlay::stop));
    }
    step("wish history", done(wuwa::wuwa_gacha_close));
    step("downloads", done(market::shutdown));
    step("Arknights", done(arknights::service::shutdown));
    // What an interrupted session left behind is recovered at the next start as well.
    step("Genshin Impact", || {
        genshin::anticrash::cleanup(false, true);
        Ok(())
    });
    step("software updates", done(software_updates::on_quit));
    lifecycle::finish();
}
