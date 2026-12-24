//! A repair program the user picks once per game and opens from the manager.

use std::{
    collections::HashMap,
    sync::{Arc, Condvar, Mutex, PoisonError},
};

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

/// A question or start others wait for as well.
#[derive(Default)]
struct Pending {
    answer: Mutex<Option<std::result::Result<Option<PathBuf>, String>>>,
    done: Condvar,
}

pub struct IndependentFixer<H> {
    host: H,
    pending: Mutex<Option<HashMap<String, Arc<Pending>>>>,
}

fn is_program(file: &Path) -> bool {
    file.is_absolute() && file.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("exe")) && file.is_file()
}

impl<H: FixerHost> IndependentFixer<H> {
    pub const fn new(host: H) -> Self {
        Self { host, pending: Mutex::new(None) }
    }

    /// The program for a game. A chosen program that is gone is not replaced by another one.
    pub fn resolve(&self, game_id: &str) -> Option<PathBuf> {
        self.host.saved_path(game_id).or_else(|| self.host.installed(game_id)).filter(|file| is_program(file))
    }

    /// Starts the program in its own folder, asking for it first when there is none. Clicks
    /// during that time share one question and one start.
    pub fn open(&self, game_id: &str) -> FixerAnswer {
        self.shared(game_id, || {
            let known = self.resolve(game_id);
            let Some(program) = known.map_or_else(|| self.choose(game_id), |program| Ok(Some(program)))? else {
                return Ok(None);
            };
            // The program stays beside its own files. Opening it changes no Mod.
            self.host.launch(&program, program.parent().unwrap_or(Path::new("")))?;
            Ok(Some(program))
        })
    }

    /// Lets the user pick another program without starting it.
    pub fn select(&self, game_id: &str) -> FixerAnswer {
        self.shared(game_id, || self.choose(game_id))
    }

    fn choose(&self, game_id: &str) -> FixerAnswer {
        let Some(program) = self.host.choose(game_id) else { return Ok(None) };
        ensure!(is_program(&program), t!("backend.independentFixer.validExecutableRequired"));
        self.host.save_path(game_id, &program)?;
        Ok(Some(program))
    }

