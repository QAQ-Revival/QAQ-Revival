//! What EFMR draws and hides: `efmr-uid.ini`, `efmr-names.ini` and `efmr-options.ini`.

use std::{collections::BTreeMap, fmt, sync::LazyLock};

use regex::Regex;

use super::{
    efmr_shortcuts::{self, Shortcut},
    runtime_version::{Version, at_least},
    settings_file::{self, Contents, Document, Extent},
};
use crate::{
    install::mi_forks::{Replacement, write_atomic},
    prelude::*,
};

const UID_FILE: &str = "efmr-uid.ini";
const NAMES_FILE: &str = "efmr-names.ini";
const OPTIONS_FILE: &str = "efmr-options.ini";
/// The first runtime whose shortcuts take any key.
const ANY_SHORTCUT: Version = [1, 1, 0, 260];
/// From here `outline_key` switches the option and saves it, so the key acts with the outline off too.
const OUTLINE_SAVED: Version = [1, 1, 0, 278];

/// Whether something of the profile shows. The game's own setting decides for `Inherit`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Visibility {
    #[default]
    Inherit,
    Hide,
    Show,
}

impl Visibility {
    pub const ALL: [Self; 3] = [Self::Inherit, Self::Hide, Self::Show];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Inherit => "inherit",
            Self::Hide => "hide",
            Self::Show => "show",
        }
    }
}

/// Where a UID or a nickname shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Watermark,
    Menu,
    Card,
}

/// Nothing can be written while `read_only`: the file holds something the manager does not know.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UidSettings {
    pub read_only: bool,
    pub watermark: Visibility,
    pub menu: Visibility,
    pub card: Visibility,
}

impl UidSettings {
    pub fn get(&self, place: Place) -> Visibility {
        match place {
            Place::Watermark => self.watermark,
            Place::Menu => self.menu,
            Place::Card => self.card,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NameSettings {
    pub read_only: bool,
    pub menu: Visibility,
    pub card: Visibility,
}

/// One change to what shows of the profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProfileChange {
    Uid(Place, Visibility),
    /// The nickname shows in the menu and on the card only.
    Name(Place, Visibility),
    /// Leaves every UID to the game again.
    InheritUids,
    InheritNames,
}

macro_rules! options {
    ($($variant:ident $name:literal $default:literal $kind:ident $since:expr,)*) => {
        /// An option of `efmr-options.ini`.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum OptionField {
            Shortcut(Shortcut),
            $($variant),*
        }

        impl OptionField {
            /// In the order of a new file.
            pub const ALL: &[Self] = &[
                Self::Shortcut(Shortcut::HudKey),
                Self::Shortcut(Shortcut::ModsKey),
                Self::Shortcut(Shortcut::OutlineKey),
                Self::Shortcut(Shortcut::ReloadKey),
                Self::Shortcut(Shortcut::CaptureKey),
                Self::Shortcut(Shortcut::SkipKey),
                $(Self::$variant),*
            ];

            /// The name in the file, and of its texts below `settings.efmr.options`.
            pub const fn name(self) -> &'static str {
                match self {
                    Self::Shortcut(shortcut) => shortcut.name(),
                    $(Self::$variant => $name),*
                }
            }

            const fn default_value(self) -> &'static str {
                match self {
                    Self::Shortcut(shortcut) => shortcut.default_key(),
                    $(Self::$variant => $default),*
                }
            }

            const fn kind(self) -> Kind {
                match self {
                    Self::Shortcut(shortcut) => Kind::Shortcut(shortcut),
                    $(Self::$variant => Kind::$kind),*
                }
            }

            /// The first runtime that reads the option. An older one rejects the whole file for it.
            const fn since(self) -> Option<Version> {
                match self {
                    Self::Shortcut(Shortcut::OutlineKey) => Some([1, 1, 0, 256]),
                    Self::Shortcut(Shortcut::ReloadKey | Shortcut::CaptureKey | Shortcut::SkipKey) => Some(ANY_SHORTCUT),
                    Self::Shortcut(_) => None,
                    $(Self::$variant => $since),*
                }
            }
        }
    };
}

