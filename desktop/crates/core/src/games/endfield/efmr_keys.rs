//! Every key of EFMR on one page: the runtime's own shortcuts, the free camera and the keys that Mods
//! declare, with the conflicts between them and who gets the key.
//!
//! A running game reports its bindings and what each lost to. Without one the scripts on disk give an
//! estimate that follows the runtime's rules in `native/efmr/src`: `vulkan/frame/frame.cpp` for reload
//! and capture, `uid/hud.cpp`, `script/mods_shortcut.cpp` and `game/squad_shortcut.cpp` for their
//! shortcuts, `Scripts::uses_single_key` for the keys scripts and menus claim, `claim` in
//! `game/camera.cpp`, and `script/virtual_key.cpp` with `follow_pad_layout` for controllers.

use std::collections::{BTreeMap, HashMap};

use super::{
    control_pipe::{Control, ControlError},
    controls::KeyTrigger,
    efmr_camera_pad::{CameraPad, PadField},
    efmr_control,
    efmr_control_list::ScriptKey,
    efmr_key_files::{self, Script},
    efmr_shortcuts::Shortcut,
    native_camera::{self, CameraAction, CameraFeature, CameraKeys},
    native_settings::{self, NativeOptions, OptionField},
};
use crate::{characters::shelves, prelude::*, support::js};

/// Controller buttons by their place, as PlayStation, Xbox and Switch name them.
#[rustfmt::skip]
const PAD_PLACES: [[Option<&str>; 3]; 20] = [
    [Some("ps_square"), Some("xb_x"), Some("ns_y")],
    [Some("ps_cross"), Some("xb_a"), Some("ns_b")],
    [Some("ps_circle"), Some("xb_b"), Some("ns_a")],
    [Some("ps_triangle"), Some("xb_y"), Some("ns_x")],
    [Some("ps_l1"), Some("xb_left_shoulder"), Some("ns_l")],
    [Some("ps_r1"), Some("xb_right_shoulder"), Some("ns_r")],
    [Some("ps_l2"), Some("xb_left_trigger"), Some("ns_zl")],
    [Some("ps_r2"), Some("xb_right_trigger"), Some("ns_zr")],
    [Some("ps_create"), Some("xb_back"), Some("ns_minus")],
    [Some("ps_options"), Some("xb_start"), Some("ns_plus")],
    [Some("ps_l3"), Some("xb_left_thumb"), Some("ns_left_stick")],
    [Some("ps_r3"), Some("xb_right_thumb"), Some("ns_right_stick")],
    [Some("ps_ps"), Some("xb_guide"), Some("ns_home")],
    [Some("ps_touchpad"), None, None],
    [Some("ps_mute"), None, None],
    [None, None, Some("ns_capture")],
    [Some("ps_dpad_up"), Some("xb_dpad_up"), Some("ns_dpad_up")],
    [Some("ps_dpad_down"), Some("xb_dpad_down"), Some("ns_dpad_down")],
    [Some("ps_dpad_left"), Some("xb_dpad_left"), Some("ns_dpad_left")],
    [Some("ps_dpad_right"), Some("xb_dpad_right"), Some("ns_dpad_right")],
];
const FAMILIES: usize = 3;
const MODIFIERS: usize = 3;

/// The place of a button and the family that names it.
fn pad_place(token: &str) -> Option<(usize, usize)> {
    let name = if token == "ps_share" { "ps_create" } else { token };
    PAD_PLACES.iter().enumerate().find_map(|(place, names)| {
        names.iter().position(|known| *known == Some(name)).map(|family| (place, family))
    })
}

fn tokens(chord: &str) -> Vec<String> {
    let lower = chord.to_lowercase();
    lower.split_whitespace().map(|token| token.strip_prefix("vk_").unwrap_or(token).to_owned()).collect()
}

/// A key without the `no_` that forbids it.
fn bare(token: &str) -> &str {
    token.strip_prefix("no_").unwrap_or(token)
}

/// `ctrl`, `shift` and `alt` by number.
fn modifier(token: &str) -> Option<usize> {
    match token {
        "ctrl" | "control" => Some(0),
        "shift" => Some(1),
        "alt" | "menu" => Some(2),
        _ => None,
    }
}

/// A family that a binding never names follows its PlayStation names by place, else its Xbox names,
/// else those of the Switch. A chord with a button that has no counterpart is not carried over.
fn follow_pad_layout(chords: &[String]) -> Vec<String> {
    let mut named = [false; FAMILIES];
    for chord in chords {
        for (_, family) in tokens(chord).iter().filter_map(|token| pad_place(bare(token))) {
            named[family] = true;
        }
    }
    let mut output = chords.to_vec();
    let Some(from) = named.iter().position(|named| *named) else { return output };
    for family in (0..FAMILIES).filter(|family| !named[*family]) {
        for chord in chords {
            let mut mapped = false;
            let copy: Option<Vec<String>> = tokens(chord)
                .into_iter()
                .map(|token| match pad_place(bare(&token)) {
                    Some((place, owner)) if owner == from => {
                        mapped = true;
                        let forbidden = if token.starts_with("no_") { "no_" } else { "" };
                        PAD_PLACES[place][family].map(|name| format!("{forbidden}{name}"))
                    }
                    _ => Some(token),
                })
                .collect();
            if let Some(copy) = copy.filter(|_| mapped).map(|copy| copy.join(" "))
                && !output.contains(&copy)
            {
                output.push(copy);
            }
        }
    }
    output
}

/// A binding's chords for the keyboard and for each family of controllers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct KeyLayout {
    pub keyboard: Vec<String>,
    pub ps: Vec<String>,
    pub xb: Vec<String>,
    pub ns: Vec<String>,
}

