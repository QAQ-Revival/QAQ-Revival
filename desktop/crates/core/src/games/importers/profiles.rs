//! What is particular to each importer: the file in its Core that states the version, the programs of its game, the
//! values its `d3dx.ini` has to hold and how the game wants to be started.

use std::fs;

use regex::Regex;

use crate::{
    games::{
        definitions::{ENDFIELD, GENSHIN_IMPACT, STAR_RAIL, WUTHERING_WAVES, ZENLESS_ZONE_ZERO},
        importer_launch::{IniValue, StartRequest, StartWay},
    },
    install::mi_forks::RuntimeBackend,
    prelude::*,
};

/// What a start is made from.
#[derive(Clone, Copy, Debug)]
pub struct StartOptions<'a> {
    pub program: &'a Path,
    /// The user's own words for the game.
    pub args: &'a [String],
    /// The launcher program Endfield insists on.
    pub parent: Option<&'a Path>,
    /// The runtime's on disk: only the DX11 one needs Endfield on DX11.
    pub backend: RuntimeBackend,
    /// The texture pack picked for Wuthering Waves, empty for the best one.
    pub resource_tier: &'a str,
}

/// The program that gets the runtime, and how it is started. The importer's folder is filled in later.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartPlan {
    pub target: String,
    pub request: StartRequest,
}

/// Switches of `[Rendering]` in `d3dx.ini`.
#[derive(Clone, Copy, Debug)]
struct Rendering {
    textures: bool,
    regions: bool,
    /// Left as it is when the importer does not ask for it.
    implicit_index_buffers: Option<bool>,
    resize: bool,
}

pub struct Profile {
    /// Relative to the importer's folder.
    pub core_script: &'static str,
    pub programs: &'static [&'static str],
    rendering: Rendering,
    /// Nothing when the game is not complete.
    pub start: fn(&StartOptions) -> Option<StartPlan>,
}

impl Profile {
    /// The values the runtime cannot do without.
    pub fn values(&self) -> Vec<IniValue> {
        let Rendering { textures, regions, implicit_index_buffers, resize } = self.rendering;
        let values = [
            ("texture_hash", Some(textures)),
            ("track_texture_updates", Some(textures)),
            ("track_region_hashes", Some(regions)),
            ("track_implicit_index_buffers", implicit_index_buffers),
            ("allow_buffer_resize", Some(resize)),
        ];
        let set = values.into_iter().filter_map(|(key, value)| Some((key, value?)));
        set.map(|(key, on)| ("Rendering", key, u8::from(on).to_string())).collect()
    }
}

/// For a `d3dx.ini` fresh from its package. The packages for Mod authors leave shader hunting on, which writes over
/// the picture, and beep at every warning. Later changes to these are the user's.
pub fn defaults() -> Vec<IniValue> {
    vec![
        ("Hunting", "hunting", "0".into()),
        ("Logging", "show_warnings", "0".into()),
        ("Input", "toggle_input", "ctrl alt shift VK_END".into()),
    ]
}

static PROFILES: [(&str, Profile); 5] = [
    (
        ENDFIELD,
        Profile {
            core_script: "Core/EFMI/main.ini",
            programs: &["Endfield.exe"],
            rendering: Rendering { textures: false, regions: true, implicit_index_buffers: Some(true), resize: false },
            start: endfield,
        },
    ),
    (
        WUTHERING_WAVES,
        Profile {
            core_script: "Core/WWMI/WuWa-Model-Importer.ini",
            programs: &["Wuthering Waves.exe", WUWA_CLIENT],
            rendering: Rendering { textures: true, regions: false, implicit_index_buffers: None, resize: true },
            start: wuthering_waves,
        },
    ),
    (
        GENSHIN_IMPACT,
        Profile {
            core_script: "Core/GIMI/main.ini",
            programs: &["YuanShen.exe", "GenshinImpact.exe"],
            rendering: Rendering { textures: false, regions: false, implicit_index_buffers: None, resize: true },
            start: genshin,
        },
    ),
    (
        STAR_RAIL,
        Profile {
            core_script: "Core/SRMI/main.ini",
            programs: &["StarRail.exe"],
            rendering: Rendering { textures: false, regions: false, implicit_index_buffers: Some(true), resize: true },
            start: hoyoverse,
        },
    ),
    (
        ZENLESS_ZONE_ZERO,
        Profile {
            core_script: "Core/ZZMI/main.ini",
            programs: &["ZenlessZoneZero.exe", "ZenlessZoneZeroBeta.exe"],
            rendering: Rendering { textures: false, regions: false, implicit_index_buffers: None, resize: true },
            start: hoyoverse,
        },
    ),
];