    fn shared(&self, game_id: &str, work: impl FnOnce() -> FixerAnswer) -> FixerAnswer {
        let lock = || self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        let (pending, first) = {
            let mut running = lock();
            let running = running.get_or_insert_default();
            match running.get(game_id) {
                Some(pending) => (pending.clone(), false),
                None => (running.entry(game_id.to_owned()).or_default().clone(), true),
            }
        };
        if first {
            let answer = work().map_err(|error| format!("{error:#}"));
            if let Some(running) = lock().as_mut() {
                running.remove(game_id);
            }
            *pending.answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(answer);
            pending.done.notify_all();
        }
        let answer = pending.answer.lock().unwrap_or_else(PoisonError::into_inner);
        let answer = pending.done.wait_while(answer, |answer| answer.is_none()).unwrap_or_else(PoisonError::into_inner);
        match &*answer {
            Some(Ok(program)) => Ok(program.clone()),
            Some(Err(message)) => Err(Error::msg(message.clone())),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, sync::atomic::{AtomicBool, AtomicUsize, Ordering}, thread, time::Duration};

    #[derive(Default)]
    struct Host {
        saved: Mutex<HashMap<String, PathBuf>>,
        installed: Option<PathBuf>,
        choice: Option<PathBuf>,
        fails: Option<&'static str>,
        /// The picker stays open until this is set.
        closes: Option<AtomicBool>,
        questions: AtomicUsize,
        starts: Mutex<Vec<(PathBuf, PathBuf)>>,
    }

    impl FixerHost for Host {
        fn saved_path(&self, game_id: &str) -> Option<PathBuf> {
            self.saved.lock().unwrap().get(game_id).cloned()
        }
        fn save_path(&self, game_id: &str, program: &Path) -> Result<()> {
            ensure!(self.fails != Some("save"), "Unable to save");
            self.saved.lock().unwrap().insert(game_id.into(), program.into());
            Ok(())
        }
        fn installed(&self, _game_id: &str) -> Option<PathBuf> {
            self.installed.clone()
        }
        fn choose(&self, _game_id: &str) -> Option<PathBuf> {
            self.questions.fetch_add(1, Ordering::SeqCst);
            while self.closes.as_ref().is_some_and(|closes| !closes.load(Ordering::SeqCst)) {
                thread::sleep(Duration::from_millis(5));
            }
            self.choice.clone()
        }
        fn launch(&self, program: &Path, folder: &Path) -> Result<()> {
            self.starts.lock().unwrap().push((program.into(), folder.into()));
            ensure!(self.fails != Some("launch"), "Access denied");
            Ok(())
        }
    }

    fn program(folder: &tempfile::TempDir) -> PathBuf {
        let file = folder.path().join("修复器 & Tester's tool.exe");
        fs::write(&file, "never run").unwrap();
        file
    }

    #[test]
    fn a_missing_program_is_asked_for_once_and_started_in_its_folder() {
        let folder = tempfile::tempdir().unwrap();
        let file = program(&folder);
        let fixer = IndependentFixer::new(Host { choice: Some(file.clone()), ..Default::default() });
        assert_eq!(fixer.open("wuwa").unwrap(), Some(file.clone()));
        assert_eq!(fixer.open("wuwa").unwrap(), Some(file.clone()));
        assert_eq!(fixer.host.questions.load(Ordering::SeqCst), 1);
        assert_eq!(*fixer.host.starts.lock().unwrap(), vec![(file.clone(), folder.path().to_path_buf()); 2]);
        // Another game has its own.
        assert_eq!(fixer.resolve("zzz"), None);
        assert_eq!(fixer.select("zzz").unwrap(), Some(file));
        assert_eq!(fixer.host.starts.lock().unwrap().len(), 2);
    }

    #[test]
    fn an_installed_program_is_used_until_the_user_chose_one() {
        let folder = tempfile::tempdir().unwrap();
        let file = program(&folder);
        let mut fixer = IndependentFixer::new(Host { installed: Some(file.clone()), ..Default::default() });
        assert_eq!(fixer.open("wuwa").unwrap(), Some(file.clone()));
        assert!(fixer.host.saved.lock().unwrap().is_empty());
        // The chosen one is gone: ask again instead of quietly using another tool.
        fixer.host.save_path("wuwa", &folder.path().join("moved.exe")).unwrap();
        assert_eq!(fixer.open("wuwa").unwrap(), None);
        assert_eq!(fixer.host.saved_path("wuwa"), Some(folder.path().join("moved.exe")));
        fixer.host.choice = Some(file.clone());
        assert_eq!(fixer.open("wuwa").unwrap(), Some(file));
    }

    #[test]
    fn what_cannot_be_started_is_neither_saved_nor_started() {
        let folder = tempfile::tempdir().unwrap();
        let directory = folder.path().join("directory.exe");
        fs::create_dir(&directory).unwrap();
        fs::write(folder.path().join("notes.txt"), "").unwrap();
        for file in [directory, folder.path().join("notes.txt"), folder.path().join("missing.exe")] {
            let fixer = IndependentFixer::new(Host { choice: Some(file), ..Default::default() });
            assert!(fixer.open("wuwa").is_err());
            assert!(fixer.host.saved.lock().unwrap().is_empty() && fixer.host.starts.lock().unwrap().is_empty());
        }
        let choice = Some(program(&folder));
        let fixer = IndependentFixer::new(Host { choice: choice.clone(), fails: Some("save"), ..Default::default() });
        assert_eq!(fixer.open("wuwa").unwrap_err().to_string(), "Unable to save");
        assert!(fixer.host.starts.lock().unwrap().is_empty());
        let fixer = IndependentFixer::new(Host { choice, fails: Some("launch"), ..Default::default() });
        for _ in 0..2 {
            assert_eq!(fixer.open("wuwa").unwrap_err().to_string(), "Access denied");
        }
        assert_eq!(fixer.host.starts.lock().unwrap().len(), 2);
    }

    #[test]
    fn clicks_at_the_same_time_share_one_question() {
        let folder = tempfile::tempdir().unwrap();
        let file = program(&folder);
        let fixer = IndependentFixer::new(Host {
            choice: Some(file.clone()),
            closes: Some(AtomicBool::new(false)),
            ..Default::default()
        });
        let waiting = || {
            let running = fixer.pending.lock().unwrap();
            running.as_ref().and_then(|running| running.get("wuwa")).map_or(0, |pending| Arc::strong_count(pending) - 1)
        };
        thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| assert_eq!(fixer.open("wuwa").unwrap(), Some(file.clone())));
            }
            while waiting() < 3 {
                thread::sleep(Duration::from_millis(5));
            }
            fixer.host.closes.as_ref().unwrap().store(true, Ordering::SeqCst);
        });
        assert_eq!(fixer.host.questions.load(Ordering::SeqCst), 1);
        assert_eq!(fixer.host.starts.lock().unwrap().len(), 1);
    }
}
