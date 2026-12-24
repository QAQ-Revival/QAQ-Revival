use std::cell::{Cell, RefCell};

use super::*;
use crate::{
    games::endfield::efmr_control,
    support::error::error_code,
};

#[derive(Default)]
struct Game {
    loader: RefCell<&'static str>,
    mods_key: RefCell<Option<&'static str>>,
    forgets: bool,
    stopped: Cell<bool>,
    enabled: RefCell<Vec<PausedMod>>,
    refuses_enable: RefCell<Vec<&'static str>>,
    refuses_disable: RefCell<Vec<&'static str>>,
    events: RefCell<Vec<String>>,
    control: RefCell<Option<FakeRuntime>>,
    companion: RefCell<Option<FakeRuntime>>,
    /// Answers of the user and the loader that is current afterwards.
    answers: RefCell<Vec<(bool, &'static str)>>,
}

#[derive(Clone, Default)]
struct FakeRuntime(std::rc::Rc<(Cell<bool>, RefCell<Option<Failure>>)>);

impl FakeRuntime {
    fn check(&self) -> ControlResult<()> {
        match &*self.0.1.borrow() {
            Some(failure) => Err(efmr_control::SPEC.error(failure.clone())),
            None => Ok(()),
        }
    }
    fn fails(&self, failure: Failure) {
        *self.0.1.borrow_mut() = Some(failure);
    }
}

impl Runtime for FakeRuntime {
    fn hidden(&self) -> ControlResult<bool> {
        self.check()?;
        Ok(self.0.0.get())
    }
    fn set_hidden(&self, hidden: bool) -> ControlResult<bool> {
        self.check()?;
        self.0.0.set(hidden);
        Ok(hidden)
    }
}

fn paused(name: &str) -> PausedMod {
    let (character_name, mod_name) = name.split_once('/').unwrap();
    PausedMod { character_name: character_name.into(), mod_name: mod_name.into(), loader: None }
}

fn name(item: &PausedMod) -> String {
    format!("{}/{}", item.character_name, item.mod_name)
}

impl Environment for Game {
    type Runtime = FakeRuntime;

    fn inspect(&self, _: &str) -> Info {
        Info {
            loader_id: Some((*self.loader.borrow()).to_owned()),
            mods_key: self.mods_key.borrow().map(str::to_owned),
            keeps_state: !self.forgets,
            running: !self.stopped.get(),
        }
    }
    fn enabled_mods(&self, _: &str, character_name: Option<&str>) -> Result<Vec<PausedMod>> {
        let mut mods = self.enabled.borrow().clone();
        mods.retain(|item| character_name.is_none_or(|name| item.character_name == name));
        Ok(mods)
    }
    fn set_mods(&self, _: &str, mods: &[PausedMod], enable: bool, _: Option<&str>) -> Result<Switched> {
        let refused = if enable { &self.refuses_enable } else { &self.refuses_disable }.borrow();
        let mut switched = Switched::default();
        for item in mods {
            if refused.iter().any(|refused| *refused == name(item)) {
                switched.failed.push((item.clone(), Error::msg("locked")));
                continue;
            }
            self.enabled.borrow_mut().retain(|other| other != item);
            if enable {
                self.enabled.borrow_mut().push(item.clone());
            }
            switched.done.push(item.clone());
        }
        let done: Vec<_> = switched.done.iter().map(name).collect();
        self.events.borrow_mut().push(format!("{} {}", if enable { "enable" } else { "disable" }, done.join(",")));
        Ok(switched)
    }
    fn reload(&self, _: &str) -> Result<()> {
        self.events.borrow_mut().push("reload".into());
        Ok(())
    }
    fn press_key(&self, key: &str) -> Result<()> {
        self.events.borrow_mut().push(format!("key {key}"));
        Ok(())
    }
    fn control(&self, _: &str) -> Option<FakeRuntime> {
        self.control.borrow().clone()
    }
    fn companion(&self, _: &str) -> Option<FakeRuntime> {
        self.companion.borrow().clone()
    }
    fn confirm_owner(&self, loader: &str, _: &[PausedMod]) -> bool {
        self.events.borrow_mut().push(format!("asked for {loader}"));
        let (answer, loader) = self.answers.borrow_mut().remove(0);
        *self.loader.borrow_mut() = loader;
        answer
    }
    fn now(&self) -> String {
        "2026-12-20T00:00:00.000Z".into()
    }
}

struct Fixture {
    actions: QuickActions<Game>,
    folder: tempfile::TempDir,
}

impl std::ops::Deref for Fixture {
    type Target = QuickActions<Game>;
    fn deref(&self) -> &Self::Target {
        &self.actions
    }
}

const GAME: &str = "genshin-impact";
const ENDFIELD: &str = "endfield";

fn fixture(game: Game) -> Fixture {
    let folder = tempfile::tempdir().unwrap();
    *game.enabled.borrow_mut() = ["A/skin", "A/hair", "B/coat"].map(paused).into();
    let store = Store::new(folder.path().join("overlay-quick-restore.json"));
    Fixture { actions: QuickActions { environment: game, store, turn: Mutex::new(()) }, folder }
}

fn loader(id: &'static str) -> Game {
    Game { loader: RefCell::new(id), ..Default::default() }
}

impl Fixture {
    fn enabled(&self) -> Vec<String> {
        let mut names: Vec<_> = self.environment.enabled.borrow().iter().map(name).collect();
        names.sort();
        names
    }
    fn events(&self) -> Vec<String> {
        self.environment.events.take()
    }
    fn use_loader(&self, id: &'static str) {
        *self.environment.loader.borrow_mut() = id;
    }
    fn file(&self) -> Option<String> {
        std::fs::read_to_string(self.folder.path().join("overlay-quick-restore.json")).ok()
    }
}

fn code<T: std::fmt::Debug>(result: Result<T>) -> &'static str {
    error_code(&result.unwrap_err()).unwrap_or("none")
}