#[derive(Clone, Copy)]
enum Kind {
    Shortcut(Shortcut),
    Switch,
    TextureSize,
    /// 0 to 1, or `off` to leave it to the game. Zero is a choice of its own.
    Strength,
    Color,
    Width,
    /// The global colour unless the slot has its own, a link that a change of the global one keeps.
    SlotColor,
    SlotWidth,
}

options! {
    TextureMaxSize "texture_max_size" "off" TextureSize None,
    Glow "glow" "on" Switch None,
    Rain "rain" "on" Switch None,
    Translucency "translucency" "on" Switch None,
    Menu "menu" "on" Switch None,
    MenuOnly "menu_only" "off" Switch None,
    Proportions "proportions" "on" Switch None,
    NoFade "no_fade" "on" Switch None,
    RadialBlur "radial_blur" "on" Switch None,
    Lod0 "lod0" "on" Switch None,
    BlockLogUpload "block_log_upload" "on" Switch None,
    Outline "outline" "off" Switch Some([1, 1, 0, 256]),
    OutlineColor "outline_color" "FFFFFF" Color Some([1, 1, 0, 256]),
    OutlineWidth "outline_width" "0.06" Width Some([1, 1, 0, 256]),
    SquadRain "squad_rain" "off" Strength Some([1, 1, 0, 257]),
    SquadWet "squad_wet" "off" Strength Some([1, 1, 0, 257]),
    SquadWetGlobal "squad_wet_global" "off" Strength Some([1, 1, 0, 263]),
    SquadSnow "squad_snow" "off" Strength Some([1, 1, 0, 257]),
    OutlineColor1 "outline_color_1" "inherit" SlotColor Some([1, 1, 0, 262]),
    OutlineWidth1 "outline_width_1" "inherit" SlotWidth Some([1, 1, 0, 262]),
    OutlineColor2 "outline_color_2" "inherit" SlotColor Some([1, 1, 0, 262]),
    OutlineWidth2 "outline_width_2" "inherit" SlotWidth Some([1, 1, 0, 262]),
    OutlineColor3 "outline_color_3" "inherit" SlotColor Some([1, 1, 0, 262]),
    OutlineWidth3 "outline_width_3" "inherit" SlotWidth Some([1, 1, 0, 262]),
    OutlineColor4 "outline_color_4" "inherit" SlotColor Some([1, 1, 0, 262]),
    OutlineWidth4 "outline_width_4" "inherit" SlotWidth Some([1, 1, 0, 262]),
}

/// The sizes `texture_max_size` takes.
pub const TEXTURE_SIZES: [&str; 4] = ["off", "1024", "2048", "4096"];

fn number(text: &str) -> Option<f64> {
    static NUMBER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?$").expect("a valid pattern"));
    text.parse().ok().filter(|_| NUMBER.is_match(text))
}

impl OptionField {
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|field| field.name() == name)
    }

    /// The colour or width of the outline for one place in the squad, 1 to 4.
    pub fn outline_slot(base: Self, slot: usize) -> Option<Self> {
        Self::from_name(&format!("{}_{slot}", base.name()))
    }

    /// Whether the runtime reads `value` here. The rules are those of its options parser.
    fn accepts(self, value: &str, any_shortcut: bool) -> bool {
        let color = || value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_hexdigit());
        let width = || number(value).is_some_and(|width| width > 0. && width <= 1.);
        match self.kind() {
            Kind::Shortcut(shortcut) => shortcut.accepts(value, any_shortcut),
            Kind::Switch => matches!(value, "on" | "off"),
            Kind::TextureSize => TEXTURE_SIZES.contains(&value),
            Kind::Strength => value == "off" || number(value).is_some_and(|strength| strength <= 1.),
            Kind::Color => color(),
            Kind::Width => width(),
            Kind::SlotColor => value == "inherit" || color(),
            Kind::SlotWidth => value == "inherit" || width(),
        }
    }

    fn is_read_by(self, version: Option<&str>) -> bool {
        self.since().is_none_or(|since| at_least(version, since))
    }
}