impl KeyLayout {
    fn new(chords: &[String]) -> Self {
        let mut layout = Self::default();
        for chord in follow_pad_layout(chords) {
            let family = tokens(&chord).iter().find_map(|token| pad_place(bare(token))).map(|place| place.1);
            match family {
                None => &mut layout.keyboard,
                Some(0) => &mut layout.ps,
                Some(1) => &mut layout.xb,
                Some(_) => &mut layout.ns,
            }
            .push(chord);
        }
        layout
    }

    pub fn all(&self) -> impl Iterator<Item = &String> {
        self.keyboard.iter().chain(&self.ps).chain(&self.xb).chain(&self.ns)
    }
}

/// What a chord needs to be pressed.
#[derive(Debug, Default)]
struct ChordShape {
    /// Whether a modifier must be held or must not be. Nothing when it does not matter.
    modifiers: [Option<bool>; MODIFIERS],
    keys: Vec<String>,
    excluded: Vec<String>,
}

impl ChordShape {
    fn new(chord: &str) -> Self {
        let mut shape = Self::default();
        for token in tokens(chord) {
            if token == "no_modifiers" {
                for modifier in &mut shape.modifiers {
                    modifier.get_or_insert(false);
                }
            } else if let Some(modifier) = modifier(bare(&token)) {
                shape.modifiers[modifier] = Some(!token.starts_with("no_"));
            } else if let Some(key) = token.strip_prefix("no_") {
                shape.excluded.push(key.to_owned());
            } else {
                shape.keys.push(token);
            }
        }
        shape
    }

    /// Whether nothing one chord needs is forbidden by the other.
    fn is_compatible(&self, other: &Self) -> bool {
        let shares = |left: &[String], right: &[String]| left.iter().any(|key| right.contains(key));
        !shares(&self.excluded, &other.keys)
            && !shares(&other.excluded, &self.keys)
            && self.modifiers.iter().zip(&other.modifiers).all(|(left, right)| left.is_none() || right.is_none() || left == right)
    }
}

/// Whether a chord is that key alone, so that it claims the key.
fn is_single_key(chord: &str, key: &str) -> bool {
    let tokens = tokens(chord);
    tokens.iter().any(|token| token == key) && tokens.iter().all(|token| token == key || token.starts_with("no_"))
}

/// Shortcuts of the runtime itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameworkAction {
    Reload,
    HudKey,
    /// Escape closes what the HUD shortcut opened.
    HudEscape,
    ModsKey,
    OutlineKey,
    Capture,
    Skip,
}

impl FrameworkAction {
    /// The name in ids and of its texts below `settings.efmrKeys.actions` and `.hints`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Reload => "reload",
            Self::HudKey => "hud_key",
            Self::HudEscape => "hud_escape",
            Self::ModsKey => "mods_key",
            Self::OutlineKey => "outline_key",
            Self::Capture => "capture",
            Self::Skip => "skip",
        }
    }

    const fn of(shortcut: Shortcut) -> Self {
        match shortcut {
            Shortcut::ReloadKey => Self::Reload,
            Shortcut::HudKey => Self::HudKey,
            Shortcut::ModsKey => Self::ModsKey,
            Shortcut::OutlineKey => Self::OutlineKey,
            Shortcut::CaptureKey => Self::Capture,
            Shortcut::SkipKey => Self::Skip,
        }
    }
}

/// The Mod, or the runtime's library, a key comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct KeyGroup {
    pub id: String,
    pub title: String,
    /// It is the library in `Core\EFMI`.
    pub core: bool,
}

/// How a script key stands in the running game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ScriptState {
    pub current: Option<u32>,
    pub steps: Option<u32>,
    pub on: bool,
}

/// How a menu stands in the running game. A closed or inactive menu still keeps its keys.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MenuState {
    pub active: bool,
    pub open: bool,
    pub page: Option<i64>,
    /// Whether this binding works now.
    pub enabled: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ModKeyKind {
    Script {
        trigger: KeyTrigger,
        /// The chords among the row's that step a cycle back.
        back: Vec<String>,
        state: Option<ScriptState>,
    },
    Menu {
        /// The name of its text below `settings.efmrKeys.menuEvents`.
        event: String,
        /// The page a shortcut opens.
        page: Option<String>,
        /// How far a key moves a panel.
        step: Option<(f64, f64)>,
        state: Option<MenuState>,
    },
}

/// Who a row belongs to.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum KeySubject {
    Framework {
        action: FrameworkAction,
        /// What the key switched stays so after a restart.
        persists: bool,
    },
    Camera {
        action: CameraAction,
        feature: Option<CameraFeature>,
    },
    /// Switches the camera's gamepad chord on and off.
    PadSwitch,
    Pad {
        field: PadField,
        /// The running game does not tell its bindings, but it is known to use the first ones.
        legacy: bool,
    },
    Mod {
        group: KeyGroup,
        /// Relative to EFMR's folder.
        file: Option<String>,
        /// The section's name without its kind.
        label: String,
        key: ModKeyKind,
    },
}

/// The sections of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum KeySource {
    Framework,
    Camera,
    Mod,
}

/// How a row is changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum KeyEdit {
    Option {
        shortcut: Shortcut,
        /// The runtime takes any key, not only the quick choices.
        extended: bool,
        value: String,
    },
    Camera {
        action: CameraAction,
        /// The only keys offered, where there is a choice of them.
        choices: Option<&'static [&'static str]>,
        default_key: &'static str,
        value: String,
    },
    PadSwitch { value: String },
    Pad { field: PadField, value: String },
}

