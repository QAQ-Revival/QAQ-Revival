//! Every key of EFMR: its own shortcuts, the free camera and what Mods declare, with the conflicts between them.
//! The only page that changes a key; the others lead here.

pub mod controller;
mod edit;
pub mod gamepad;
mod pad;
mod rows;
mod scripts;

use std::{collections::HashSet, sync::Arc};

use qaqr_core::{
    api::{
        endfield::{self, KeyOrigin, OptionField},
        install::ComponentSource,
    },
    view::efmr_keys::{KeyFilter, KeyList, VisibleKeys, key_name},
};
use qaqr_ui::prelude::*;

use self::scripts::LoadedScripts;
use super::{state::Efmr, switch_row};
use crate::{
    registry::{Head, SettingsPart, groups},
    status::Status,
};

fn text(key: &str) -> String {
    t!(format!("settings.efmrKeys.{key}"))
}

/// Mods whose keys are shown at once. More are closed until one is opened.
const OPEN_MODS: usize = 4;
/// Rows of one Mod that are drawn before the rest is asked for.
const MANY: usize = 60;

pub struct KeysPage {
    efmr: Entity<Efmr>,
    keys: Entity<Status<Arc<KeyList>>>,
    scripts: Entity<LoadedScripts>,
    filter: KeyFilter,
    query: SharedString,
    /// What the filter and the search leave, for the list it was made from.
    visible: Option<(Arc<KeyList>, VisibleKeys)>,
    /// Mods the user opened or closed.
    turned: HashSet<String>,
    /// Mods whose rows are all drawn.
    whole: HashSet<String>,
}

