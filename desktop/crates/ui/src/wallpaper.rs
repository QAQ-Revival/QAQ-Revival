//! The picture the user put behind the window.
//!
//! ```ignore
//! let mut wallpaper = Wallpaper::load(None);
//! wallpaper.blur = 12.;
//! wallpaper.store(cx); // the window follows at once
//! ```

use std::path::PathBuf;

use gpui_kit::{App, Global};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use qaqr_core::prefs;

#[derive(Clone, Debug, PartialEq)]
pub struct Wallpaper {
    pub path: Option<PathBuf>,
    /// The radius of the blur.
    pub blur: f32,
    /// How much of the window colour lies over the picture, up to 0.8.
    pub overlay: f32,
    /// The part that stays visible when the picture is cropped, 0 to 1 on each axis.
    pub focus: (f32, f32),
}

impl Default for Wallpaper {
    fn default() -> Self {
        Self { path: None, blur: 4., overlay: 0.3, focus: (0.5, 0.5) }
    }
}

/// Set anew whenever a wallpaper was stored. Observe it to follow the settings.
pub struct WallpaperChanged;

impl Global for WallpaperChanged {}

const URL: &str = "customBgUrl";
const BLUR: &str = "customBgBlur";
const OVERLAY: &str = "customBgOverlay";
const FOCUS_X: &str = "customBgFocusX";
const FOCUS_Y: &str = "customBgFocusY";

fn key(scope: &str, name: &str) -> String {
    format!("personalization:{scope}:{name}")
}

/// What `encodeURIComponent` leaves as it is.
const PLAIN: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

fn from_url(url: &str) -> Option<PathBuf> {
    let path = url.strip_prefix("file:")?;
    // `file:///C:/…` is a drive, `file://server/…` a share.
    let path = path.strip_prefix("///").unwrap_or(path);
    let path = percent_decode_str(path).decode_utf8().ok()?.replace('/', "\\");
    (!path.is_empty()).then(|| path.into())
}

fn to_url(path: &std::path::Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    let encoded: Vec<String> = path
        .split('/')
        .enumerate()
        .map(|(index, part)| match index == 0 && part.ends_with(':') {
            true => part.to_owned(),
            false => utf8_percent_encode(part, PLAIN).to_string(),
        })
        .collect();
    let joined = encoded.join("/");
    if joined.starts_with("//") { format!("file:{joined}") } else { format!("file:///{}", joined.trim_start_matches('/')) }
}

impl Wallpaper {
    /// The wallpaper of a game. An entry of its own, left by an older version, wins over the one set in the
    /// settings.
    pub fn load(game_id: Option<&str>) -> Self {
        let read = |name: &str| {
            let own = game_id.and_then(|game| prefs::get(&key(game, name)));
            own.filter(|value| !value.is_empty()).or_else(|| prefs::get(&key("global", name)))
        };
        let number = |name: &str, default: f32| {
            read(name).and_then(|text| text.trim().parse::<f32>().ok()).filter(|value| value.is_finite()).unwrap_or(default)
        };
        let default = Self::default();
        Self {
            path: read(URL).as_deref().and_then(from_url),
            blur: number(BLUR, default.blur).max(0.),
            overlay: number(OVERLAY, default.overlay).clamp(0., 0.8),
            focus: (number(FOCUS_X, 50.) / 100., number(FOCUS_Y, 50.) / 100.),
        }
    }

    /// Stores it for every game and shows it.
    pub fn store(&self, cx: &mut App) {
        match &self.path {
            Some(path) => prefs::set(&key("global", URL), to_url(path)),
            None => prefs::remove(&key("global", URL)),
        }
        let numbers = [
            (BLUR, self.blur),
            (OVERLAY, self.overlay),
            (FOCUS_X, self.focus.0 * 100.),
            (FOCUS_Y, self.focus.1 * 100.),
        ];
        for (name, value) in numbers {
            prefs::set(&key("global", name), value.to_string());
        }
        // What older versions kept per game would hide this one.
        for stored in prefs::keys() {
            let mut parts = stored.splitn(3, ':');
            let own = parts.next() == Some("personalization") && parts.next().is_some_and(|scope| scope != "global");
            if own && [URL, BLUR, OVERLAY, FOCUS_X, FOCUS_Y].contains(&parts.next().unwrap_or_default()) {
                prefs::remove(&stored);
            }
        }
        cx.set_global(WallpaperChanged);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_those_the_previous_manager_wrote() {
        let path = PathBuf::from(r"D:\图片\a b (1)#.png");
        let url = "file:///D:/%E5%9B%BE%E7%89%87/a%20b%20(1)%23.png";
        assert_eq!(to_url(&path), url);
        assert_eq!(from_url(url), Some(path));
        let share = PathBuf::from(r"\\nas\walls\x.jpg");
        assert_eq!(to_url(&share), "file://nas/walls/x.jpg");
        assert_eq!(from_url("file://nas/walls/x.jpg"), Some(share));
        assert_eq!(from_url("data:image/png;base64,AA"), None);
    }
}