const A: Slot<'static> = Slot::Character("A");

#[test]
fn a_pause_is_written_down_and_a_restore_enables_exactly_those() {
    let game = fixture(loader("gimi"));
    assert_eq!(game.toggle(GAME, Slot::All).unwrap(), QuickOutcome::Paused { count: 3, failed: 0 });
    assert!(game.enabled().is_empty());
    let file: serde_json::Value = serde_json::from_str(&game.file().unwrap()).unwrap();
    assert_eq!(
        file["games"][GAME]["all"],
        serde_json::json!({ "since": "2026-12-20T00:00:00.000Z", "mods": [
            { "characterName": "A", "modName": "skin" }, { "characterName": "A", "modName": "hair" }, { "characterName": "B", "modName": "coat" }
        ] })
    );
    let status = game.status(GAME).unwrap();
    assert_eq!((status.all_mode, status.paused, status.paused_count), (PauseMode::Files, true, 3));
    game.environment.enabled.borrow_mut().push(paused("C/new"));
    assert_eq!(game.toggle(GAME, Slot::All).unwrap(), QuickOutcome::Restored { count: 3, missing: 0 });
    assert_eq!(game.enabled(), ["A/hair", "A/skin", "B/coat", "C/new"]);
    assert_eq!(game.file(), None);
    assert_eq!(game.events(), ["disable A/skin,A/hair,B/coat", "reload", "enable A/skin,A/hair,B/coat", "reload"]);
}

#[test]
fn characters_are_paused_independently() {
    let game = fixture(loader("gimi"));
    game.toggle(GAME, A).unwrap();
    assert_eq!(game.enabled(), ["B/coat"]);
    game.toggle(GAME, Slot::Character("B")).unwrap();
    assert_eq!(game.status(GAME).unwrap().characters, ["A", "B"]);
    game.toggle(GAME, A).unwrap();
    assert_eq!(game.enabled(), ["A/hair", "A/skin"]);
    assert_eq!(game.status(GAME).unwrap().characters, ["B"]);
    assert_eq!(code(game.toggle(GAME, Slot::Character("Nobody"))), "nothing");
}

#[test]
fn nothing_is_switched_off_when_choices_would_be_lost() {
    let game = fixture(Game { forgets: true, ..loader("gimi") });
    assert_eq!(code(game.toggle(GAME, Slot::All)), "needsPersist");
    assert_eq!(code(game.toggle(GAME, A)), "needsPersist");
    assert_eq!(game.enabled().len(), 3);
    assert!(game.events().is_empty());
}