impl fmt::Display for OptionField {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

impl Serialize for OptionField {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for OptionField {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::from_name(&name).ok_or_else(|| serde::de::Error::custom(format!("unknown option {name}")))
    }
}

/// The options the installed runtime reads. One of a newer runtime that is in the file already stays
/// there unseen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeOptions {
    /// The file holds something the manager does not know. There are no values and none can be written.
    pub read_only: bool,
    /// The key of the outline saves what it switched, so it acts while the outline is off too.
    pub outline_saved: bool,
    values: BTreeMap<OptionField, String>,
}

impl NativeOptions {
    /// Nothing when the runtime does not read the option.
    pub fn get(&self, field: OptionField) -> Option<&str> {
        self.values.get(&field).map(String::as_str)
    }
    pub fn has(&self, field: OptionField) -> bool {
        self.values.contains_key(&field)
    }
    pub fn is_on(&self, field: OptionField) -> bool {
        self.get(field) == Some("on")
    }
    pub fn shortcut(&self, shortcut: Shortcut) -> Option<&str> {
        self.get(OptionField::Shortcut(shortcut))
    }
    pub fn shortcuts(&self) -> impl Iterator<Item = (Shortcut, &str)> {
        Shortcut::ALL.into_iter().filter_map(|shortcut| Some((shortcut, self.shortcut(shortcut)?)))
    }
}

#[cfg(test)]
impl NativeOptions {
    pub fn with(values: &[(OptionField, &str)]) -> Self {
        Self { values: values.iter().map(|(field, value)| (*field, (*value).to_owned())).collect(), ..Default::default() }
    }
}

fn failure(key: &str) -> Error {
    anyhow::anyhow!(t!(format!("backend.efmr.{key}")))
}

/// One of the files and what may be in it.
struct Group<F: 'static> {
    file: &'static str,
    section: &'static str,
    /// The start of its error texts.
    error: &'static str,
    fields: &'static [F],
    name: fn(F) -> &'static str,
    accepts: fn(F, &str, bool) -> bool,
    default_value: fn(F) -> &'static str,
    /// The runtime wants every entry of the file, rather than taking the default for a missing one.
    complete: bool,
}

const UIDS: Group<Place> = Group {
    file: UID_FILE,
    section: "[uid]",
    error: "uid",
    fields: &[Place::Watermark, Place::Menu, Place::Card],
    ..NAMES
};
const NAMES: Group<Place> = Group {
    file: NAMES_FILE,
    section: "[names]",
    error: "names",
    fields: &[Place::Menu, Place::Card],
    name: |place| match place {
        Place::Watermark => "watermark",
        Place::Menu => "menu",
        Place::Card => "card",
    },
    accepts: |_, value, _| Visibility::ALL.iter().any(|visibility| visibility.name() == value),
    default_value: |_| Visibility::Inherit.name(),
    complete: true,
};
const OPTIONS: Group<OptionField> = Group {
    file: OPTIONS_FILE,
    section: "[native]",
    error: "options",
    fields: OptionField::ALL,
    name: OptionField::name,
    accepts: OptionField::accepts,
    default_value: OptionField::default_value,
    complete: false,
};

/// QAQR's choices on first install. Missing entries in existing files still mean the runtime's defaults.
pub(super) fn initial_settings(version: Option<&str>) -> [Replacement; 3] {
    use OptionField::*;

    let hidden = |group: &Group<Place>| {
        let entries = group.fields.iter().map(|place| ((group.name)(*place), Visibility::Hide.name().to_owned()));
        Replacement::write(group.file, settings_file::new_text(group.section, entries).into_bytes())
    };
    let options = [
        (Shortcut(efmr_shortcuts::Shortcut::HudKey), "add"),
        (Shortcut(efmr_shortcuts::Shortcut::OutlineKey), "subtract"),
        (Menu, "on"),
        (MenuOnly, "off"),
        (Proportions, "on"),
        (Lod0, "on"),
        (NoFade, "on"),
        (Glow, "on"),
        (Rain, "on"),
        (Translucency, "on"),
        (TextureMaxSize, "off"),
        (RadialBlur, "on"),
        (Outline, "on"),
        (OutlineColor, "FFFFFF"),
        (OutlineWidth, "0.02"),
        (SquadRain, "1"),
        (SquadWet, "off"),
        (SquadWetGlobal, "1"),
        (SquadSnow, "off"),
    ];
    let any_shortcut = at_least(version, ANY_SHORTCUT);
    let entries = options
        .into_iter()
        .filter(|(field, value)| field.is_read_by(version) && field.accepts(value, any_shortcut))
        .map(|(field, value)| (field.name(), value.to_owned()));
    let options = settings_file::new_text(OPTIONS.section, entries);
    [hidden(&UIDS), hidden(&NAMES), Replacement::write(OPTIONS.file, options.into_bytes())]
}