impl KeysPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let efmr = Efmr::of(window, cx);
        let read = || Ok(Arc::new(KeyList::new(endfield::efmr_hotkeys()?)));
        let keys = Status::new(&[ComponentSource::Efmr], read, window, cx);
        cx.observe(&keys, |page: &mut Self, _, cx| {
            page.visible = None;
            cx.notify();
        })
        .detach();
        Self {
            efmr,
            keys,
            scripts: cx.new(|_| LoadedScripts::default()),
            filter: KeyFilter::All,
            query: SharedString::default(),
            visible: None,
            turned: HashSet::new(),
            whole: HashSet::new(),
        }
    }

    fn choose(&mut self, filter: KeyFilter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.visible = None;
        self.turned.clear();
        cx.notify();
    }

    fn visible(&mut self, list: &Arc<KeyList>) -> VisibleKeys {
        match &self.visible {
            Some((known, visible)) if Arc::ptr_eq(known, list) => visible.clone(),
            _ => {
                let visible = list.visible(self.filter, &self.query);
                self.visible = Some((list.clone(), visible.clone()));
                visible
            }
        }
    }

    /// Where the keys come from and what limits the list.
    fn notes(&self, list: &KeyList) -> Vec<AnyElement> {
        let keys = &list.keys;
        let mut notes = Vec::new();
        if keys.hidden {
            notes.push(Notice::new(Tone::Warning, text("hidden")).into_any_element());
        }
        if keys.options_read_only || keys.camera_read_only {
            let reasons = [
                keys.options_read_only.then(|| t!("backend.efmr.optionsProtected")),
                keys.camera_read_only.then(|| t!("backend.efmr.cameraProtected")),
            ];
            let words: Vec<_> = std::iter::once(text("readOnly")).chain(reasons.into_iter().flatten()).collect();
            notes.push(Notice::new(Tone::Warning, words.join(" ")).into_any_element());
        }
        if keys.too_large {
            notes.push(Notice::new(Tone::Neutral, text("tooLarge")).into_any_element());
        }
        notes
    }

    fn toolbar(&self, list: &KeyList, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let filters = KeyFilter::ALL.into_iter().fold(Segmented::new("key-filter", self.filter), |filters, filter| {
            let filters = filters.option(filter, text(&format!("filters.{}", filter.name())));
            match (filter, list.keys.conflicts.len()) {
                (KeyFilter::Conflict, count) if count > 0 => filters.count(count.to_string()),
                _ => filters,
            }
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .child(filters.on_change(cx.listener(|page, filter: &KeyFilter, _, cx| page.choose(*filter, cx))))
            .child(
                div().flex_1().min_w(px(200.)).child(
                    SearchField::new("key-search", self.query.clone()).placeholder(text("search")).on_change(cx.listener(
                        |page, query: &SharedString, _, cx| {
                            page.query = query.clone();
                            page.visible = None;
                            cx.notify();
                        },
                    )),
                ),
            )
    }

    fn conflicts(&self, list: &KeyList, visible: &VisibleKeys, cx: &App) -> Option<SettingGroup> {
        if visible.conflicts.is_empty() {
            return None;
        }
        let tokens = cx.tokens().clone();
        let rows = visible.conflicts.iter().map(|index| {
            let conflict = &list.keys.conflicts[*index];
            div()
                .py(px(10.))
                .flex()
                .items_start()
                .gap(px(14.))
                .child(div().w(px(96.)).flex().flex_none().child(qaqr_ui::label::Key::new(key_name(&conflict.key))))
                .child(div().min_w_0().line_height(px(20.)).text_color(tokens.fg2).child(list.explain(conflict)))
        });
        Some(SettingGroup::new(text("conflictsTitle")).description(text("conflictsHint")).children(rows))
    }

    /// Rows of the runtime or the camera under one title.
    fn section(
        &self,
        title: &str,
        hint: Option<&str>,
        rows: &[usize],
        list: &Arc<KeyList>,
        cx: &mut Context<Self>,
    ) -> Option<SettingGroup> {
        if rows.is_empty() {
            return None;
        }
        let mut group = SettingGroup::new(text(title));
        if let Some(hint) = hint {
            group = group.description(text(hint));
        }
        Some(group.children(rows.iter().map(|index| self.row(list, *index, cx)).collect::<Vec<_>>()))
    }

    fn mods(&self, list: &Arc<KeyList>, visible: &VisibleKeys, cx: &mut Context<Self>) -> SettingGroup {
        let keys = &list.keys;
        let options = self.efmr.read(cx).read(cx).and_then(|status| status.options.clone()).unwrap_or_default();
        let mut group = SettingGroup::new(text("sources.mod")).description(text("modHint"));
        if keys.menu_only_supported && self.query.is_empty() && self.filter != KeyFilter::Conflict {
            let mut row = switch_row(&self.efmr, OptionField::MenuOnly, &options, cx);
            if let Some(running) = keys.runtime_menu_only.filter(|running| *running != keys.menu_only) {
                let state = text(if running { "state.on" } else { "state.off" });
                row = row.note(Tone::Info, t!("desktop.efmr.inGame", state = state));
            }
            group = group.child(row);
        }
        if visible.mods.is_empty() {
            let words = if self.query.is_empty() { text("noModKeys") } else { t!("common.status.noResults") };
            return group.child(EmptyState::new(Lucide::Keyboard, words));
        }
        // A search shows what it found; a long list starts closed.
        let open = !self.query.is_empty() || visible.mods.len() <= OPEN_MODS || self.filter == KeyFilter::Conflict;
        group.children(
            visible
                .mods
                .iter()
                .map(|(owner, rows)| {
                    let open = open != self.turned.contains(&owner.id);
                    let id = owner.id.clone();
                    let mut entry = Disclosure::new(SharedString::from(owner.id.clone()), owner.title.clone())
                        .detail(rows.len().to_string())
                        .open(open)
                        .on_toggle(cx.listener(move |page, _: &bool, _, cx| {
                            if !page.turned.remove(&id) {
                                page.turned.insert(id.clone());
                            }
                            cx.notify();
                        }));
                    if open {
                        let all = self.whole.contains(&owner.id);
                        let shown = if all { rows.len() } else { rows.len().min(MANY) };
                        entry = entry.children(rows[..shown].iter().map(|index| self.row(list, *index, cx)));
                        if shown < rows.len() {
                            let id = owner.id.clone();
                            let label = t!("desktop.efmr.showAll", count = rows.len());
                            entry = entry.child(
                                Button::new("show-all", label).small().ghost().on_click(cx.listener(move |page, _, _, cx| {
                                    page.whole.insert(id.clone());
                                    cx.notify();
                                })),
                            );
                        }
                    }
                    entry
                })
                .collect::<Vec<_>>(),
        )
    }
}

impl SettingsPart for KeysPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        let keys = self.keys.clone();
        let reading = keys.read(cx).is_reading();
        Efmr::head(&self.efmr, head.description(text("description")), cx).action(
            IconButton::new("refresh", Lucide::RefreshCw, t!("common.actions.refresh"))
                .loading(reading)
                .on_click(move |_, _, cx| keys.update(cx, |keys, cx| keys.refresh(cx))),
        )
    }

    fn shown(&mut self, shown: bool, focus: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(filter) = focus.and_then(|part| KeyFilter::from_name(&part)) {
            self.query = SharedString::default();
            self.choose(filter, cx);
        }
        self.efmr.update(cx, |efmr, cx| efmr.show(shown, cx));
        // The feature pages write the same files, so every visit reads the keys again.
        self.keys.update(cx, |keys, cx| keys.show(shown, cx));
        if !shown {
            self.scripts.update(cx, |scripts, cx| scripts.close(cx));
        }
    }
}

