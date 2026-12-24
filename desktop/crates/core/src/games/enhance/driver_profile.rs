//! The NVIDIA driver's own profile of a game: DLSS model, quality and frame generation overrides, the
//! settings the NVIDIA App writes. Nothing is loaded into the game. The driver is the only record of a
//! choice, so what is shown is always what the next launch gets, whoever changed it last.

use std::{collections::BTreeMap, sync::LazyLock};

use regex::Regex;

use super::nvapi::{Session, Stored};
use crate::{
    prelude::*,
    textures::gpu_memory::{Adapter, NVIDIA, adapters},
};

/// Which DLSS model upscales.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DlssModel {
    /// The game's profile says nothing, the global one decides.
    Inherit,
    Game,
    Latest,
    K,
    L,
    M,
    /// A value another tool wrote. It cannot be chosen.
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DlssQuality {
    Inherit,
    Game,
    Dlaa,
    Quality,
    Balanced,
    Performance,
    Ultra,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DlssFrames {
    Inherit,
    Game,
    /// Frames shown per rendered one, 2 to 6.
    Fixed(u32),
    Dynamic,
    Custom,
}

/// What following the global profile amounts to. The driver only tells while the game has no value
/// of its own; otherwise a field is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalChoices {
    pub model: Option<GlobalModel>,
    /// `Game`, `Dynamic` or `Fixed`.
    pub frames: Option<DlssFrames>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GlobalModel {
    Game,
    Latest,
    /// The letter NVIDIA gives the preset.
    Preset(char),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverChoices {
    pub model: DlssModel,
    pub quality: DlssQuality,
    pub frames: DlssFrames,
    pub global: GlobalChoices,
}

/// What to write. An empty field stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverChange {
    pub model: Option<DlssModel>,
    pub quality: Option<DlssQuality>,
    pub frames: Option<DlssFrames>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverState {
    /// False without an NVIDIA card.
    pub supported: bool,
    pub gpu: Option<String>,
    /// NVIDIA's own number of the driver, `621.47`.
    pub driver: Option<String>,
    /// 50 for an RTX 5080, 0 when unknown.
    pub series: u32,
    /// How many frames DLSS can show per rendered one on this card.
    pub max_frames: u32,
    /// Nothing when the driver has no profile of the game.
    pub profile: Option<DriverChoices>,
}

/// The settings by NVIDIA's numbers, from its public `NvApiDriverSettings.h`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u32)]
enum Setting {
    /// Super resolution: use the driver's DLL, its model, its render resolution.
    SrOverride = 0x10e41e01,
    SrPreset = 0x10e41df3,
    SrMode = 0x10afb768,
    /// Ray reconstruction.
    RrOverride = 0x10e41e02,
    RrPreset = 0x10e41df7,
    RrMode = 0x10bd9423,
    /// Frame generation, and the Streamline plug-ins games load it through.
    FgOverride = 0x10e41e03,
    SlOverride = 0x10e41e06,
    FgMode = 0x10308298,
    FgCount = 0x104d6667,
    FgTarget = 0x10cf4125,
}

use Setting::*;

const SETTINGS: [Setting; 11] =
    [SrOverride, SrPreset, SrMode, RrOverride, RrPreset, RrMode, FgOverride, SlOverride, FgMode, FgCount, FgTarget];

const LATEST: u32 = 0xffffff;
const FRAMES_DYNAMIC: u32 = 4;
const TARGET_REFRESH_RATE: u32 = 0x0100_0000;
const PRESETS: [(DlssModel, u32); 3] = [(DlssModel::K, 11), (DlssModel::L, 12), (DlssModel::M, 13)];
const QUALITIES: [(DlssQuality, u32); 6] = [
    (DlssQuality::Performance, 0),
    (DlssQuality::Balanced, 1),
    (DlssQuality::Quality, 2),
    (DlssQuality::Game, 3),
    (DlssQuality::Dlaa, 4),
    (DlssQuality::Ultra, 5),
];

type Values = BTreeMap<Setting, Stored>;

/// What one session does.
struct Request<'a> {
    executable: &'a str,
    /// Nothing for a value to remove.
    writes: Vec<(Setting, Option<u32>)>,
    /// What an earlier session read. Saving stores the whole session, and now and then one comes up
    /// without its settings, so nothing is saved unless this session sees the same.
    expected: Option<Values>,
}

trait Driver {
    /// Writes, then reads. Nothing when the driver has no profile of the executable.
    fn run(&self, request: &Request) -> Result<Option<Values>>;
}

struct Nvidia;

const INCOMPLETE: &str = "incomplete-settings";

fn incomplete() -> Error {
    coded(INCOMPLETE, "incomplete settings")
}

impl Driver for Nvidia {
    fn run(&self, request: &Request) -> Result<Option<Values>> {
        Session::with(|session| {
            let Some(profile) = session.application(request.executable) else { return Ok(None) };
            let read = || -> Values {
                SETTINGS.into_iter().filter_map(|id| Some((id, session.value(profile, id as u32)?))).collect()
            };
            if request.writes.is_empty() {
                return Ok(Some(read()));
            }
            if request.expected.as_ref() != Some(&read()) {
                return Err(incomplete());
            }
            for (setting, value) in &request.writes {
                match value {
                    Some(value) => session.set(profile, *setting as u32, *value)?,
                    None => session.clear(profile, *setting as u32)?,
                }
            }
            session.save()?;
            Ok(Some(read()))
        })
    }
}

/// The card's generation and how many frames DLSS shows per rendered one on it: RTX 40 doubles, RTX 50
/// goes up to six.
fn gpu_generation(name: &str) -> (u32, u32) {
    static SERIES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bRTX\s*([0-9])0[0-9]0\b").unwrap());
    let series = SERIES.captures(name).and_then(|found| found[1].parse::<u32>().ok()).unwrap_or_default();
    let frames = match series {
        5.. => 6,
        4 => 2,
        _ => 1,
    };
    (series * 10, frames)
}

/// Windows numbers a driver 32.0.16.2147 that NVIDIA calls 621.47.
fn driver_version(windows: &str) -> Option<String> {
    let mut parts = windows.rsplit('.');
    let last = parts.next()?;
    let digits = format!("{}{last}", parts.next()?);
    let digits = digits.get(digits.len().checked_sub(5)?..)?;
    digits.bytes().all(|byte| byte.is_ascii_digit()).then(|| format!("{}.{}", &digits[..3], &digits[3..]))
}

fn describe(values: &Values) -> DriverChoices {
    let value = |setting| values.get(&setting).map_or(0, |found| found.value);
    let own = |setting| values.get(&setting).is_some_and(|found| found.is_own());
    let model = if !own(SrOverride) && !own(SrPreset) {
        DlssModel::Inherit
    } else if value(SrOverride) != 1 {
        DlssModel::Game
    } else if value(SrPreset) == LATEST {
        DlssModel::Latest
    } else {
        let preset = value(SrPreset);
        PRESETS.iter().find(|item| item.1 == preset).map_or(DlssModel::Custom, |item| item.0)
    };
    let quality = if own(SrMode) {
        let mode = value(SrMode);
        QUALITIES.iter().find(|item| item.1 == mode).map_or(DlssQuality::Custom, |item| item.0)
    } else {
        DlssQuality::Inherit
    };
    let (mode, count) = (value(FgMode), value(FgCount));
    let shown = count.saturating_add(1);
    let frames = if !own(FgCount) && !own(FgMode) {
        DlssFrames::Inherit
    } else {
        match mode {
            FRAMES_DYNAMIC => DlssFrames::Dynamic,
            0 if count == 0 => DlssFrames::Game,
            0 if shown <= 6 => DlssFrames::Fixed(shown),
            _ => DlssFrames::Custom,
        }
    };
    let global_model = || match value(SrPreset) {
        _ if value(SrOverride) != 1 => GlobalModel::Game,
        0 => GlobalModel::Game,
        LATEST => GlobalModel::Latest,
        preset => char::from_u32(64 + preset).map_or(GlobalModel::Game, GlobalModel::Preset),
    };
    let global_frames = || match (mode, count) {
        (FRAMES_DYNAMIC, _) => DlssFrames::Dynamic,
        (_, 0) => DlssFrames::Game,
        _ => DlssFrames::Fixed(shown),
    };
    DriverChoices {
        model,
        quality,
        frames,
        global: GlobalChoices {
            model: (model == DlssModel::Inherit).then(global_model),
            frames: (frames == DlssFrames::Inherit).then(global_frames),
        },
    }
}

/// The settings a choice writes; one without a value is removed, which hands it back to the global profile.
fn changes(change: &DriverChange, max_frames: u32) -> Result<Vec<(Setting, Option<u32>)>> {
    let mut writes = Vec::new();
    let mut put = |settings: &[Setting], value: Option<u32>| writes.extend(settings.iter().map(|id| (*id, value)));
    if let Some(model) = change.model {
        let preset = match model {
            DlssModel::Inherit | DlssModel::Game => None,
            DlssModel::Latest => Some(LATEST),
            DlssModel::Custom => bail!("Invalid DLSS model"),
            preset => PRESETS.iter().find(|item| item.0 == preset).map(|item| item.1),
        };
        if let Some(preset) = preset {
            put(&[SrOverride, RrOverride], Some(1));
            put(&[SrPreset], Some(preset));
            // Ray reconstruction has presets of its own; it only ever follows to the latest.
            put(&[RrPreset], Some(LATEST));
        } else {
            put(&[SrOverride, SrPreset, RrOverride, RrPreset], (model == DlssModel::Game).then_some(0));
        }
    }
    if let Some(quality) = change.quality {
        ensure!(quality != DlssQuality::Custom, "Invalid DLSS quality");
        put(&[SrMode, RrMode], QUALITIES.iter().find(|item| item.0 == quality).map(|item| item.1));
    }
    if let Some(frames) = change.frames {
        // Older games ship a frame generation DLL without the higher multipliers, so the driver's newer
        // one is used with them.
        match frames {
            DlssFrames::Inherit => put(&[FgOverride, SlOverride, FgMode, FgCount, FgTarget], None),
            DlssFrames::Game => {
                put(&[FgMode, FgCount, FgTarget], Some(0));
                put(&[FgOverride, SlOverride], None);
            }
            DlssFrames::Dynamic if max_frames >= 3 => {
                put(&[FgOverride, SlOverride], Some(1));
                put(&[FgMode], Some(FRAMES_DYNAMIC));
                put(&[FgCount], Some(0));
                put(&[FgTarget], Some(TARGET_REFRESH_RATE));
            }
            DlssFrames::Fixed(shown) if (2..=6).contains(&shown) && shown <= max_frames => {
                put(&[FgOverride, SlOverride], Some(1));
                put(&[FgMode, FgTarget], Some(0));
                put(&[FgCount], Some(shown - 1));
            }
            _ => bail!("Unsupported frame generation multiplier"),
        }
    }
    ensure!(!writes.is_empty(), "No driver setting to change");
    Ok(writes)
}

fn present(card: &Adapter, values: Option<&Values>) -> DriverState {
    let (series, max_frames) = gpu_generation(&card.name);
    DriverState {
        supported: true,
        gpu: Some(card.name.clone()),
        driver: card.driver_version.as_deref().and_then(driver_version),
        series,
        max_frames,
        profile: values.map(describe),
    }
}

/// One session in several hundred reports success and holds no setting at all, not even the global ones.
fn load(driver: &impl Driver, executable: &str) -> Result<Option<Values>> {
    let read = || driver.run(&Request { executable, writes: Vec::new(), expected: None });
    let values = read()?;
    if values.as_ref().is_some_and(Values::is_empty) { read() } else { Ok(values) }
}

fn write_with(driver: &impl Driver, card: &Adapter, executable: &str, change: &DriverChange) -> Result<DriverState> {
    let max_frames = gpu_generation(&card.name).1;
    let attempt = || {
        let expected = load(driver, executable)?.context("No driver profile")?;
        let writes = changes(change, max_frames)?;
        driver.run(&Request { executable, writes, expected: Some(expected) })
    };
    let values = match attempt() {
        Err(error) if error_code(&error) == Some(INCOMPLETE) => attempt()?,
        values => values?,
    };
    let next = present(card, values.as_ref());
    let kept = next.profile.as_ref().context("No driver profile")?;
    fn verify<T: PartialEq + std::fmt::Debug>(name: &str, asked: Option<T>, inherit: T, kept: T) -> Result<()> {
        match asked {
            Some(asked) if asked != inherit && asked != kept => bail!("The driver kept {name}={kept:?}"),
            _ => Ok(()),
        }
    }
    verify("model", change.model, DlssModel::Inherit, kept.model)?;
    verify("quality", change.quality, DlssQuality::Inherit, kept.quality)?;
    verify("frames", change.frames, DlssFrames::Inherit, kept.frames)?;
    Ok(next)
}

fn nvidia_card() -> Result<Option<Adapter>> {
    let cards = adapters();
    ensure!(!cards.is_empty(), "No graphics card found");
    Ok(cards.into_iter().find(|card| card.vendor_id == NVIDIA))
}

/// `executable` is a program the driver's profile of the game names.
pub fn read(executable: &str) -> Result<DriverState> {
    match nvidia_card()? {
        Some(card) => Ok(present(&card, load(&Nvidia, executable)?.as_ref())),
        None => Ok(DriverState { max_frames: 1, ..Default::default() }),
    }
}

/// Writes and reads back from the driver: a value it did not keep is an error.
pub fn write(executable: &str, change: &DriverChange) -> Result<DriverState> {
    write_with(&Nvidia, &nvidia_card()?.context("No NVIDIA card")?, executable, change)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// The driver as a session sees it: a game's profile over the global one.
    #[derive(Default)]
    struct Fake {
        own: RefCell<BTreeMap<Setting, u32>>,
        global: BTreeMap<Setting, u32>,
        refuse: Option<Setting>,
        /// Sessions that come up without their settings, counted from 1.
        empty: Vec<u32>,
        sessions: Cell<u32>,
        saves: Cell<u32>,
    }

    impl Driver for Fake {
        fn run(&self, request: &Request) -> Result<Option<Values>> {
            self.sessions.set(self.sessions.get() + 1);
            let blank = self.empty.contains(&self.sessions.get());
            let read = || {
                let mut values = Values::new();
                for (location, stored) in [(1, &self.global), (0, &*self.own.borrow())] {
                    values.extend(stored.iter().map(|(id, value)| (*id, Stored { location, value: *value })));
                }
                if blank { Values::new() } else { values }
            };
            if !request.writes.is_empty() {
                if request.expected.as_ref() != Some(&read()) {
                    return Err(incomplete());
                }
                self.saves.set(self.saves.get() + 1);
                for (setting, value) in request.writes.iter().filter(|item| Some(item.0) != self.refuse) {
                    match value {
                        Some(value) => self.own.borrow_mut().insert(*setting, *value),
                        None => self.own.borrow_mut().remove(setting),
                    };
                }
            }
            Ok(Some(read()))
        }
    }

    fn card(name: &str) -> Adapter {
        Adapter { name: name.into(), vendor_id: NVIDIA, driver_version: Some("32.0.16.2147".into()), ..Default::default() }
    }

    fn global() -> BTreeMap<Setting, u32> {
        BTreeMap::from([(SrOverride, 1), (SrPreset, 12)])
    }

    #[test]
    fn every_choice_reads_back_as_itself_and_inheriting_leaves_nothing_behind() {
        let (driver, card) = (Fake { global: global(), ..Default::default() }, card("NVIDIA GeForce RTX 5080"));
        let first = present(&card, load(&driver, "Endfield.exe").unwrap().as_ref());
        assert_eq!((first.driver.as_deref(), first.max_frames, first.series), (Some("621.47"), 6, 50));
        let first = first.profile.unwrap();
        assert_eq!((first.model, first.global.model), (DlssModel::Inherit, Some(GlobalModel::Preset('L'))));
        let write = |change: DriverChange| write_with(&driver, &card, "Endfield.exe", &change).unwrap().profile.unwrap();
        use {DlssFrames as F, DlssModel as M, DlssQuality as Q};
        for model in [M::Latest, M::K, M::L, M::M, M::Game, M::Inherit] {
            assert_eq!(write(DriverChange { model: Some(model), ..Default::default() }).model, model);
        }
        for quality in [Q::Dlaa, Q::Quality, Q::Balanced, Q::Performance, Q::Ultra, Q::Game, Q::Inherit] {
            assert_eq!(write(DriverChange { quality: Some(quality), ..Default::default() }).quality, quality);
        }
        for frames in (2..=6).map(F::Fixed).chain([F::Dynamic, F::Game, F::Inherit]) {
            assert_eq!(write(DriverChange { frames: Some(frames), ..Default::default() }).frames, frames);
        }
        assert!(driver.own.borrow().is_empty());
    }

    #[test]
    fn a_multiplier_the_card_cannot_do_and_a_value_the_driver_dropped_are_errors() {
        assert_eq!(gpu_generation("NVIDIA GeForce RTX 4070 Ti"), (40, 2));
        assert_eq!(gpu_generation("NVIDIA GeForce RTX 3080"), (30, 1));
        assert_eq!(gpu_generation("AMD Radeon RX 9070"), (0, 1));
        assert_eq!(driver_version("32.0.15.9186").as_deref(), Some("591.86"));
        let older = Fake::default();
        let frames = DriverChange { frames: Some(DlssFrames::Fixed(4)), ..Default::default() };
        assert!(write_with(&older, &card("NVIDIA GeForce RTX 4070 Ti"), "x", &frames).is_err());
        assert!(older.own.borrow().is_empty());
        let stubborn = Fake { refuse: Some(SrPreset), ..Default::default() };
        let latest = DriverChange { model: Some(DlssModel::Latest), ..Default::default() };
        assert!(write_with(&stubborn, &card("NVIDIA GeForce RTX 5080"), "x", &latest).is_err());
    }

    #[test]
    fn a_session_that_comes_up_empty_is_read_again_and_never_saved() {
        let card = card("NVIDIA GeForce RTX 5080");
        let change = DriverChange { model: Some(DlssModel::K), ..Default::default() };
        let first = Fake { global: global(), empty: vec![1], ..Default::default() };
        assert_eq!(load(&first, "x").unwrap().unwrap().len(), 2);
        // The second session is the one that would save.
        let second = Fake { global: global(), empty: vec![2], ..Default::default() };
        assert_eq!(write_with(&second, &card, "x", &change).unwrap().profile.unwrap().model, DlssModel::K);
        assert_eq!(second.saves.get(), 1);
        let never = Fake { global: global(), empty: vec![2, 4], ..Default::default() };
        assert!(write_with(&never, &card, "x", &change).is_err());
        assert_eq!((never.saves.get(), never.own.borrow().len()), (0, 0));
    }

    /// Reads the driver of this computer and changes nothing.
    #[test]
    #[ignore = "asks the real driver"]
    fn the_real_driver_answers() {
        for executable in ["Endfield.exe", "Wuthering Waves.exe", "no such game.exe"] {
            println!("{executable}: {:#?}", load(&Nvidia, executable).unwrap().as_ref().map(describe));
        }
    }
}