struct Current<F> {
    values: BTreeMap<F, String>,
    /// Nothing while the file is missing.
    document: Option<Document>,
}

impl<F: Copy + Ord> Group<F> {
    /// Nothing when the file holds something the manager does not know.
    fn read(&self, root: &Path, any_shortcut: bool) -> Option<Current<F>> {
        let mut values: BTreeMap<F, String> =
            self.fields.iter().map(|field| (*field, (self.default_value)(*field).to_owned())).collect();
        let lines = match settings_file::read(&root.join(self.file)) {
            Contents::Missing => return Some(Current { values, document: None }),
            Contents::Unusable => return None,
            Contents::Lines(lines) => lines,
        };
        let mut document = Document::default();
        for entry in settings_file::entries(&lines, self.section)? {
            let field = *self.fields.iter().find(|field| (self.name)(**field) == entry.name)?;
            if !(self.accepts)(field, entry.value, any_shortcut) || document.positions.contains_key(entry.name) {
                return None;
            }
            values.insert(field, entry.value.to_owned());
            document.positions.insert(entry.name.to_owned(), entry.line);
        }
        document.lines = lines;
        let expected = if self.complete { self.fields.len() } else { 1 };
        (document.positions.len() >= expected).then_some(Current { values, document: Some(document) })
    }

    /// Changes values in one replacement of the file. `optional` tells which fields a new file leaves out.
    fn write(&self, root: &Path, changes: &[(F, String)], any_shortcut: bool, optional: fn(F) -> bool) -> Result<()> {
        let fail = |what: &str| failure(&format!("{}{what}", self.error));
        let Current { mut values, document } = self.read(root, any_shortcut).ok_or_else(|| fail("Protected"))?;
        if changes.iter().all(|(field, value)| values.get(field) == Some(value)) {
            return Ok(());
        }
        let text = if let Some(mut document) = document {
            for (field, value) in changes {
                document.set((self.name)(*field), value, Extent::Line);
            }
            document.text()
        } else {
            values.extend(changes.iter().cloned());
            // In the order of the declaration, which is that of the runtime's own documentation.
            let entries = self
                .fields
                .iter()
                .filter(|field| !optional(**field) || changes.iter().any(|change| change.0 == **field))
                .filter_map(|field| Some(((self.name)(*field), values.remove(field)?)));
            settings_file::new_text(self.section, entries)
        };
        if text.len() > settings_file::MAX_BYTES {
            return Err(fail("TooLarge"));
        }
        write_atomic(&root.join(self.file), Some(text.as_bytes())).map_err(|error| {
            warn!("{}: {error:#}", self.file);
            fail("WriteFailed")
        })
    }
}

fn places(group: &Group<Place>, root: &Path) -> (bool, impl Fn(Place) -> Visibility) {
    let current = group.read(root, false);
    let read_only = current.is_none();
    let values = current.map(|current| current.values).unwrap_or_default();
    (read_only, move |place| {
        let value = values.get(&place).map(String::as_str);
        Visibility::ALL.into_iter().find(|visibility| Some(visibility.name()) == value).unwrap_or_default()
    })
}

pub fn uid_settings(root: &Path) -> UidSettings {
    let (read_only, value) = places(&UIDS, root);
    UidSettings { read_only, watermark: value(Place::Watermark), menu: value(Place::Menu), card: value(Place::Card) }
}

pub fn name_settings(root: &Path) -> NameSettings {
    let (read_only, value) = places(&NAMES, root);
    NameSettings { read_only, menu: value(Place::Menu), card: value(Place::Card) }
}