impl KeyEdit {
    /// What is saved, whatever the game uses until its next reload.
    pub fn value(&self) -> &str {
        match self {
            Self::Option { value, .. } | Self::Camera { value, .. } | Self::PadSwitch { value } | Self::Pad { value, .. } => value,
        }
    }
}

/// Why a row cannot be changed here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FixedBy {
    /// The installed runtime has no setting for it.
    Runtime,
    /// The camera of the installed runtime uses the first gamepad layout.
    Game,
}

impl FixedBy {
    /// The name of its text below `settings.efmrKeys.fixed`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Runtime => "runtime",
            Self::Game => "game",
        }
    }
}

/// Why a row presses nothing at the moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Inactive {
    MenuOnly,
    MenuOff,
    HuntingOff,
    OutlineOff,
    CameraOff,
    PadOff,
    /// A group of the camera that is off.
    Dof,
    Path,
}

impl Inactive {
    /// The name of its text below `settings.efmrKeys.inactive`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::MenuOnly => "menuOnly",
            Self::MenuOff => "menuOff",
            Self::HuntingOff => "huntingOff",
            Self::OutlineOff => "outlineOff",
            Self::CameraOff => "cameraOff",
            Self::PadOff => "padOff",
            Self::Dof => "dof",
            Self::Path => "path",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyRow {
    pub id: String,
    pub subject: KeySubject,
    pub chords: Vec<String>,
    pub layout: KeyLayout,
    /// The key or value in effect.
    pub key: Option<String>,
    pub edit: Option<KeyEdit>,
    pub fixed: Option<FixedBy>,
    /// The running game told it, rather than the files on disk.
    pub reported: bool,
    /// The row that has the key instead.
    pub disabled_by: Option<String>,
    /// Nothing while it works.
    pub inactive: Option<Inactive>,
}

impl KeyRow {
    fn new(id: String, subject: KeySubject, chords: Vec<String>) -> Self {
        Self {
            id,
            subject,
            layout: KeyLayout::new(&chords),
            chords,
            key: None,
            edit: None,
            fixed: None,
            reported: false,
            disabled_by: None,
            inactive: None,
        }
    }

    pub fn source(&self) -> KeySource {
        match self.subject {
            KeySubject::Framework { .. } => KeySource::Framework,
            KeySubject::Mod { .. } => KeySource::Mod,
            _ => KeySource::Camera,
        }
    }

    pub fn is_active(&self) -> bool {
        self.inactive.is_none()
    }

    fn is_pad(&self) -> bool {
        matches!(self.subject, KeySubject::Pad { .. } | KeySubject::PadSwitch)
    }

    fn action(&self) -> Option<FrameworkAction> {
        match self.subject {
            KeySubject::Framework { action, .. } => Some(action),
            _ => None,
        }
    }
}

/// A key that more than one row presses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeyConflict {
    pub key: String,
    pub rows: Vec<String>,
    /// Those that lost the key.
    pub disabled: Vec<String>,
    /// Those that all respond.
    pub together: Vec<String>,
}

/// Where the keys of the Mods come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyOrigin {
    /// The running game.
    Game,
    /// The control list of a game whose runtime does not know the page, and the menus on disk.
    List,
    Disk,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EfmrHotkeys {
    pub source: KeyOrigin,
    /// The running game has more controls than fit into its answer.
    pub too_large: bool,
    /// The scripts the running game has loaded, for listing them.
    pub generation: Option<u32>,
    pub options_read_only: bool,
    pub camera_read_only: bool,
    pub camera_exists: bool,
    /// The saved switch that leaves Mods only their menus.
    pub menu_only: bool,
    pub menu_only_supported: bool,
    /// The switch as the running game uses it.
    pub runtime_menu_only: Option<bool>,
    /// Every Mod is hidden in the running game.
    pub hidden: bool,
    pub rows: Vec<KeyRow>,
    pub conflicts: Vec<KeyConflict>,
}

// ---- What the running game reports ----

