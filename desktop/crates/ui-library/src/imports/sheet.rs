//! The sheet an import is shown in: how far it is, what is asked, and the way on.

use std::{collections::BTreeMap, rc::Rc};

use qaqr_core::api::imports::ImportMode;
use qaqr_ui::{prelude::*, session::LibraryTarget};

use super::{
    choose::Choice,
    confirm::Naming,
    flow::{FlowEvent, ImportFlow, Phase},
    result::Using,
};
use crate::{
    characters::CharacterPicker,
    library::{Library, LibraryExt as _},
};

pub(super) const WIDTH: Pixels = px(660.);
/// The space at both sides of everything in the sheet.
const EDGE: Pixels = px(20.);
/// The same for a list, whose rows have 12 of it themselves.
pub(super) const INSET: Pixels = px(8.);

pub struct ImportSheet {
    pub(super) flow: Entity<ImportFlow>,
    pub(super) library: Entity<Library>,
    pub(super) list: VirtualState,
    pub(super) choices: Rc<Vec<Choice>>,
    pub(super) passwords: BTreeMap<usize, SharedString>,
    pub(super) naming: Option<Naming>,
    /// The open list of characters and the row it belongs to.
    pub(super) picker: Option<(Option<usize>, Entity<CharacterPicker>)>,
    pub(super) using: Using,
}

impl ImportSheet {
    pub(super) fn new(flow: Entity<ImportFlow>, cx: &mut Context<Self>) -> Self {
        cx.observe(&flow, |this, flow, cx| {
            let flow = flow.read(cx);
            if flow.phase == Phase::Choose {
                this.choices = Rc::new(Choice::list(&flow.items));
            }
            cx.notify();
        })
        .detach();
        cx.subscribe(&flow, |this, _, _: &FlowEvent, _| {
            this.list.scroll_to_top();
            this.naming = None;
            this.picker = None;
            this.passwords.clear();
        })
        .detach();
        Self {
            flow,
            library: cx.library(),
            list: VirtualState::new(cx),
            choices: Rc::default(),
            passwords: BTreeMap::new(),
            naming: None,
            picker: None,
            using: Using::default(),
        }
    }

    /// The main action of the present question. Enter does it too.
    pub(super) fn go_on(&mut self, cx: &mut Context<Self>) {
        match self.flow.read(cx).phase {
            Phase::Choose => self.flow.update(cx, |flow, cx| flow.prepare(cx)),
            Phase::Confirm => self.flow.update(cx, |flow, cx| flow.install(cx)),
            Phase::Passwords => {
                let given = std::mem::take(&mut self.passwords);
                let given = given.into_iter().filter(|(_, password)| !password.is_empty());
                let given = given.map(|(index, password)| (index, password.to_string())).collect();
                self.flow.update(cx, |flow, cx| flow.answer(given, cx));
            }
            _ => {}
        }
    }

    fn question(&self, cx: &App) -> String {
        let flow = self.flow.read(cx);
        match flow.phase {
            Phase::Source => t!("characters.import.title"),
            Phase::Scanning => t!("characters.import.title"),
            Phase::Choose => t!("desktop.import.which"),
            Phase::Preparing => t!("desktop.import.preparing"),
            Phase::Passwords => t!("characters.import.passwordRequired"),
            Phase::Confirm => t!("desktop.import.where"),
            Phase::Installing => t!("desktop.import.installing"),
            Phase::Done => {
                let failed = flow.outcomes.iter().filter(|outcome| outcome.error.is_some()).count();
                match (flow.outcomes.len() - failed, failed) {
                    (done, 0) => t!("desktop.import.done", count = done),
                    (done, failed) => t!("characters.import.resultSummary", filterCount = done, otherFilterCount = failed),
                }
            }
        }
    }

    /// The line below the question: how much there is, or what to know before answering.
    fn summary(&self, cx: &App) -> Option<String> {
        let flow = self.flow.read(cx);
        match flow.phase {
            Phase::Choose => {
                let (all, chosen) = Choice::totals(&self.choices, &flow.items);
                let counts = t!("characters.import.previewSummary", previewItemsCount = all, filterCount = chosen);
                Some(if flow.origin.is_empty() { counts } else { format!("{counts} · {}", flow.origin) })
            }
            Phase::Preparing => Some(format!("{} / {}", flow.prepared_count(), flow.steps.len())),
            Phase::Passwords => {
                Some(t!("characters.import.passwordHelp", ready = flow.ready, count = flow.questions.len()))
            }
            Phase::Confirm => {
                let all = flow.rows.iter().filter(|row| row.is_ready()).count();
                let chosen = flow.chosen_rows().count();
                Some(t!("characters.import.previewSummary", previewItemsCount = all, filterCount = chosen))
            }
            _ => None,
        }
    }