pub fn set_profile(root: &Path, change: ProfileChange) -> Result<()> {
    let (group, places, value) = match &change {
        ProfileChange::Uid(place, value) => (&UIDS, std::slice::from_ref(place), *value),
        ProfileChange::Name(place, value) => (&NAMES, std::slice::from_ref(place), *value),
        ProfileChange::InheritUids => (&UIDS, UIDS.fields, Visibility::Inherit),
        ProfileChange::InheritNames => (&NAMES, NAMES.fields, Visibility::Inherit),
    };
    if places.iter().any(|place| !group.fields.contains(place)) {
        return Err(failure("invalidValue"));
    }
    let changes: Vec<_> = places.iter().map(|place| (*place, value.name().to_owned())).collect();
    group.write(root, &changes, false, |_| false)
}

fn read_options(root: &Path, any_shortcut: bool) -> NativeOptions {
    match OPTIONS.read(root, any_shortcut) {
        Some(current) => NativeOptions { values: current.values, ..Default::default() },
        None => NativeOptions { read_only: true, ..Default::default() },
    }
}

/// The options that the runtime of `version` reads.
pub fn native_options(root: &Path, version: Option<&str>) -> NativeOptions {
    let mut options = read_options(root, at_least(version, ANY_SHORTCUT));
    options.values.retain(|field, _| field.is_read_by(version));
    options.outline_saved = !options.read_only && at_least(version, OUTLINE_SAVED);
    options
}

/// Writes options in a single replacement of the file. A shortcut is set by itself and must not take
/// the key of another; several options at once are those that only make sense together.
pub fn set_native_options(root: &Path, changes: &[(OptionField, String)], version: Option<&str>) -> Result<()> {
    let any_shortcut = at_least(version, ANY_SHORTCUT);
    let valid = |(field, value): &(OptionField, String)| {
        field.accepts(value, any_shortcut)
            && field.is_read_by(version)
            && (changes.len() == 1 || !matches!(field, OptionField::Shortcut(_)))
    };
    if changes.is_empty() || !changes.iter().all(valid) {
        return Err(failure("invalidValue"));
    }
    if let [(OptionField::Shortcut(shortcut), key)] = changes
        && efmr_shortcuts::is_taken(native_options(root, version).shortcuts(), *shortcut, key)
    {
        return Err(failure("optionsKeyTaken"));
    }
    OPTIONS.write(root, changes, any_shortcut, |field| field.since().is_some())
}

/// The shortcuts in the file, for pressing one where the runtime's version is not looked up.
pub fn saved_shortcuts(root: &Path) -> NativeOptions {
    read_options(root, true)
}