/// The binding a shortcut lost its key to: another shortcut, a script key or a menu's binding.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(super) struct Winner {
    row: Option<String>,
    key: Option<u32>,
    menu: Option<u32>,
    binding: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ReportedShortcut {
    id: String,
    key: String,
    #[serde(default)]
    disabled_by: Option<Winner>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct ReportedCamera {
    present: bool,
    enabled: bool,
    pad_toggle: Option<bool>,
    dof: bool,
    path: bool,
    pad: Option<BTreeMap<String, String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub(super) struct Binding {
    event: String,
    chords: Vec<String>,
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    page: Option<Value>,
    #[serde(default)]
    dx: Option<f64>,
    #[serde(default)]
    dy: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub(super) struct ReportedMenu {
    #[serde(default)]
    index: u32,
    #[serde(default)]
    file: Option<usize>,
    #[serde(default)]
    scope: String,
    section: String,
    #[serde(default)]
    active: bool,
    #[serde(default)]
    open: bool,
    #[serde(default)]
    page: Option<i64>,
    bindings: Vec<Binding>,
}

/// Every binding of the running game. It is complete, even without any.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct HotkeySnapshot {
    #[serde(default)]
    generation: Option<u32>,
    #[serde(default)]
    hidden: bool,
    menu_only: bool,
    menu: bool,
    #[serde(default)]
    outline: Option<bool>,
    #[serde(default)]
    hunting: Option<bool>,
    #[serde(default)]
    camera: Option<ReportedCamera>,
    files: Vec<String>,
    keys: Vec<ScriptKey>,
    menus: Vec<ReportedMenu>,
    shortcuts: Vec<ReportedShortcut>,
}

// ---- Bindings of Mods ----

#[derive(Clone, Debug, PartialEq)]
struct Origin {
    group: KeyGroup,
    file: Option<String>,
    section: String,
    /// The runtime's number of the key or menu.
    index: u32,
}

#[derive(Clone, Debug, PartialEq)]
struct ScriptBinding {
    origin: Origin,
    trigger: KeyTrigger,
    forward: Vec<String>,
    back: Vec<String>,
    state: Option<ScriptState>,
}

#[derive(Clone, Debug, PartialEq)]
struct MenuBindings {
    origin: Origin,
    bindings: Vec<Binding>,
    state: Option<MenuState>,
}

const MENU_EVENTS: [&str; 10] =
    ["toggle", "primary", "secondary", "hold", "accept", "alternate", "close", "shortcut", "active_shortcut", "move"];

/// The `[Key…]` sections of a script and, in a package, the bindings of its native menus.
fn script_keys(script: &Script, group: &KeyGroup, native: bool, source: &str) -> (Vec<ScriptBinding>, Vec<MenuBindings>) {
    let (mut scripts, mut menus) = (Vec::new(), Vec::new());
    for section in &script.sections {
        let origin = || Origin {
            group: group.clone(),
            file: Some(section.file.clone().unwrap_or_else(|| source.to_owned())),
            section: section.name.clone(),
            index: 0,
        };
        let chords = |name: &str| -> Vec<String> {
            section.values(name).map(|value| value.split_whitespace().collect::<Vec<_>>().join(" ")).collect()
        };
        if section.name.starts_with("key") {
            let trigger = section
                .values("type")
                .filter_map(|value| match value {
                    "hold" => Some(KeyTrigger::Hold),
                    "toggle" => Some(KeyTrigger::Toggle),
                    "cycle" => Some(KeyTrigger::Cycle),
                    _ => None,
                })
                .last()
                .unwrap_or_default();
            let forward = chords("key");
            let back = if trigger == KeyTrigger::Cycle { chords("back") } else { Vec::new() };
            if !forward.is_empty() || !back.is_empty() {
                scripts.push(ScriptBinding { origin: origin(), trigger, forward, back, state: None });
            }
        } else if native && section.name.starts_with("nativemenu") {
            menus.push(MenuBindings { origin: origin(), bindings: menu_bindings(&section.lines), state: None });
        }
    }
    (scripts, menus)
}

fn menu_bindings(lines: &[(String, String)]) -> Vec<Binding> {
    let mut bindings: Vec<Binding> = Vec::new();
    for (event, value) in lines.iter().filter(|line| MENU_EVENTS.contains(&line.0.as_str())) {
        let arguments: Vec<&str> = value.split(',').map(str::trim).collect();
        let shortcut = event.ends_with("shortcut");
        let skipped = if event == "move" { 2 } else { usize::from(shortcut) };
        let chords: Vec<String> =
            arguments.iter().skip(skipped).filter(|chord| !chord.is_empty()).map(|chord| (*chord).to_owned()).collect();
        if chords.is_empty() {
            continue;
        }
        let number = |index: usize| (event == "move").then(|| arguments[index].parse().ok()).flatten();
        bindings.push(Binding {
            event: event.clone(),
            chords,
            enabled: None,
            page: shortcut.then(|| Value::from(arguments[0])),
            dx: number(0),
            dy: number(1),
        });
    }
    let button = |event: &str, key: &str| Binding { event: event.into(), chords: vec![key.into()], ..Default::default() };
    if lines.iter().any(|line| line.0 == "opener" || line.0 == "screen_opener") {
        bindings.push(button("open_at", "lbutton"));
    }
    for (event, key) in [("primary", "lbutton"), ("secondary", "rbutton"), ("close", "escape")] {
        if !bindings.iter().any(|binding| binding.event == event) {
            bindings.push(button(event, key));
        }
    }
    bindings
}

/// Names the Mods of one runtime's folder by the paths of their scripts.
#[derive(Clone, Copy)]
struct Groups {
    /// The library has tabs.
    sorted: bool,
}

impl Groups {
    fn of(root: &Path) -> Self {
        Self { sorted: shelves::is_sorted(&root.join("Mods")) }
    }

    /// The character and Mod of a script by its path, also when it has a namespace of its own. The path
    /// keeps the spelling its author gave it, and the tab they are under is left out of the title.
    fn of_file(self, file: &str) -> KeyGroup {
        let parts: Vec<&str> = file.split(['\\', '/']).collect();
        if parts[0].eq_ignore_ascii_case("core") {
            return KeyGroup { id: "core".into(), title: r"Core\EFMI".into(), core: true };
        }
        let in_mods = parts[0].eq_ignore_ascii_case("mods");
        let levels = &parts[usize::from(in_mods)..];
        let depth = if in_mods { shelves::mod_depth(levels, self.sorted) } else { 2 };
        let folders = &levels[..levels.len().saturating_sub(1).min(depth)];
        let title = folders.get(depth - 2..).unwrap_or_default().join(" / ");
        let last = parts[parts.len() - 1];
        KeyGroup {
            id: if folders.is_empty() { file.to_lowercase() } else { folders.join("\\").to_lowercase() },
            title: if title.is_empty() { last.to_owned() } else { title },
            core: false,
        }
    }
}

/// The Mod of each namespace, or nothing for one that several Mods share.
type Namespaces = HashMap<String, Option<KeyGroup>>;

fn disk_keys(root: &Path) -> (Vec<ScriptBinding>, Vec<MenuBindings>, Namespaces) {
    let (mut scripts, mut menus, mut namespaces) = (Vec::new(), Vec::new(), Namespaces::new());
    let groups = Groups::of(root);
    for file in efmr_key_files::key_files(root) {
        let group = groups.of_file(&file.file);
        let scope = file.script.namespace.clone().unwrap_or_else(|| {
            let path = file.file.to_lowercase();
            path.strip_suffix(".efvk").map(|path| format!("{path}.ini")).unwrap_or(path)
        });
        let known = namespaces.entry(scope).or_insert_with(|| Some(group.clone()));
        if known.as_ref().is_none_or(|known| known.id != group.id) {
            *known = None;
        }
        let (keys, panels) = script_keys(&file.script, &group, file.native, &file.file);
        scripts.extend(keys);
        menus.extend(panels);
    }
    (scripts, menus, namespaces)
}

fn origin(
    groups: Groups,
    [section, scope]: [&str; 2],
    index: u32,
    file: Option<&String>,
    namespaces: &Namespaces,
) -> Origin {
    let scope = if scope.is_empty() { section } else { scope };
    let group = if let Some(file) = file {
        groups.of_file(file)
    } else if let Some(Some(group)) = namespaces.get(scope) {
        group.clone()
    } else if ["mods\\", "core\\"].iter().any(|folder| scope.to_lowercase().starts_with(folder)) {
        groups.of_file(scope)
    } else {
        KeyGroup { id: scope.to_owned(), title: scope.to_owned(), core: false }
    };
    Origin { group, file: file.cloned(), section: section.to_owned(), index }
}

fn live_scripts(groups: Groups, keys: &[ScriptKey], files: &[String], namespaces: &Namespaces) -> Vec<ScriptBinding> {
    keys.iter()
        .map(|key| {
            let file = key.file.and_then(|file| files.get(file)).filter(|file| !file.is_empty());
            ScriptBinding {
                origin: origin(groups, [&key.section, &key.scope], key.index, file, namespaces),
                trigger: key.trigger,
                forward: key.keys.clone(),
                back: key.back.clone(),
                state: Some(ScriptState { current: key.current, steps: key.steps, on: key.on }),
            }
        })
        .collect()
}

fn live_menus(groups: Groups, snapshot: &HotkeySnapshot) -> Vec<MenuBindings> {
    let bindings = |menu: &ReportedMenu| {
        let file = menu.file.and_then(|file| snapshot.files.get(file)).filter(|file| !file.is_empty());
        MenuBindings {
            origin: origin(groups, [&menu.section, &menu.scope], menu.index, file, &Namespaces::new()),
            bindings: menu.bindings.clone(),
            state: Some(MenuState { active: menu.active, open: menu.open, page: menu.page, enabled: None }),
        }
    };
    snapshot.menus.iter().map(bindings).collect()
}

// ---- The page ----

/// Everything a page is made from.
#[derive(Default)]
struct Facts {
    options: NativeOptions,
    camera: CameraKeys,
    /// `efmr-hunting.ini` allows captures.
    hunting: bool,
    menu_only: bool,
    scripts: Vec<ScriptBinding>,
    menus: Vec<MenuBindings>,
    snapshot: Option<HotkeySnapshot>,
}

/// Camera buttons are named after Xbox and stand for their place on any controller.
fn pad_chords(field: PadField, value: &str) -> Vec<String> {
    if field.is_stick() || value == "off" {
        return Vec::new();
    }
    let input = |button| match button {
        "lb" => "xb_left_shoulder".to_owned(),
        "rb" => "xb_right_shoulder".to_owned(),
        "lt" => "xb_left_trigger".to_owned(),
        "rt" => "xb_right_trigger".to_owned(),
        "l3" => "xb_left_thumb".to_owned(),
        "r3" => "xb_right_thumb".to_owned(),
        "up" | "down" | "left" | "right" => format!("xb_dpad_{button}"),
        button => format!("xb_{button}"),
    };
    vec![value.split('+').map(input).collect::<Vec<_>>().join(" ")]
}

struct Summary {
    rows: Vec<KeyRow>,
    /// How often an id was wanted. Sections are named within a script, so a Mod can repeat one.
    ids: HashMap<String, usize>,
    /// The rows of the running game's own numbers.
    script_rows: HashMap<u32, String>,
    menu_rows: HashMap<(u32, usize), String>,
    reported: HashMap<String, ReportedShortcut>,
}

impl Summary {
    fn add(&mut self, mut row: KeyRow) -> &KeyRow {
        let base = row.id.clone();
        while self.ids.contains_key(&row.id) {
            let count = self.ids.entry(base.clone()).or_insert(1);
            *count += 1;
            row.id = format!("{base}#{count}");
        }
        self.ids.insert(row.id.clone(), 1);
        self.rows.push(row);
        &self.rows[self.rows.len() - 1]
    }

    /// The row that has the key instead of shortcut `id`. The running game's answer stands also when it
    /// names none; the rest is an estimate.
    fn claimed(&self, id: &str, key: &str) -> Option<String> {
        if let Some(shortcut) = self.reported.get(id) {
            let winner = shortcut.disabled_by.as_ref()?;
            return winner.row.clone().or_else(|| match winner.key {
                Some(key) => self.script_rows.get(&key).cloned(),
                None => self.menu_rows.get(&(winner.menu?, winner.binding?)).cloned(),
            });
        }
        // A reload stays possible beside a Mod with the same key.
        if id == "framework:reload" {
            return None;
        }
        let has_key = |row: &KeyRow| row.key.as_deref() == Some(key);
        let reload = self.rows.iter().find(|row| row.action() == Some(FrameworkAction::Reload) && has_key(row));
        let winner = reload.or_else(|| {
            self.rows.iter().filter(|row| row.is_active()).find(|row| match row.action() {
                None if row.source() == KeySource::Mod => row.chords.iter().any(|chord| is_single_key(chord, key)),
                // Only the same binding again takes a chord with Ctrl.
                Some(FrameworkAction::Capture) => id == "framework:skip" && has_key(row),
                Some(FrameworkAction::HudKey | FrameworkAction::ModsKey | FrameworkAction::OutlineKey) => has_key(row),
                _ => false,
            })
        });
        winner.map(|row| row.id.clone())
    }

    fn add_mods(&mut self, facts: &Facts) {
        let menus_on = facts.snapshot.as_ref().map_or(
            !facts.options.has(OptionField::Menu) || facts.options.is_on(OptionField::Menu),
            |snapshot| snapshot.menu,
        );
        let label = |section: &str, kind: &str| section.strip_prefix(kind).filter(|rest| !rest.is_empty()).unwrap_or(section).to_owned();
        for script in &facts.scripts {
            let origin = &script.origin;
            let mut chords = follow_pad_layout(&script.forward);
            chords.extend(follow_pad_layout(&script.back));
            let subject = KeySubject::Mod {
                group: origin.group.clone(),
                file: origin.file.clone(),
                label: label(&origin.section, "key"),
                key: ModKeyKind::Script { trigger: script.trigger, back: script.back.clone(), state: script.state },
            };
            let mut row = KeyRow::new(format!("mod:{}:{}", origin.group.id, origin.section), subject, chords);
            row.inactive = facts.menu_only.then_some(Inactive::MenuOnly);
            let id = self.add(row).id.clone();
            self.script_rows.insert(origin.index, id);
        }
        for menu in &facts.menus {
            let origin = &menu.origin;
            for (index, binding) in menu.bindings.iter().enumerate() {
                let subject = KeySubject::Mod {
                    group: origin.group.clone(),
                    file: origin.file.clone(),
                    label: label(&origin.section, "nativemenu"),
                    key: ModKeyKind::Menu {
                        event: binding.event.clone(),
                        page: binding.page.as_ref().and_then(page_text),
                        step: binding.dx.zip(binding.dy),
                        state: menu.state.clone().map(|state| MenuState { enabled: binding.enabled, ..state }),
                    },
                };
                let id = format!("menu:{}:{}:{index}", origin.group.id, origin.section);
                let mut row = KeyRow::new(id, subject, binding.chords.clone());
                // A closed menu keeps its keys; only the switch for all menus frees them.
                row.inactive = (!menus_on).then_some(Inactive::MenuOff);
                let id = self.add(row).id.clone();
                self.menu_rows.insert((origin.index, index), id);
            }
        }
    }

    fn add_framework(&mut self, facts: &Facts) {
        let Facts { options, snapshot, .. } = facts;
        let extended = options.shortcut(Shortcut::ReloadKey).is_some()
            || options.read_only && self.reported.contains_key("framework:reload");
        let outline_on =
            snapshot.as_ref().and_then(|snapshot| snapshot.outline).unwrap_or_else(|| options.is_on(OptionField::Outline));
        let hunting_on = snapshot.as_ref().and_then(|snapshot| snapshot.hunting).unwrap_or(facts.hunting);
        for shortcut in [
            Shortcut::ReloadKey,
            Shortcut::HudKey,
            Shortcut::ModsKey,
            Shortcut::OutlineKey,
            Shortcut::CaptureKey,
            Shortcut::SkipKey,
        ] {
            let action = FrameworkAction::of(shortcut);
            let id = format!("framework:{}", action.name());
            let reported = self.reported.get(&id).map(|shortcut| shortcut.key.clone());
            // These had no setting at first, and a game that runs such a version does not report them.
            let once_fixed = shortcut.legacy_choices().is_none();
            let fixed = once_fixed && !extended;
            let captures = shortcut.allows_ctrl();
            if captures && fixed && !hunting_on && reported.is_none() {
                continue;
            }
            let known = if once_fixed && (snapshot.is_some() || fixed) {
                Some(shortcut.default_key())
            } else {
                options.shortcut(shortcut)
            };
            let is_reported = reported.is_some();
            let Some(key) = reported.or_else(|| known.map(str::to_owned)) else { continue };
            let bound = key != "off";
            // F10 and a chord with Ctrl work whatever else is held.
            let chord = if key.starts_with("ctrl ") || key == "f10" { key.clone() } else { format!("{key} no_modifiers") };
            let persists = shortcut == Shortcut::OutlineKey && options.outline_saved;
            let mut row = KeyRow::new(
                id.clone(),
                KeySubject::Framework { action, persists },
                if bound { vec![chord] } else { Vec::new() },
            );
            row.inactive = if captures && !hunting_on {
                Some(Inactive::HuntingOff)
            } else if shortcut == Shortcut::OutlineKey && !outline_on && !options.outline_saved {
                Some(Inactive::OutlineOff)
            } else {
                None
            };
            if fixed {
                row.fixed = Some(FixedBy::Runtime);
            } else {
                let value = options.shortcut(shortcut).unwrap_or(&key).to_owned();
                row.edit = Some(KeyEdit::Option { shortcut, extended, value });
            }
            row.reported = is_reported || snapshot.is_some() && once_fixed;
            row.disabled_by = if row.is_active() && bound { self.claimed(&id, &key) } else { None };
            row.key = Some(key);
            let works = bound && row.disabled_by.is_none();
            self.add(row);
            if shortcut == Shortcut::HudKey && works {
                let action = FrameworkAction::HudEscape;
                let subject = KeySubject::Framework { action, persists: false };
                let mut row = KeyRow::new(format!("framework:{}", action.name()), subject, vec!["escape".into()]);
                row.fixed = Some(FixedBy::Runtime);
                self.add(row);
            }
        }
    }

    fn add_camera(&mut self, facts: &Facts) {
        let camera = &facts.camera;
        let live = facts.snapshot.as_ref().and_then(|snapshot| snapshot.camera.as_ref());
        let present = live.is_some_and(|live| live.present);
        if !camera.exists && !present {
            return;
        }
        let enabled = live.map_or(camera.enabled, |live| live.present && live.enabled);
        let off = (!enabled).then_some(Inactive::CameraOff);
        for action in CameraAction::ALL {
            let id = format!("camera:{action}");
            let saved = camera.exists.then(|| camera.actions.get(&action)).flatten();
            let reported = self.reported.get(&id).map(|shortcut| shortcut.key.clone());
            let Some(key) = reported.clone().or_else(|| saved.map(|saved| saved.key.clone())) else { continue };
            let feature = action.feature();
            let on = match (live, feature) {
                (Some(live), Some(CameraFeature::Dof)) => live.dof,
                (Some(live), Some(CameraFeature::Path)) => live.path,
                (Some(_), _) => true,
                (None, _) => saved.is_some_and(|saved| saved.active),
            };
            let bound = key != "off";
            let subject = KeySubject::Camera { action, feature };
            let mut row = KeyRow::new(id.clone(), subject, if bound { vec![key.clone()] } else { Vec::new() });
            row.inactive = off.or_else(|| match feature {
                Some(CameraFeature::Dof) if !on => Some(Inactive::Dof),
                Some(CameraFeature::Path) if !on => Some(Inactive::Path),
                _ => None,
            });
            row.reported = reported.is_some();
            // Movement keys are not taken by anyone: a script on the same key responds as well.
            if bound && (row.reported || row.is_active() && action.gives_way()) {
                row.disabled_by = self.claimed(&id, &key);
            }
            row.edit = Some(KeyEdit::Camera {
                action,
                choices: action.choices(),
                default_key: action.default_key(),
                value: saved.map_or(key, |saved| saved.key.clone()),
            });
            self.add(row);
        }
        self.add_pad(camera, live, off);
    }

    fn add_pad(&mut self, camera: &CameraKeys, live: Option<&ReportedCamera>, off: Option<Inactive>) {
        let present = live.is_some_and(|live| live.present);
        let pad_on = live.and_then(|live| live.pad_toggle).unwrap_or(camera.pad_toggle);
        // A running game of an older version always uses the first layout, whatever is on disk by now.
        let reported = live.filter(|live| live.present).and_then(|live| live.pad.as_ref());
        let reported = reported.and_then(|pad| CameraPad::new(|field| pad.get(field.name()).cloned()));
        let is_reported = reported.is_some();
        let pad = reported.or_else(|| live.is_none().then(|| camera.pad.clone()).flatten()).unwrap_or_default();
        let saved = camera.pad.as_ref().filter(|_| camera.exists);
        // A runtime without settings for the pad shows its fixed chord on the switch.
        let legacy = saved.is_none() && !is_reported;
        let switch = |on: bool| if on { "on" } else { "off" }.to_owned();
        let chords = if legacy { pad_chords(PadField::PadChord, pad.get(PadField::PadChord)) } else { Vec::new() };
        let mut row = KeyRow::new("camera:pad:pad_toggle".into(), KeySubject::PadSwitch, chords);
        row.key = Some(switch(pad_on));
        row.reported = present;
        row.inactive = off.or((!pad_on).then_some(Inactive::PadOff));
        row.edit = Some(KeyEdit::PadSwitch { value: switch(if camera.exists { camera.pad_toggle } else { pad_on }) });
        self.add(row);
        for field in PadField::ALL {
            let is_chord = field == PadField::PadChord;
            if legacy && is_chord {
                continue;
            }
            let value = pad.get(field);
            let id = format!("camera:pad:{}", field.name().trim_start_matches("pad_"));
            let subject = KeySubject::Pad { field, legacy: present && !is_reported };
            let mut row = KeyRow::new(id, subject, pad_chords(field, value));
            row.key = Some(value.to_owned());
            row.reported = is_reported;
            row.inactive = off.or((is_chord && !pad_on).then_some(Inactive::PadOff));
            if let Some(saved) = saved {
                row.edit = Some(KeyEdit::Pad { field, value: saved.get(field).to_owned() });
            } else if legacy {
                row.fixed = Some(FixedBy::Game);
            }
            self.add(row);
        }
    }
}

fn page_text(page: &Value) -> Option<String> {
    match page {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => number.as_f64().map(js::number),
        _ => None,
    }
}

fn summarize(facts: &Facts) -> (Vec<KeyRow>, Vec<KeyConflict>) {
    let reported = facts.snapshot.iter().flat_map(|snapshot| snapshot.shortcuts.iter());
    let mut summary = Summary {
        rows: Vec::new(),
        ids: HashMap::new(),
        script_rows: HashMap::new(),
        menu_rows: HashMap::new(),
        reported: reported.map(|shortcut| (shortcut.id.clone(), shortcut.clone())).collect(),
    };
    // Mods come first: a shortcut gives way to them.
    summary.add_mods(facts);
    summary.add_framework(facts);
    summary.add_camera(facts);
    let conflicts = conflicts(&summary.rows);
    (summary.rows, conflicts)
}

/// Rows that one key press can reach together, by key.
fn conflicts(rows: &[KeyRow]) -> Vec<KeyConflict> {
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut keys: Vec<(String, Vec<(usize, usize)>)> = Vec::new();
    let mut shapes = Vec::new();
    for (index, row) in rows.iter().enumerate().filter(|(_, row)| row.is_active() && !row.is_pad()) {
        for chord in row.layout.all() {
            let shape = ChordShape::new(chord);
            for key in &shape.keys {
                let place = *places.entry(key.clone()).or_insert_with(|| {
                    keys.push((key.clone(), Vec::new()));
                    keys.len() - 1
                });
                keys[place].1.push((index, shapes.len()));
            }
            shapes.push(shape);
        }
    }
    let conflict = |(key, candidates): (String, Vec<(usize, usize)>)| {
        let mut shared: Vec<usize> = Vec::new();
        for (row, shape) in &candidates {
            let met = |other: &(usize, usize)| other.0 != *row && shapes[*shape].is_compatible(&shapes[other.1]);
            if !shared.contains(row) && candidates.iter().any(met) {
                shared.push(*row);
            }
        }
        let ids = |lost: Option<bool>| -> Vec<String> {
            let wanted = |row: &&usize| lost.is_none_or(|lost| rows[**row].disabled_by.is_some() == lost);
            shared.iter().filter(wanted).map(|row| rows[*row].id.clone()).collect()
        };
        (shared.len() > 1).then(|| KeyConflict { key, rows: ids(None), disabled: ids(Some(true)), together: ids(Some(false)) })
    };
    keys.into_iter().filter_map(conflict).collect()
}

/// Whether `efmr-hunting.ini` switches captures on.
fn hunting_on(root: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(root.join("efmr-hunting.ini")) else { return false };
    let script = efmr_key_files::read_script(&text, &[]);
    let section = script.sections.iter().find(|section| section.name == "hunting");
    section.and_then(|section| section.values("enabled").next()) == Some("1")
}

/// What a running game may answer. A test stands in for it.
trait LiveKeys {
    fn hotkeys(&self) -> std::result::Result<Option<HotkeySnapshot>, ControlError>;
    fn list(&self) -> std::result::Result<super::control_pipe::Listed, ControlError>;
}

impl LiveKeys for Control {
    fn hotkeys(&self) -> std::result::Result<Option<HotkeySnapshot>, ControlError> {
        efmr_control::hotkeys(self)
    }
    fn list(&self) -> std::result::Result<super::control_pipe::Listed, ControlError> {
        Control::list(self)
    }
}

/// The keys as saved on disk beside those the running game uses. `version` is that of the runtime on
/// disk.
pub fn hotkeys(root: &Path, version: Option<&str>, control: &Control) -> EfmrHotkeys {
    read_hotkeys(root, version, control)
}

fn read_hotkeys(root: &Path, version: Option<&str>, game: &impl LiveKeys) -> EfmrHotkeys {
    let options = native_settings::native_options(root, version);
    let mut facts = Facts { camera: native_camera::camera_keys(root, version), ..Default::default() };
    let mut source = KeyOrigin::Disk;
    let mut too_large = false;
    let mut status = None;
    // A game that cannot be reached is asked once.
    let mut reachable = true;
    match game.hotkeys() {
        Ok(snapshot) => facts.snapshot = snapshot,
        Err(error) => {
            too_large = error.remote() == Some("too_large");
            reachable = matches!(error.remote(), Some("unknown_command" | "unsupported" | "too_large"));
        }
    }
    if let Some(snapshot) = &facts.snapshot {
        source = KeyOrigin::Game;
        facts.scripts = live_scripts(Groups::of(root), &snapshot.keys, &snapshot.files, &Namespaces::new());
        facts.menus = live_menus(Groups::of(root), snapshot);
    } else {
        let (scripts, menus, namespaces) = disk_keys(root);
        facts.scripts = scripts;
        facts.menus = menus;
        match reachable.then(|| game.list()) {
            Some(Ok(listed)) => {
                let list = listed.list;
                too_large |= list.truncated;
                // Part of the keys would look like all of them.
                if let Some(keys) = list.keys.filter(|keys| !list.truncated || Some(keys.len()) == list.total_keys) {
                    source = KeyOrigin::List;
                    facts.scripts = live_scripts(Groups::of(root), &keys, &[], &namespaces);
                    status = Some(listed.status);
                }
            }
            Some(Err(error)) => too_large |= error.remote() == Some("too_large"),
            None => {}
        }
    }
    let snapshot = facts.snapshot.as_ref();
    let runtime_menu_only =
        snapshot.map(|snapshot| snapshot.menu_only).or(status.as_ref().and_then(|status| status.menu_only));
    let menu_only = options.is_on(OptionField::MenuOnly);
    let camera_present = snapshot.and_then(|snapshot| snapshot.camera.as_ref()).is_some_and(|camera| camera.present);
    let mut answer = EfmrHotkeys {
        source,
        too_large,
        generation: snapshot.and_then(|snapshot| snapshot.generation),
        options_read_only: options.read_only,
        camera_read_only: facts.camera.read_only || camera_present && !facts.camera.exists,
        camera_exists: facts.camera.exists || camera_present,
        menu_only,
        menu_only_supported: options.has(OptionField::MenuOnly),
        runtime_menu_only,
        hidden: snapshot.map(|snapshot| snapshot.hidden).or(status.map(|status| status.hidden)).unwrap_or(false),
        rows: Vec::new(),
        conflicts: Vec::new(),
    };
    facts.menu_only = runtime_menu_only.unwrap_or(menu_only);
    facts.hunting = hunting_on(root);
    facts.options = options;
    (answer.rows, answer.conflicts) = summarize(&facts);
    answer
}

#[cfg(test)]
mod tests;