pub fn profile(game_id: &str) -> Option<&'static Profile> {
    PROFILES.iter().find(|(id, _)| *id == game_id).map(|(_, profile)| profile)
}

/// The user's words without those that pick a renderer: they give way to the one the runtime on disk needs.
pub fn without_renderer(args: &[String]) -> Vec<String> {
    let picks = |word: &str| {
        let word = word.to_ascii_lowercase();
        let name = word.trim_start_matches(['-', '/']);
        matches!(word.len() - name.len(), 1 | 2)
            && matches!(
                name.strip_prefix("force-").unwrap_or(name),
                "d3d11" | "d3d12" | "vulkan" | "dx11" | "dx12"
            )
            && !matches!(name, "force-dx11" | "force-dx12")
    };
    args.iter().filter(|word| !picks(word)).cloned().collect()
}

fn itself(options: &StartOptions, args: Vec<String>) -> Option<StartPlan> {
    let target = options.program.file_name()?.to_string_lossy().into_owned();
    let request = StartRequest { program: options.program.into(), args, ..Default::default() };
    Some(StartPlan { target, request })
}

fn endfield(options: &StartOptions) -> Option<StartPlan> {
    let mut args = without_renderer(options.args);
    if options.backend == RuntimeBackend::Dx11 {
        args.insert(0, "-force-d3d11".into());
    }
    let mut plan = itself(options, args)?;
    plan.request.parent = options.parent.map(Path::to_path_buf);
    Some(plan)
}

/// Epic's builds cannot log in unless they start from the folder of its launcher.
fn epic_folder(program: &Path) -> Option<PathBuf> {
    let own = program.parent()?;
    let folder = own.parent()?.parent()?;
    let named = || {
        let text = fs::read(own.join("config.ini")).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).ok()?;
        Regex::new(r"(?im)^[^=\r\n]+=.*epic").ok()?.is_match(&text).then_some(())
    };
    (folder.join("launcher_epic.exe").is_file() || named().is_some()).then(|| folder.to_path_buf())
}

fn hoyoverse(options: &StartOptions) -> Option<StartPlan> {
    let mut plan = itself(options, options.args.to_vec())?;
    plan.request.hook = true;
    plan.request.folder = epic_folder(options.program);
    Some(plan)
}

fn genshin(options: &StartOptions) -> Option<StartPlan> {
    let mut plan = hoyoverse(options)?;
    plan.request.start = Some(StartWay::Shell);
    Some(plan)
}

/// Folders of `Client/Content`, best first. The game crashes on one that is not installed.
pub const WUWA_TIERS: [&str; 3] = ["uhd", "hd", "sd"];
const WUWA_CLIENT: &str = "Client-Win64-Shipping.exe";

/// The folder with `Wuthering Waves.exe`, for any program of the game.
pub fn wuwa_root(program: &Path) -> Option<PathBuf> {
    let folders = program.ancestors().skip(1).take(6);
    folders.into_iter().find(|folder| folder.join("Wuthering Waves.exe").is_file()).map(Path::to_path_buf)
}

