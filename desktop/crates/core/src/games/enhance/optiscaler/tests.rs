use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use super::*;
use crate::games::enhance::dlss5::Dlss5Parameter as P;

const ENDFIELD: &str = "endfield";
const WUWA: &str = "wuthering-waves";

#[derive(Clone, Default)]
struct Switches {
    running: Arc<AtomicBool>,
    not_ready: Arc<AtomicBool>,
}

struct Fake {
    switches: Switches,
    directory: Option<PathBuf>,
}

impl Host for Fake {
    fn kind(&self) -> HostKind {
        if self.directory.is_some() { HostKind::Proxy } else { HostKind::Loader }
    }
    fn blocked(&self) -> Option<Blocked> {
        (self.directory.is_none() && self.switches.not_ready.load(Ordering::SeqCst)).then_some(Blocked::NeedsEfmr)
    }
    fn directory(&self) -> PathBuf {
        self.directory.clone().unwrap_or_default()
    }
    fn assert_stopped(&self) -> Result<()> {
        ensure!(!self.switches.running.load(Ordering::SeqCst), "game running");
        Ok(())
    }
}

struct Fixture {
    folder: tempfile::TempDir,
    switches: Switches,
    service: OptiScaler,
}

fn rtx50() -> DriverState {
    DriverState { supported: true, series: 50, driver: Some("621.47".into()), ..Default::default() }
}

fn signed(_: &Path) -> Option<String> {
    Some("NVIDIA Corporation".into())
}

fn write(file: &Path, contents: impl AsRef<[u8]>) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, contents).unwrap();
}

fn text(file: &Path) -> String {
    fs::read_to_string(file).unwrap()
}

impl Fixture {
    fn new(signer_of: SignerOf) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let (package, game) = (folder.path().join("package"), folder.path().join("game"));
        fs::create_dir_all(&game).unwrap();
        let switches = Switches::default();
        let host = |directory| Box::new(Fake { switches: switches.clone(), directory }) as Box<dyn Host>;
        let hosts = vec![(ENDFIELD, host(None)), (WUWA, host(Some(game)))];
        let mut service = OptiScaler::new(folder.path().join("data"), package, hosts, signer_of);
        service.version_of = |file| {
            let text = fs::read_to_string(file).ok()?;
            text.contains("DLSSNR").then(|| if text.contains("upgrade") { "310.10.0" } else { "310.9.16" }.into())
        };
        let fixture = Self { folder, switches, service };
        fixture.pack(1);
        write(&fixture.model_file(), "weights DLSSNR weights");
        fixture
    }
    fn at(&self, path: &str) -> PathBuf {
        self.folder.path().join(path)
    }
    fn model_file(&self) -> PathBuf {
        self.at("nvngx_dlssnr.dll")
    }
    fn pack(&self, revision: u32) {
        let files = [(DLL, format!("opti {revision}")), (FORWARDER, "forwarder".into()), (XESS, "xess".into())];
        let digests: BTreeMap<_, _> = files.iter().map(|(name, contents)| (*name, hash::sha256(contents))).collect();
        for (name, contents) in &files {
            write(&self.at("package").join(name), contents);
        }
        let manifest = json!({ "source": SOURCE, "sourceCommit": "a".repeat(40), "version": "10.0.0", "files": digests });
        write(&self.at("package/component.json"), manifest.to_string());
    }
    fn placed(&self) -> Vec<String> {
        let entries = fs::read_dir(self.at("game")).unwrap();
        let mut names: Vec<_> = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
    fn set(&self, game: &str, change: OptiScalerChange) -> Result<()> {
        self.service.set_options(game, &change, Some(&rtx50()))
    }
    fn status(&self, game: &str) -> OptiScalerStatus {
        self.service.status(game, Some(&rtx50())).unwrap()
    }
    fn run_game(&self, running: bool) {
        self.switches.running.store(running, Ordering::SeqCst);
    }
    /// The running game's answer, `age` old.
    fn answer(&self, enabled: bool, age: Duration) {
        let file = self.at("data/games/endfield").join(LIVE_STATUS);
        write(&file, json!({ "pid": 1, "enabled": enabled, "running": enabled, "cost": 2.5, "reason": "" }).to_string());
        fs::File::options().write(true).open(&file).unwrap().set_modified(SystemTime::now() - age).unwrap();
    }
    fn sent(&self) -> BTreeMap<String, f64> {
        let text = text(&self.at("data/games/endfield").join(LIVE));
        text.lines().filter_map(|line| line.split_once('=')).map(|(name, value)| (name.into(), value.parse().unwrap())).collect()
    }
}