#[test]
fn mods_that_refuse_are_left_out_or_kept_for_a_retry() {
    let game = fixture(Game {
        refuses_disable: RefCell::new(vec!["B/coat"]),
        refuses_enable: RefCell::new(vec!["A/hair"]),
        ..loader("gimi")
    });
    assert_eq!(game.toggle(GAME, Slot::All).unwrap(), QuickOutcome::Paused { count: 2, failed: 1 });
    assert_eq!(game.status(GAME).unwrap().paused_count, 2);
    assert_eq!(code(game.toggle(GAME, Slot::All)), "partial");
    let status = game.status(GAME).unwrap();
    assert_eq!((status.paused_count, status.interrupted), (1, 0));
}

#[test]
fn a_pause_left_over_is_restored_at_the_start_without_a_reload() {
    let game = fixture(Game { refuses_enable: RefCell::new(vec!["B/coat"]), ..loader("gimi") });
    game.toggle(GAME, A).unwrap();
    game.toggle(GAME, Slot::All).unwrap();
    game.events();
    game.restore_pending().unwrap();
    assert_eq!(game.events(), ["enable ", "enable A/skin,A/hair"]);
    let status = game.status(GAME).unwrap();
    assert_eq!((status.paused, status.paused_count, status.interrupted), (true, 1, 1));
    assert!(status.characters.is_empty());
    assert_eq!(game.enabled(), ["A/hair", "A/skin"]);
}

#[test]
fn another_primary_loader_leaves_the_record_alone() {
    let game = fixture(loader("efmi"));
    game.toggle(ENDFIELD, A).unwrap();
    game.toggle(ENDFIELD, Slot::All).unwrap();
    let saved = game.file();
    game.events();
    game.use_loader("efmr");
    game.restore_pending().unwrap();
    assert_eq!(game.status(ENDFIELD).unwrap().interrupted, 3);
    let error = game.toggle(ENDFIELD, Slot::All).unwrap_err();
    assert_eq!(error_code(&error), Some("wrongLoader"));
    assert!(error.to_string().contains("EFMI") && error.to_string().contains("EFMR"), "{error}");
    assert_eq!(code(game.toggle(ENDFIELD, A)), "wrongLoader");
    assert_eq!(game.file(), saved);
    assert!(game.events().is_empty());
    game.use_loader("efmi");
    assert_eq!(game.toggle(ENDFIELD, Slot::All).unwrap(), QuickOutcome::Restored { count: 1, missing: 0 });
    assert_eq!(game.toggle(ENDFIELD, A).unwrap(), QuickOutcome::Restored { count: 2, missing: 0 });
    assert_eq!(game.file(), None);
}

#[test]
fn an_old_record_needs_the_user_to_name_its_loader() {
    let game = fixture(Game {
        answers: RefCell::new(vec![(false, "efmr"), (true, "efmi"), (true, "efmr")]),
        ..loader("efmr")
    });
    game.environment.enabled.borrow_mut().retain(|item| item.mod_name != "skin");
    let old = Entry { since: "2026-12-01".into(), mods: vec![paused("A/skin")], ..Default::default() };
    game.store.set(ENDFIELD, A, Some(old.clone())).unwrap();
    game.restore_pending().unwrap();
    assert!(game.events().is_empty());
    assert_eq!(code(game.toggle(ENDFIELD, A)), "unbound");
    // The loader was changed while the question was open.
    assert_eq!(code(game.toggle(ENDFIELD, A)), "loaderChanged");
    assert_eq!(game.store.game(ENDFIELD).unwrap().entry(A), Some(&old));
    game.use_loader("efmr");
    game.events();
    assert_eq!(game.toggle(ENDFIELD, A).unwrap(), QuickOutcome::Restored { count: 1, missing: 0 });
    assert_eq!(game.events(), ["asked for EFMR", "enable A/skin", "reload"]);
    assert_eq!(game.file(), None);
}

#[test]
fn a_retried_restore_keeps_every_loader_it_knew() {
    let game = fixture(Game { refuses_enable: RefCell::new(vec!["A/skin"]), ..loader("efmi") });
    let item = PausedMod { loader: Some("eff".into()), ..paused("A/skin") };
    let entry = Entry {
        since: "2026-12-01".into(),
        primary_loader: Some("efmi".into()),
        mods: vec![item],
        interrupted: false,
    };
    game.store.set(ENDFIELD, A, Some(entry.clone())).unwrap();
    game.restore_pending().unwrap();
    assert_eq!(game.store.game(ENDFIELD).unwrap().entry(A), Some(&Entry { interrupted: true, ..entry }));
}