    /// Four short lines: choosing, unpacking, filing, installing.
    fn steps(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let flow = self.flow.read(cx);
        let part = |done: usize, all: usize| if all == 0 { 0. } else { done as f32 / all as f32 };
        let reached = match flow.phase {
            Phase::Source | Phase::Scanning => 0.,
            Phase::Choose => 0.5,
            Phase::Preparing => 1. + part(flow.prepared_count(), flow.steps.len()),
            Phase::Passwords => 1.5,
            Phase::Confirm => 2.5,
            Phase::Installing => 3. + part(flow.progress.done, flow.progress.total),
            Phase::Done => 4.,
        };
        let reached = animate("import-step", reached, qaqr_ui::motion::SLOW, window, cx);
        div().flex().gap(px(4.)).children((0..4).map(|step| {
            let filled = (reached - step as f32).clamp(0., 1.);
            div()
                .flex_1()
                .h(px(3.))
                .rounded_full()
                .bg(tokens.control_hover)
                .child(div().h_full().w(relative(filled)).rounded_full().bg(tokens.accent))
        }))
    }

    fn head(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tokens = cx.tokens().clone();
        let phase = self.flow.read(cx).phase;
        let steps = self.steps(window, cx);
        let summary = self.summary(cx);
        let bar = if phase == Phase::Confirm { self.target_bar(cx).map(IntoElement::into_any_element) } else { None };
        let check = match phase {
            Phase::Choose => {
                let (all, chosen) = Choice::totals(&self.choices, &self.flow.read(cx).items);
                Some((all, chosen))
            }
            Phase::Confirm => {
                let flow = self.flow.read(cx);
                Some((flow.rows.iter().filter(|row| row.is_ready()).count(), flow.chosen_rows().count()))
            }
            _ => None,
        };
        let check = check.filter(|(all, _)| *all > 1).map(|(all, chosen)| {
            Checkbox::new("all", chosen == all).mixed(chosen > 0 && chosen < all).on_change(cx.listener(
                move |this, checked: &bool, _, cx| {
                    let checked = *checked;
                    this.flow.update(cx, |flow, cx| match flow.phase {
                        Phase::Choose => flow.select_all_items(checked, cx),
                        _ => flow.select_all_rows(checked, cx),
                    });
                },
            ))
        });
        let warning = self.flow.read(cx).error.clone();
        let pack = phase == Phase::Confirm
            && self.flow.read(cx).chosen_rows().any(|row| row.item.mode == ImportMode::Integrated);
        div()
            .flex_none()
            .px(EDGE)
            .pt(px(16.))
            .pb(px(12.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .border_b_1()
            .border_color(tokens.line)
            .child(steps)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(theme::FONT_DISPLAY)
                            .text_size(text::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.question(cx)),
                    )
                    .child(
                        // The cross itself ends at the edge, not the round button around it.
                        div().mr(px(-12.)).child(
                            IconButton::new("close", Lucide::X, t!("common.actions.close"))
                                .on_click(|_, window, cx| super::dismiss(window, cx)),
                        ),
                    ),
            )
            .when(summary.is_some() || check.is_some() || bar.is_some(), |head| {
                head.child(
                    div()
                        .min_h(px(28.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .children(check)
                        .children(summary.map(|summary| {
                            div().flex_1().min_w_0().truncate().text_size(text::SMALL).text_color(tokens.fg2).child(summary)
                        }))
                        .children(bar),
                )
            })
            .when_some(warning, |head, warning| head.child(Notice::new(Tone::Danger, warning)))
            .when(pack, |head| head.child(Notice::new(Tone::Warning, t!("desktop.import.packReplaces"))))
    }

    fn foot(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let tokens = cx.tokens().clone();
        let phase = self.flow.read(cx).phase;
        let stopping = self.flow.read(cx).is_stopping();
        let mut left: Vec<AnyElement> = Vec::new();
        let mut right: Vec<AnyElement> = Vec::new();
        let cancel = |label: String| Button::new("cancel", label).on_click(|_, window, cx| super::close(window, cx));
        let go = |label: String, enabled: bool, cx: &mut Context<Self>| {
            Button::new("go", label).primary().disabled(!enabled).on_click(cx.listener(|this, _, _, cx| this.go_on(cx)))
        };
        match phase {
            Phase::Source | Phase::Scanning => return None,
            Phase::Choose => {
                let (_, chosen) = Choice::totals(&self.choices, &self.flow.read(cx).items);
                let add = Button::new("add", t!("desktop.import.addMore")).ghost().icon(Lucide::Plus);
                left.push(div().ml(px(-17.)).child(add.menu(view_menu(cx, Self::sources))).into_any_element());
                right.push(cancel(t!("common.actions.cancel")).into_any_element());
                right.push(go(t!("desktop.import.goOn", count = chosen), chosen > 0, cx).into_any_element());
            }
            Phase::Preparing | Phase::Installing => {
                let stop = Button::new("stop", t!("desktop.import.stop"))
                    .ghost()
                    .loading(stopping)
                    .on_click(cx.listener(|this, _, _, cx| this.flow.update(cx, |flow, cx| flow.stop(cx))));
                left.push(div().ml(px(-14.)).child(stop).into_any_element());
                right.push(
                    Button::new("aside", t!("desktop.import.aside"))
                        .icon(Lucide::PanelRightClose)
                        .on_click(|_, window, cx| super::dismiss(window, cx))
                        .into_any_element(),
                );
            }
            Phase::Passwords => {
                let filled = self.passwords.values().any(|password| !password.is_empty());
                right.push(
                    Button::new("skip", t!("characters.import.passwordSkip"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.passwords.clear();
                            this.go_on(cx);
                        }))
                        .into_any_element(),
                );
                right.push(go(t!("characters.import.passwordContinue"), filled, cx).into_any_element());
            }
            Phase::Confirm => {
                let chosen = self.flow.read(cx).chosen_rows().count();
                let unmatched = self.unmatched(cx);
                if unmatched > 0 {
                    left.push(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(text::SMALL)
                            .text_color(tokens.warning)
                            .child(icon(Lucide::CircleQuestionMark, px(14.), tokens.warning))
                            .child(t!("desktop.import.unmatched", count = unmatched))
                            .into_any_element(),
                    );
                }
                right.push(cancel(t!("common.actions.cancel")).into_any_element());
                right.push(go(t!("characters.import.startInstallation", count = chosen), chosen > 0, cx).into_any_element());
            }
            Phase::Done => {
                let versions = self.new_versions(cx).len();
                if versions > 0 {
                    let (label, done) = match self.using {
                        Using::Done(Some(count)) => (t!("arknights.parts.activeVersions", count = count), true),
                        Using::Done(None) => (t!("arknights.version.allUsed", count = versions), true),
                        _ => (t!("arknights.version.useAll", count = versions), false),
                    };
                    left.push(
                        Button::new("use-all", label)
                            .disabled(done)
                            .loading(self.using == Using::Running)
                            .on_click(cx.listener(|this, _, window, cx| this.use_versions(None, window, cx)))
                            .into_any_element(),
                    );
                }
                if let Some(result) = self.only_place(cx) {
                    let open = matches!(cx.session().read(cx).route(), Route::Library(LibraryTarget { character: Some(name), .. })
                        if name.as_ref() == result.character_name);
                    if !open {
                        right.push(
                            Button::new("show", t!("desktop.import.show", name = result.character_name))
                                .on_click(cx.listener(move |this, _, window, cx| this.show_installed(&result, window, cx)))
                                .into_any_element(),
                        );
                    }
                }
                right.push(
                    Button::new("finish", t!("common.actions.finish"))
                        .primary()
                        .on_click(|_, window, cx| super::close(window, cx))
                        .into_any_element(),
                );
            }
        }
        Some(
            div()
                .flex_none()
                .px(EDGE)
                .py(px(14.))
                .flex()
                .items_center()
                .gap(px(8.))
                .border_t_1()
                .border_color(tokens.line)
                .children(left)
                .child(div().flex_1())
                .children(right),
        )
    }
}

impl Render for ImportSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let head = self.head(window, cx);
        let body = match self.flow.read(cx).phase {
            Phase::Source => self.source(cx),
            Phase::Scanning => self.looking(cx),
            Phase::Choose => self.choose(cx),
            Phase::Preparing => self.preparing(cx),
            Phase::Passwords => self.passwords(cx),
            Phase::Confirm => self.confirm(cx),
            Phase::Installing => self.installing(cx),
            Phase::Done => self.result(cx),
        };
        let foot = self.foot(cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(head)
            .child(div().relative().flex_1().min_h_0().child(body))
            .children(foot)
            .on_drop(cx.listener(|this, files: &ExternalPaths, _, cx| {
                let paths = files.paths().to_vec();
                this.flow.update(cx, |flow, cx| flow.add_paths(paths, cx));
            }))
    }
}
