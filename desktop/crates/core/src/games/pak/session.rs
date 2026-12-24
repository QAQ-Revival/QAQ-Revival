//! Follows one run of a game to know when its files can be taken out again.
//!
//! The game counts as over once it has been gone for [`SETTLE`]: it restarts itself after an update or a relogin.
//! Until it was seen, an open launcher keeps the run alive, since the player may still be about to press Start. The
//! Mod loader does so all along, as it would load the Mods into the next start as well.

use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

pub const INTERVAL: Duration = Duration::from_secs(3);
const SETTLE: Duration = Duration::from_secs(30);
const GRACE: Duration = Duration::from_secs(120);

/// The programs that belong to a run, in lower case.
#[derive(Clone, Debug, Default)]
pub struct Programs {
    pub game: String,
    pub launchers: Vec<String>,
    pub loader: String,
}

impl Programs {
    pub fn new(game: &str, launchers: &[&str], loader: &str) -> Self {
        Self {
            game: game.to_lowercase(),
            launchers: launchers.iter().map(|name| name.to_lowercase()).collect(),
            loader: loader.to_lowercase(),
        }
    }

    pub fn all(&self) -> Vec<&str> {
        let launchers = self.launchers.iter().map(String::as_str);
        [self.game.as_str(), self.loader.as_str()].into_iter().chain(launchers).collect()
    }
}

/// One run as seen so far.
#[derive(Clone, Debug)]
pub struct Run {
    seen: bool,
    running: bool,
    started: Instant,
    last: Instant,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The game started or ended since the last look.
    pub changed: bool,
    /// The run ended and the files can go.
    pub over: bool,
}

impl Run {
    /// `seen` for a game that already runs.
    pub fn new(seen: bool, now: Instant) -> Self {
        Self { seen, running: seen, started: now, last: now }
    }

    /// Takes in which programs run. A listing that failed (`None`) says nothing about the game, so nothing is taken
    /// out on it.
    pub fn look(&mut self, names: Option<&HashSet<String>>, programs: &Programs, now: Instant) -> Look {
        let Some(names) = names else {
            self.last = now;
            return Look::default();
        };
        let running = names.contains(&programs.game);
        self.seen |= running;
        let waiting = !self.seen && programs.launchers.iter().any(|name| names.contains(name));
        if running || waiting || names.contains(&programs.loader) {
            self.last = now;
        }
        let changed = running != self.running;
        self.running = running;
        let over = now - self.last >= SETTLE && (self.seen || now - self.started >= GRACE);
        Look { changed, over }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_ends_once_the_game_is_gone_not_while_it_restarts_or_its_launcher_is_open() {
        let programs = Programs::new("Game.exe", &["Launcher.exe"], "Loader.exe");
        let mut now = Instant::now();
        let mut run = Run::new(false, now);
        let mut step = |seconds, names: Option<&[&str]>| {
            now += Duration::from_secs(seconds);
            let names = names.map(|names| names.iter().map(|name| name.to_string()).collect());
            run.look(names.as_ref(), &programs, now)
        };
        assert!(!step(300, Some(&["launcher.exe"])).over);
        assert!(!step(3, Some(&[])).over);
        assert_eq!(step(3, Some(&["game.exe"])), Look { changed: true, over: false });
        for (seconds, names) in
            [(20, Some(&[][..])), (5, Some(&["game.exe"][..])), (20, Some(&[])), (600, None), (20, Some(&[]))]
        {
            assert!(!step(seconds, names).over);
        }
        assert!(step(15, Some(&[])).over);
    }

    #[test]
    fn a_game_that_never_starts_is_given_up_after_a_while() {
        let programs = Programs::new("Game.exe", &["Launcher.exe"], "Loader.exe");
        let start = Instant::now();
        let mut run = Run::new(false, start);
        let nothing = HashSet::new();
        assert!(!run.look(Some(&nothing), &programs, start + Duration::from_secs(60)).over);
        assert!(run.look(Some(&nothing), &programs, start + Duration::from_secs(120)).over);
        let loader = HashSet::from(["loader.exe".to_string()]);
        assert!(!run.look(Some(&loader), &programs, start + Duration::from_secs(500)).over);
    }
}