#[test]
fn efmr_is_asked_through_its_pipe_and_its_key_is_the_way_out() {
    let runtime = FakeRuntime::default();
    let game = fixture(Game {
        mods_key: RefCell::new(Some("off")),
        control: RefCell::new(Some(runtime.clone())),
        ..loader("efmr")
    });
    assert_eq!(game.toggle(ENDFIELD, Slot::All).unwrap(), QuickOutcome::Channel { paused: true });
    let status = game.status(ENDFIELD).unwrap();
    assert_eq!((status.all_mode, status.paused, status.controls), (PauseMode::Channel, true, true));
    assert_eq!(game.toggle(ENDFIELD, Slot::All).unwrap(), QuickOutcome::Channel { paused: false });
    assert!(game.events().is_empty() && game.file().is_none());

    runtime.fails(Failure::TooOld);
    assert_eq!(code(game.toggle(ENDFIELD, Slot::All)), "keyOff");
    *game.environment.mods_key.borrow_mut() = Some("f9");
    assert_eq!(game.toggle(ENDFIELD, Slot::All).unwrap(), QuickOutcome::Key { key: "F9".into() });
    let status = game.status(ENDFIELD).unwrap();
    assert_eq!((status.all_mode, status.key.as_deref()), (PauseMode::Key, Some("F9")));
    game.environment.stopped.set(true);
    assert_eq!(code(game.toggle(ENDFIELD, Slot::All)), "notRunning");
    *game.environment.mods_key.borrow_mut() = None;
    assert_eq!(code(game.toggle(ENDFIELD, Slot::All)), "keyUnknown");
    runtime.fails(Failure::NotRunning);
    assert_eq!(code(game.toggle(ENDFIELD, Slot::All)), "notRunning");
    // One that may have reached the game is not tried again by key.
    runtime.fails(Failure::Timeout);
    let error = game.toggle(ENDFIELD, Slot::All).unwrap_err();
    assert_eq!(error.downcast_ref::<ControlError>().unwrap().failure, Failure::Timeout);
    assert_eq!(game.events(), ["key F9"]);
}

#[test]
fn one_pause_hides_eff_beside_efmr() {
    let (efmr, eff) = (FakeRuntime::default(), FakeRuntime::default());
    let game = fixture(Game {
        mods_key: RefCell::new(Some("f11")),
        control: RefCell::new(Some(efmr.clone())),
        companion: RefCell::new(Some(eff.clone())),
        ..loader("efmr")
    });
    // Only EFF still shows its Mods, so the pause hides.
    efmr.0.0.set(true);
    assert!(!game.status(ENDFIELD).unwrap().paused);
    assert_eq!(game.toggle(ENDFIELD, Slot::All).unwrap(), QuickOutcome::Channel { paused: true });
    assert!(eff.0.0.get() && game.status(ENDFIELD).unwrap().paused);
    game.toggle(ENDFIELD, Slot::All).unwrap();
    assert!(!efmr.0.0.get() && !eff.0.0.get());
    // EFF is not in this game: EFMR alone.
    eff.fails(Failure::NotRunning);
    assert_eq!(game.toggle(ENDFIELD, Slot::All).unwrap(), QuickOutcome::Channel { paused: true });
    // EFF has no pipe, but obeys the key as EFMR does.
    eff.fails(Failure::TooOld);
    assert_eq!(game.status(ENDFIELD).unwrap().all_mode, PauseMode::Key);
    assert_eq!(game.toggle(ENDFIELD, Slot::All).unwrap(), QuickOutcome::Key { key: "F11".into() });
}

#[test]
fn eff_offers_controls_beside_any_loader() {
    let game = fixture(Game { companion: RefCell::new(Some(FakeRuntime::default())), ..loader("efmi") });
    let status = game.status(ENDFIELD).unwrap();
    assert_eq!((status.all_mode, status.controls), (PauseMode::Files, true));
}

#[test]
fn a_file_of_a_newer_version_is_not_touched() {
    let game = fixture(loader("gimi"));
    std::fs::write(game.folder.path().join("overlay-quick-restore.json"), r#"{"version":2,"games":{}}"#).unwrap();
    assert!(game.toggle(GAME, Slot::All).is_err());
    assert_eq!(game.enabled().len(), 3);
    assert_eq!(game.file().unwrap(), r#"{"version":2,"games":{}}"#);
}