/// A key of these files as the key helper names it. The operators of the keypad need their Win32 names.
pub fn helper_token(key: &str) -> String {
    let operator = matches!(key, "add" | "subtract" | "multiply" | "divide" | "decimal");
    format!("{}{}", if operator { "VK_" } else { "" }, key.to_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const CURRENT: Option<&str> = Some("1.1.0.260");
    const OLDER: Option<&str> = Some("1.1.0.255");

    #[test]
    fn uids_and_names_are_written_whole_and_changed_in_place() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        assert_eq!(uid_settings(root), UidSettings::default());
        set_profile(root, ProfileChange::InheritUids).unwrap();
        assert!(!root.join(UID_FILE).exists());
        set_profile(root, ProfileChange::Uid(Place::Menu, Visibility::Hide)).unwrap();
        let text = || fs::read_to_string(root.join(UID_FILE)).unwrap();
        assert_eq!(text(), "[uid]\r\nwatermark=inherit\r\nmenu=hide\r\ncard=inherit\r\n");
        fs::write(root.join(UID_FILE), "[uid]\n; mine\nwatermark = show\nmenu=hide\ncard=hide\n").unwrap();
        set_profile(root, ProfileChange::Uid(Place::Watermark, Visibility::Hide)).unwrap();
        assert_eq!(text(), "[uid]\n; mine\nwatermark = hide\nmenu=hide\ncard=hide\n");
        set_profile(root, ProfileChange::InheritUids).unwrap();
        assert_eq!(uid_settings(root), UidSettings::default());
        assert!(set_profile(root, ProfileChange::Name(Place::Watermark, Visibility::Hide)).is_err());
        set_profile(root, ProfileChange::Name(Place::Card, Visibility::Show)).unwrap();
        assert_eq!(name_settings(root), NameSettings { card: Visibility::Show, ..Default::default() });
        // The runtime wants all three entries.
        fs::write(root.join(UID_FILE), "[uid]\nmenu=hide\n").unwrap();
        assert!(uid_settings(root).read_only);
        assert!(set_profile(root, ProfileChange::InheritUids).unwrap_err().to_string().contains(UID_FILE));
        assert_eq!(text(), "[uid]\nmenu=hide\n");
    }

    #[test]
    fn a_new_options_file_names_nothing_an_older_runtime_would_refuse() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let set = |field, value: &str, version| set_native_options(root, &[(field, value.into())], version);
        assert!(native_options(root, OLDER).get(OptionField::Outline).is_none());
        for (field, value, version) in [
            (OptionField::Outline, "on", OLDER),
            (OptionField::Glow, "yes", CURRENT),
            (OptionField::TextureMaxSize, "512", CURRENT),
            (OptionField::OutlineWidth, "0", CURRENT),
            (OptionField::OutlineColor, "FFF", CURRENT),
            (OptionField::SquadRain, "1.1", CURRENT),
            (OptionField::OutlineColor1, "inherit", CURRENT),
            (OptionField::Shortcut(Shortcut::HudKey), "prior", OLDER),
        ] {
            assert!(set(field, value, version).is_err(), "{field}={value}");
        }
        assert!(!root.join(OPTIONS_FILE).exists());
        set(OptionField::Glow, "off", OLDER).unwrap();
        let text = fs::read_to_string(root.join(OPTIONS_FILE)).unwrap();
        assert!(text.starts_with("[native]\r\nhud_key=off\r\nmods_key=f11\r\ntexture_max_size=off\r\nglow=off\r\n"), "{text}");
        assert!(!text.contains("outline") && !text.contains("reload_key") && !text.contains("squad"));
        set(OptionField::OutlineWidth, ".5", CURRENT).unwrap();
        let weather = [(OptionField::SquadRain, "0".to_owned()), (OptionField::SquadWet, "0.25".to_owned())];
        set_native_options(root, &weather, CURRENT).unwrap();
        let added = "outline_width=.5\r\nsquad_rain=0\r\nsquad_wet=0.25\r\n";
        assert_eq!(fs::read_to_string(root.join(OPTIONS_FILE)).unwrap(), text + added);
        assert!(!native_options(root, Some("1.1.0.277")).outline_saved && native_options(root, Some("1.1.0.278")).outline_saved);
    }

    #[test]
    fn shortcuts_are_set_alone_and_never_share_a_key() {
        let folder = tempfile::tempdir().unwrap();
        let (root, file) = (folder.path(), folder.path().join(OPTIONS_FILE));
        let set = |shortcut, value: &str| set_native_options(root, &[(OptionField::Shortcut(shortcut), value.into())], CURRENT);
        let manual = "\u{feff}[native]\r\n; unchanged\r\ncapture_key = ctrl f8  \r\nskip_key=off\r\n";
        fs::write(&file, manual).unwrap();
        set(Shortcut::CaptureKey, "ctrl add").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), manual.replace("ctrl f8", "ctrl add"));
        set(Shortcut::ReloadKey, "r").unwrap();
        assert!(set(Shortcut::HudKey, "r").unwrap_err().to_string().contains("另一个快捷键"));
        set(Shortcut::SkipKey, "ctrl r").unwrap();
        let two = [(OptionField::Shortcut(Shortcut::HudKey), "f7".to_owned()), (OptionField::Glow, "on".to_owned())];
        assert!(set_native_options(root, &two, CURRENT).is_err());
        for refused in ["reload_key=off", "skip_key=ctrl f10", "hud_key=escape", "capture_key=ctrl  p", "rain=on\nrain=on"] {
            let text = format!("[native]\n{refused}\n");
            fs::write(&file, &text).unwrap();
            assert!(native_options(root, CURRENT).read_only, "{refused}");
            assert!(set(Shortcut::HudKey, "f7").is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
        }
        assert_eq!((helper_token("add"), helper_token("f8")), ("VK_ADD".into(), "F8".into()));
    }
}