fn upscaler(upscaler: Upscaler) -> OptiScalerChange {
    OptiScalerChange { upscaler: Some(upscaler), ..Default::default() }
}

fn neural(neural: bool) -> OptiScalerChange {
    OptiScalerChange { neural: Some(neural), ..Default::default() }
}

fn values(values: &[(P, f64)]) -> OptiScalerChange {
    OptiScalerChange { values: values.to_vec(), ..Default::default() }
}

#[test]
fn the_loader_takes_optiscaler_only_while_something_needs_it() {
    let f = Fixture::new(signed);
    let config = f.at("data/games/endfield/OptiScaler.ini");
    assert!(f.service.prepare_launch(ENDFIELD).unwrap().is_empty());
    // A strength is kept for later without loading anything.
    f.set(ENDFIELD, values(&[(P::Strength, 0.5)])).unwrap();
    assert_eq!((f.status(ENDFIELD).enabled, f.status(ENDFIELD).settings.values.get(P::Strength)), (false, 0.5));
    assert!(f.service.prepare_launch(ENDFIELD).unwrap().is_empty());
    f.set(ENDFIELD, upscaler(Upscaler::Xess)).unwrap();
    let dll = f.at("data/games/endfield/OptiScaler.dll");
    assert_eq!(f.service.prepare_launch(ENDFIELD).unwrap(), [dll.clone()]);
    let written = text(&config);
    assert_eq!(ini::value(&written, "Upscalers", "VulkanUpscaler"), "xess");
    assert_eq!(ini::value(&written, "Menu", "OverlayMenu"), "false");
    assert_eq!(ini::value(&written, "Libraries", "OptiDllPath"), f.at("data/libraries").display().to_string().replace('/', "\\"));
    assert_eq!(text(&f.at("data/libraries/libxess.dll")), "xess");
    assert!(f.placed().is_empty());
    f.pack(2);
    f.service.prepare_launch(ENDFIELD).unwrap();
    assert_eq!(text(&dll), "opti 2");
    // Another loader keeps it out of the game, and leaving XeSS still works then.
    f.switches.not_ready.store(true, Ordering::SeqCst);
    f.set(ENDFIELD, upscaler(Upscaler::Dlss)).unwrap();
    assert!(!f.status(ENDFIELD).enabled && f.service.prepare_launch(ENDFIELD).unwrap().is_empty());
    assert!(f.set(ENDFIELD, upscaler(Upscaler::Xess)).is_err());
    assert_eq!((f.status(ENDFIELD).enabled, f.status(ENDFIELD).settings.upscaler), (false, Upscaler::Dlss));
    // On without a use for it means off, and choices made while it was off never counted.
    f.switches.not_ready.store(false, Ordering::SeqCst);
    write(&f.at("data/games/endfield/state.json"), r#"{"enabled":true,"later":1}"#);
    assert!(f.service.prepare_launch(ENDFIELD).unwrap().is_empty());
    assert_eq!(text(&f.at("data/games/endfield/state.json")), "{\n  \"enabled\": false,\n  \"later\": 1\n}\n");
    write(&config, ini::write(&text(&config), &[("Upscalers", "Dx12Upscaler", "xess".into()), ("DlssNr", "Enabled", "true".into())]));
    assert_eq!((f.status(ENDFIELD).settings.upscaler, f.status(ENDFIELD).settings.neural), (Upscaler::Dlss, false));
}

#[test]
fn dlss5_needs_the_card_the_driver_and_a_model_nvidia_signed() {
    let f = Fixture::new(signed);
    let blocked = |series, driver: &str| {
        let gpu = DriverState { series, driver: Some(driver.into()), ..Default::default() };
        f.service.status(ENDFIELD, Some(&gpu)).unwrap().neural_blocked
    };
    assert_eq!(blocked(40, "621.47"), Some(NeuralBlocked::Card));
    assert_eq!(blocked(50, "610.10"), Some(NeuralBlocked::Driver));
    assert_eq!(blocked(50, "621.47"), Some(NeuralBlocked::Model));
    assert!(f.set(ENDFIELD, neural(true)).is_err());
    write(&f.at("other.dll"), "something else");
    assert!(f.service.import_model(&f.at("other.dll")).is_err());
    for signer_of in [(|_| None) as SignerOf, |_| Some("Not NVIDIA Corporation".into())] {
        let unsigned = Fixture::new(signer_of);
        assert!(unsigned.service.import_model(&unsigned.model_file()).is_err());
        assert_eq!(unsigned.status(ENDFIELD).model, None);
    }
    f.service.import_model(&f.model_file()).unwrap();
    assert_eq!(f.status(ENDFIELD).model.unwrap().version.as_deref(), Some("310.9.16"));
    let next = f.at("other.dll");
    write(&next, "new DLSSNR");
    let install = |v| f.service.install_model(&next, hash::sha256("new DLSSNR"), Some(v), &CancelToken::new());
    assert!(install("310.10.0").is_err());
    assert!(install("310.9.16").is_err());
    assert_eq!(text(&f.service.model()), "weights DLSSNR weights");
    f.set(ENDFIELD, OptiScalerChange { values: vec![(P::Scale, 0.75)], ..neural(true) }).unwrap();
    let settings = f.status(ENDFIELD).settings;
    assert!(settings.neural && settings.values.get(P::Scale) == 0.75 && settings.values.get(P::Skin) == -1.);
    assert!(f.at("data/games/endfield/nvngx_dlssnr.dll").exists());
    for wrong in [(P::Scale, 2.), (P::Strength, 9.), (P::Skin, -0.5), (P::Style, 3.), (P::AutoMask, 2.)] {
        assert!(f.set(ENDFIELD, values(&[wrong])).is_err(), "{wrong:?}");
    }
}

#[test]
fn a_shared_model_upgrade_replaces_both_links_at_next_launch() {
    let f = Fixture::new(signed);
    f.service.import_model(&f.model_file()).unwrap();
    for game in [WUWA, ENDFIELD] {
        f.set(game, neural(true)).unwrap();
    }
    let new = f.at("upgrade.dll");
    write(&new, "upgrade DLSSNR");
    f.service.install_model(&new, hash::sha256("upgrade DLSSNR"), Some("310.10.0"), &CancelToken::new()).unwrap();
    for (game, linked) in [(WUWA, "game"), (ENDFIELD, "data/games/endfield")] {
        assert_eq!(text(&f.at(linked).join(MODEL)), "weights DLSSNR weights");
        f.service.prepare_launch(game).unwrap();
        assert_eq!(text(&f.at(linked).join(MODEL)), "upgrade DLSSNR");
    }
}

#[test]
fn files_beside_the_game_are_placed_once_never_over_another_tool_and_taken_back_whole() {
    let f = Fixture::new(signed);
    let at = |name: &str| f.at("game").join(name);
    write(&at(PROXY), "another tool");
    assert!(f.set(WUWA, upscaler(Upscaler::Xess)).is_err());
    assert_eq!((f.placed(), text(&at(PROXY)), f.status(WUWA).enabled), (vec![PROXY.to_owned()], "another tool".into(), false));
    fs::remove_file(at(PROXY)).unwrap();
    write(&at("Client.exe"), "game");
    f.service.import_model(&f.model_file()).unwrap();
    f.run_game(true);
    assert!(f.set(WUWA, neural(true)).is_err());
    f.run_game(false);
    f.set(WUWA, neural(true)).unwrap();
    assert_eq!(f.placed(), ["Client.exe", CONFIG, FORWARDER, MODEL, PROXY]);
    // Saved by OptiScaler itself while the game ran: read from there, and kept once the files leave.
    let changed = [("DlssNr", "TransferStrength", "0.6".to_owned()), ("Sharpness", "Sharpness", "0.4".to_owned())];
    write(&at(CONFIG), ini::write(&text(&at(CONFIG)), &changed));
    assert_eq!(f.status(WUWA).settings.values.get(P::Strength), 0.6);
    f.pack(2);
    assert!(f.service.prepare_launch(WUWA).unwrap().is_empty());
    assert_eq!(text(&at(PROXY)), "opti 2");
    // DLSS 5 gives way to XeSS without a gap, and the files leave with the last of the two.
    f.set(WUWA, OptiScalerChange { neural: Some(false), ..upscaler(Upscaler::Xess) }).unwrap();
    assert!(at(PROXY).exists());
    f.run_game(true);
    assert!(f.set(WUWA, upscaler(Upscaler::Dlss)).is_err());
    f.run_game(false);
    f.set(WUWA, upscaler(Upscaler::Dlss)).unwrap();
    assert_eq!(f.placed(), ["Client.exe"]);
    assert_eq!(f.status(WUWA).settings.values.get(P::Strength), 0.6);
    assert_eq!(ini::value(&text(&f.at("data/games/wuthering-waves/OptiScaler.ini")), "Sharpness", "Sharpness"), "0.4");
    assert!(f.service.model().exists());
    // A file someone replaced after it was placed stays.
    f.set(WUWA, upscaler(Upscaler::Xess)).unwrap();
    write(&at(PROXY), "replaced later");
    assert!(f.service.prepare_launch(WUWA).is_err());
    f.set(WUWA, upscaler(Upscaler::Dlss)).unwrap();
    assert_eq!((f.placed(), text(&at(PROXY))), (vec!["Client.exe".to_owned(), PROXY.to_owned()], "replaced later".into()));
}

#[test]
fn a_running_game_takes_changes_at_once_and_keeps_a_switch_made_in_it() {
    let f = Fixture::new(signed);
    let now = Duration::ZERO;
    f.service.import_model(&f.model_file()).unwrap();
    f.set(ENDFIELD, neural(true)).unwrap();
    f.service.prepare_launch(ENDFIELD).unwrap();
    let first = f.sent();
    assert_eq!((first["enabled"], first["key"], first["modifiers"], first["end"]), (1., 117., 1., 1.));
    for info in &PARAMETERS {
        assert_eq!(first[info.ini], info.fallback, "{}", info.name);
    }
    assert!(f.service.set_live(ENDFIELD, false).is_err(), "nothing to switch without a game");
    // From here the game runs, and its files cannot be replaced.
    f.run_game(true);
    f.answer(true, now);
    f.set(ENDFIELD, values(&[(P::Strength, 0.6), (P::AutoMask, 0.), (P::Skin, 0.5)])).unwrap();
    let sent = f.sent();
    assert_eq!((sent["TransferStrength"], sent["AutoMask"], sent["SkinStructure"]), (0.6, 0., 0.5));
    assert_eq!(sent["revision"], first["revision"], "a value alone leaves the switch");
    f.service.set_live(ENDFIELD, false).unwrap();
    let sent = f.sent();
    assert_eq!((sent["revision"], sent["enabled"]), (first["revision"] + 1., 0.));
    assert!(f.status(ENDFIELD).settings.neural, "the switch in the game is for this run only");
    f.answer(false, now);
    f.service.set_hotkey(Dlss5Hotkey { key: 0x47, modifiers: 2 }).unwrap();
    let with_key = f.sent();
    assert_eq!((with_key["key"], with_key["modifiers"], with_key["revision"]), (71., 2., sent["revision"]));
    assert!(f.service.set_hotkey(Dlss5Hotkey { key: 0x47, modifiers: 0 }).is_err());
    // Off for good: the game obeys now, and the next launch goes without the DLL.
    f.set(ENDFIELD, neural(false)).unwrap();
    assert_eq!(f.sent()["enabled"], 0.);
    assert!(f.service.panel(ENDFIELD).available);
    // Another upscaler waits for the next launch and leaves the running game as it is.
    let before = f.sent();
    f.set(ENDFIELD, upscaler(Upscaler::Xess)).unwrap();
    assert_eq!((f.sent()["revision"], f.status(ENDFIELD).settings.upscaler), (before["revision"], Upscaler::Xess));
    // Without either, OptiScaler has to come out, which a running game does not allow.
    assert!(f.set(ENDFIELD, upscaler(Upscaler::Dlss)).is_err());
    assert!(f.service.import_model(&f.model_file()).is_err());
    f.answer(false, Duration::from_secs(60));
    assert_eq!(f.service.panel(ENDFIELD).live, None, "a status nobody renews belongs to a game that ended");
    f.run_game(false);
    f.set(ENDFIELD, upscaler(Upscaler::Dlss)).unwrap();
    assert!(f.service.prepare_launch(ENDFIELD).unwrap().is_empty());
    f.set(ENDFIELD, neural(true)).unwrap();
    assert_eq!(f.status(ENDFIELD).settings.values.get(P::Strength), 0.6, "values outlive the switch");
    assert!(f.sent()["revision"] > before["revision"] && f.sent()["enabled"] == 1.);
}

#[test]
fn the_log_tells_what_the_last_launch_did() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join(LOG);
    let run = |text: &str| {
        write(&file, text);
        last_run(&file).map(|run| (run.upscaler, run.neural, run.detail)).unwrap()
    };
    assert_eq!(run("Creating new XeSS upscaler\nDLSS-NR Vulkan: running"), (Some(Upscaler::Xess), NeuralRun::On, None));
    assert_eq!(run("creating DLSS feature\n[x] DLSS-NR unavailable: 5\n").2.as_deref(), Some("DLSS-NR unavailable: 5"));
    assert_eq!(run("nothing"), (None, NeuralRun::Off, None));
    assert_eq!(last_run(&folder.path().join("missing")), None);
}