fn wuthering_waves(options: &StartOptions) -> Option<StartPlan> {
    let root = wuwa_root(options.program)?;
    let client = root.join(r"Client\Binaries\Win64").join(WUWA_CLIENT);
    if !client.is_file() {
        return None;
    }
    let installed = |tier: &&str| root.join(r"Client\Content").join(tier.to_uppercase()).is_dir();
    let tiers: Vec<&str> = WUWA_TIERS.into_iter().filter(installed).collect();
    let tier = tiers.iter().find(|tier| **tier == options.resource_tier).or(tiers.first());
    let mut args = without_renderer(options.args);
    args.push("-dx11".into());
    let chosen = |word: &String| {
        let word = word.to_ascii_lowercase();
        word == "-krqlv" || word.starts_with("-krqlv=")
    };
    if let Some(tier) = tier
        && !args.iter().any(chosen)
    {
        args.push(format!("-krqlv={tier}"));
    }
    // The wrapper avoids crashes on laptops with two GPUs and in the Steam build, but takes no words of the user's.
    let request = if options.args.is_empty() {
        let (program, process) = (root.join("Wuthering Waves.exe"), Some(WUWA_CLIENT.into()));
        StartRequest { program, process, args, ..Default::default() }
    } else {
        StartRequest { program: client, args, ..Default::default() }
    };
    Some(StartPlan { target: WUWA_CLIENT.into(), request })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::games::test_files::write;

    fn options(program: &Path) -> StartOptions<'_> {
        StartOptions { program, args: &[], parent: None, backend: RuntimeBackend::Dx11, resource_tier: "" }
    }

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn endfield_runs_on_the_renderer_of_its_runtime() {
        let (program, args) = (Path::new(r"C:\Endfield.exe"), words("-force-vulkan -x"));
        let start = profile(ENDFIELD).unwrap().start;
        let given = StartOptions { args: &args, parent: Some(Path::new("Games.exe")), ..options(program) };
        let plan = start(&given).unwrap();
        assert_eq!((plan.target.as_str(), plan.request.args), ("Endfield.exe", words("-force-d3d11 -x")));
        assert_eq!(plan.request.parent.as_deref(), Some(Path::new("Games.exe")));
        let vulkan = StartOptions { args: &words("-force-d3d11"), backend: RuntimeBackend::Vulkan, ..options(program) };
        assert!(start(&vulkan).unwrap().request.args.is_empty());
    }

    #[test]
    fn wuthering_waves_starts_its_client_with_an_installed_texture_pack() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let start = profile(WUTHERING_WAVES).unwrap().start;
        let wrapper = write(root, "Wuthering Waves.exe", "");
        assert_eq!(start(&options(&wrapper)), None, "without its client there is nothing to start");
        let client = write(root, "Client/Binaries/Win64/Client-Win64-Shipping.exe", "");
        for tier in ["HD", "UHD"] {
            fs::create_dir_all(root.join("Client/Content").join(tier)).unwrap();
        }
        let plan = start(&options(&wrapper)).unwrap();
        assert_eq!((plan.target.as_str(), plan.request.process.as_deref()), (WUWA_CLIENT, Some(WUWA_CLIENT)));
        assert_eq!((plan.request.program, plan.request.args), (wrapper.clone(), words("-dx11 -krqlv=uhd")));
        let args = words("-SkipSplash -dx12");
        let own = start(&StartOptions { args: &args, resource_tier: "hd", ..options(&client) }).unwrap();
        assert_eq!((own.request.program, own.request.process), (client, None));
        assert_eq!(own.request.args, words("-SkipSplash -dx11 -krqlv=hd"));
        let missing = start(&StartOptions { resource_tier: "sd", ..options(&wrapper) }).unwrap();
        assert!(missing.request.args.contains(&"-krqlv=uhd".into()), "never a pack that is not installed");
    }

    #[test]
    fn hoyoverse_games_are_hooked_and_epics_start_from_its_folder() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("epic/Games/Star Rail/StarRail.exe");
        let start = |id: &str| (profile(id).unwrap().start)(&options(&program)).unwrap().request;
        let genshin = start(GENSHIN_IMPACT);
        assert_eq!((genshin.hook, genshin.start, genshin.folder), (true, Some(StartWay::Shell), None));
        let launcher = write(folder.path(), "epic/launcher_epic.exe", "");
        assert_eq!(start(STAR_RAIL).folder.as_deref(), launcher.parent());
        assert_eq!(start(STAR_RAIL).start, None);
    }
}
