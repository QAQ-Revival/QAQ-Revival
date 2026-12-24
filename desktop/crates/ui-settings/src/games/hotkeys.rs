//! The keys a loader listens to in the game.

use qaqr_core::{
    api::games::{self, Chord as LoaderChord, GameInfo, HotkeyGroup, HotkeyLoader, HotkeyRow, LoaderHotkeys},
    i18n, task,
};
use qaqr_ui::prelude::*;

use crate::{
    registry::{Head, SettingsPart, groups},
    status::{Acting, Acts, Status, act, handler, say},
};

/// The keys of `d3dx.ini`, or EFF's. A click on a key records another one.
pub struct LoaderHotkeysPage {
    game_id: String,
    loader: HotkeyLoader,
    status: Entity<Status<LoaderHotkeys>>,
    debug: bool,
    acting: Acting,
}

impl Acts for LoaderHotkeysPage {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

fn title(row: &HotkeyRow) -> String {
    row.name.clone().unwrap_or_else(|| t!(format!("settings.hotkeys.rows.{}", row.id)))
}

fn hint(loader: HotkeyLoader, row: &HotkeyRow) -> Option<String> {
    if !row.active {
        return Some(t!("settings.hotkeys.huntingOnly"));
    }
    let loader = if loader == HotkeyLoader::Eff { "eff" } else { "xxmi" };
    let key = format!("settings.hotkeys.hints.{loader}.{}", row.id);
    i18n::exists(&key).then(|| t!(key))
}

impl LoaderHotkeysPage {
    pub fn new(game: &GameInfo, loader: HotkeyLoader, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let id = game.id.clone();
        let status = Status::new(&[], move || games::game_hotkeys(Some(&id), loader), window, cx);
        Self { game_id: game.id.clone(), loader, status, debug: false, acting: Acting::default() }
    }

    /// Binds a key, or restores the loader's own one.
    fn save(&mut self, id: String, chord: Option<LoaderChord>, cx: &mut Context<Self>) {
        let (game_id, loader) = (self.game_id.clone(), self.loader);
        let said = if chord.is_some() { "settings.hotkeys.saved" } else { "settings.hotkeys.restored" };
        let running = id.clone();
        let work = task::attempt(move || games::game_set_hotkey(Some(&game_id), loader, &id, chord.as_ref()));
        let done = move |page: &mut Self, keys, cx: &mut Context<Self>| {
            page.status.update(cx, |status, cx| status.publish(keys, cx));
            say(t!(said), cx);
        };
        act(self, running, work, done, cx);
    }

    fn row(&self, row: &HotkeyRow, cx: &mut Context<Self>) -> SettingRow {
        let (id, restored) = (row.id.clone(), row.id.clone());
        let unset = || t!("common.status.unset");
        let value = if row.value.is_empty() { unset() } else { row.value.clone() };
        let mut capture = KeyCapture::new(SharedString::from(format!("key-{id}")), value)
            .busy(self.acting.is_busy())
            .on_change(cx.listener(move |page, chord: &Chord, _, cx| {
                let chord = LoaderChord {
                    ctrl: chord.ctrl,
                    alt: chord.alt,
                    shift: chord.shift,
                    key: chord.code.to_string(),
                };
                page.save(id.clone(), Some(chord), cx);
            }));
        if row.customized {
            capture = capture.on_restore(handler(cx, move |page, _, cx| page.save(restored.clone(), None, cx)));
        }
        let mut setting = SettingRow::new(SharedString::from(row.id.clone()), title(row)).control(capture);
        if let Some(hint) = hint(self.loader, row) {
            setting = setting.description(hint);
        }
        if row.customized {
            let default = if row.default_value.is_empty() { unset() } else { row.default_value.clone() };
            setting = setting.note(Tone::Neutral, t!("settings.hotkeys.defaultValue", value = default));
        }
        setting
    }
}

impl SettingsPart for LoaderHotkeysPage {
    fn head(&mut self, head: Head, _: &mut Window, _: &mut Context<Self>) -> Head {
        head.description(t!("settings.hotkeys.description"))
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.acting.clear();
        self.status.update(cx, |status, cx| status.show(shown, cx));
    }
}

impl Render for LoaderHotkeysPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let status = self.status.read(cx);
        let page = groups().children(self.acting.notice()).children(status.failure());
        let Some(keys) = status.value().cloned() else {
            return page.when(status.is_loading(), |page| page.child(super::placeholder_rows(3)));
        };
        if !keys.available {
            let text = match self.loader {
                HotkeyLoader::Eff => t!("settings.hotkeys.effMissing"),
                HotkeyLoader::Xxmi => t!("settings.hotkeys.xxmiMissing"),
            };
            return page.child(Notice::new(Tone::Warning, text));
        }
        let of = |group| keys.rows.iter().filter(move |row: &&HotkeyRow| row.group == group);
        let common = SettingGroup::new("").children(of(HotkeyGroup::Common).map(|row| self.row(row, cx)));
        let count = of(HotkeyGroup::Debug).count();
        let debug = (count > 0).then(|| {
            let label = match self.debug {
                true => t!("settings.hotkeys.hideDebug"),
                false => t!("settings.hotkeys.showDebug", count = count),
            };
            let toggle = Button::new("debug", label)
                .ghost()
                .small()
                .trailing(if self.debug { Lucide::ChevronUp } else { Lucide::ChevronDown })
                .on_click(cx.listener(|page, _, _, cx| {
                    page.debug = !page.debug;
                    cx.notify();
                }));
            let mut group = SettingGroup::new(t!("settings.hotkeys.debug")).action(toggle);
            if !keys.hunting {
                group = group.description(t!("settings.hotkeys.huntingOff"));
            }
            match self.debug {
                true => group.children(of(HotkeyGroup::Debug).map(|row| self.row(row, cx))),
                false => group,
            }
        });
        let place = match (self.loader, &keys.overrides) {
            (HotkeyLoader::Eff, _) => t!("settings.hotkeys.effFootnote", path = keys.file.display()),
            (HotkeyLoader::Xxmi, Some(file)) => t!("settings.hotkeys.xxmiFootnote", path = file.display()),
            (HotkeyLoader::Xxmi, None) => t!("settings.hotkeys.xxmiFootnote", path = keys.file.display()),
        };
        page.child(common)
            .children(debug)
            .child(div().text_size(text::SMALL).text_color(tokens.fg3).child(place))
    }
}