impl Render for KeysPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let state = self.keys.read(cx);
        let (failure, list) = (state.failure(), state.value().cloned());
        let page = groups().children(failure);
        let Some(list) = list else {
            let loading = self.keys.read(cx).is_loading();
            return page.when(loading, |page| page.child(super::state::placeholder()));
        };
        let visible = self.visible(&list);
        let origin = text(match list.keys.source {
            KeyOrigin::Game => "fromGame",
            KeyOrigin::List => "fromList",
            KeyOrigin::Disk => "fromDisk",
        });
        let generation = list.keys.generation.filter(|_| list.keys.source == KeyOrigin::Game);
        if let Some(generation) = generation {
            self.scripts.update(cx, |scripts, _| scripts.follow(generation));
        }
        let wants_camera = matches!(self.filter, KeyFilter::All | KeyFilter::Camera) && self.query.is_empty();
        let no_camera = (wants_camera && !list.keys.camera_exists).then(|| {
            SettingGroup::new(text("sources.camera")).child(
                SettingRow::new("camera-off", text("cameraMissing")).description(text("cameraMissingHint")).control(
                    Button::new("open-camera", text("openCamera"))
                        .on_click(|_, _, cx| session::open(Route::GameSettings(Some("efmr-camera".into())), cx)),
                ),
            )
        });
        let wants_mods = matches!(self.filter, KeyFilter::All | KeyFilter::Mod)
            || (self.filter == KeyFilter::Conflict && !visible.mods.is_empty());
        let empty = visible.is_empty() && !wants_mods && no_camera.is_none();
        page.child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(self.toolbar(&list, cx))
                .child(div().text_size(text::SMALL).text_color(tokens.fg3).child(origin))
                .children(self.notes(&list)),
        )
        .children(self.conflicts(&list, &visible, cx))
        .children(self.section("sources.framework", Some("frameworkHint"), &visible.framework, &list, cx))
        .children(self.gamepad(&list, &visible, cx))
        .children(self.section("sources.camera", Some("cameraHint"), &visible.camera, &list, cx))
        .children(no_camera)
        .when(wants_mods, |page| page.child(self.mods(&list, &visible, cx)))
        .when(empty, |page| {
            let words = if self.filter == KeyFilter::Conflict && self.query.is_empty() {
                t!("desktop.efmr.noConflicts")
            } else {
                t!("common.status.noResults")
            };
            page.child(EmptyState::new(Lucide::Keyboard, words))
        })
        .when(generation.is_some(), |page| page.child(self.scripts.clone()))
    }
}
