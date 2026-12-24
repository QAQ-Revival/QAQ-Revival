//! Compares a version with the game's own resources and writes a converted or repaired copy of
//! what the user picks. The version itself stays as it is.

use std::collections::HashSet;

use qaqr_core::{
    api::arknights::{Analysis, ModName, ResourcePlan, arknights_analyze, arknights_create_copy},
    task,
};
use qaqr_ui::prelude::*;

const ROW: Pixels = px(54.);

#[derive(Default)]
enum State {
    #[default]
    Analyzing,
    Failed(SharedString),
    Ready,
    Creating,
    Created(SharedString),
}

struct Tools {
    owner: ModName,
    state: State,
    report: Option<Analysis>,
    selected: HashSet<String>,
    list: VirtualState,
    error: Option<SharedString>,
}

/// Opens the sheet for a version.
pub fn open(owner: ModName, title: SharedString, window: &mut Window, cx: &mut App) {
    let subtitle = format!("{} · {title}", owner.character_name);
    let view = cx.new(|cx| {
        let mut tools = Tools {
            owner,
            state: State::Analyzing,
            report: None,
            selected: HashSet::new(),
            list: VirtualState::new(cx),
            error: None,
        };
        tools.analyze(cx);
        tools
    });
    let (state, buttons) = (view.clone(), view.clone());
    Sheet::new(t!("arknights.tools"))
        .subtitle(subtitle)
        .width(px(620.))
        .fill()
        .body(view)
        .before_close(move |_, cx| !matches!(state.read(cx).state, State::Creating))
        .buttons(move |_, cx| buttons.read(cx).buttons(&buttons))
        .open(window, cx);
}

/// What is worth taking: everything of loose resources that is not from the Android client, and
/// of a whole bundle only what matches one outfit and differs.
fn preselect(report: &Analysis) -> HashSet<String> {
    let scopes: HashSet<_> = report.plans.iter().map(|plan| &plan.appearance_section_id).collect();
    let is_wanted = |plan: &&ResourcePlan| {
        (!plan.android_stock && !report.is_bundle)
            || (scopes.len() == 1 && plan.matched && plan.comparison != "identical" && !plan.extra_texture)
    };
    report.plans.iter().filter(is_wanted).map(|plan| plan.id.clone()).collect()
}

impl Tools {
    fn analyze(&mut self, cx: &mut Context<Self>) {
        self.state = State::Analyzing;
        self.error = None;
        let owner = self.owner.clone();
        cx.spawn(async move |this, cx| {
            let report = task::attempt(move || arknights_analyze(&owner)).await;
            let _ = this.update(cx, |this, cx| {
                match report {
                    Ok(report) => {
                        this.selected = preselect(&report);
                        this.report = Some(report);
                        this.state = State::Ready;
                    }
                    Err(error) => this.state = State::Failed(error.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        let Some(report) = self.report.as_ref().filter(|_| matches!(self.state, State::Ready)) else { return };
        let token = report.token.clone();
        let wanted = report.plans.iter().filter(|plan| self.selected.contains(&plan.id));
        let selected: Vec<_> = wanted.map(|plan| plan.id.clone()).collect();
        self.state = State::Creating;
        self.error = None;
        cx.spawn(async move |this, cx| {
            let made = task::attempt(move || arknights_create_copy(&token, Some(&selected))).await;
            let _ = this.update(cx, |this, cx| {
                match made {
                    Ok(made) => {
                        let name = made.name.mod_name.replace('›', " · ");
                        this.state = State::Created(t!("arknights.created", name = name, count = made.count).into());
                    }
                    Err(error) => {
                        this.state = State::Ready;
                        this.error = Some(error.to_string().into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn buttons(&self, view: &Entity<Self>) -> Vec<DialogButton> {
        let working = matches!(self.state, State::Analyzing | State::Creating);
        let is_bundle = self.report.as_ref().is_some_and(|report| report.is_bundle);
        let collides = self.report.as_ref().is_some_and(|report| !report.collisions.is_empty());
        let ready = matches!(self.state, State::Ready) && !self.selected.is_empty() && !collides;
        let (again, create) = (view.clone(), view.clone());
        vec![
            DialogButton::new(t!("arknights.analyzeAgain"))
                .leading()
                .keep_open()
                .disabled(working)
                .on_click(move |_, cx| again.update(cx, |this, cx| this.analyze(cx))),
            DialogButton::close(),
            DialogButton::new(if is_bundle { t!("arknights.convert") } else { t!("arknights.repair") })
                .primary()
                .keep_open()
                .busy(matches!(self.state, State::Creating))
                .disabled(!ready)
                .on_click(move |_, cx| create.update(cx, |this, cx| this.create(cx))),
        ]
    }

    fn select(&mut self, ids: impl Iterator<Item = String>, on: bool, cx: &mut Context<Self>) {
        for id in ids {
            if on {
                self.selected.insert(id);
            } else {
                self.selected.remove(&id);
            }
        }
        cx.notify();
    }

    fn row(&mut self, at: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let Some((report, plan)) = self.report.as_ref().and_then(|report| Some((report, report.plans.get(at)?))) else {
            return div().into_any_element();
        };
        let name = if plan.resource.is_empty() { &plan.target } else { &plan.resource };
        let section = report.sections.iter().find(|section| section.id == plan.appearance_section_id);
        let place = [section.map(|section| section.name.as_str()).unwrap_or_default(), &plan.bundle];
        let place: Vec<_> = place.into_iter().filter(|text| !text.is_empty()).collect();
        // The author's name for it goes first where the game calls it something else.
        let renamed = !plan.asset.is_empty() && plan.asset != *name;
        let line = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .when(renamed, |line| {
                line.child(div().min_w_0().truncate().text_color(tokens.fg2).child(plan.asset.clone())).child(icon(
                    Lucide::ArrowRight,
                    px(14.),
                    tokens.fg3,
                ))
            })
            .child(div().min_w_0().truncate().child(name.clone()));
        let compared = match plan.comparison.as_str() {
            _ if plan.android_stock => "androidStock",
            known @ ("identical" | "different") => known,
            _ => "unknown",
        };
        let id = plan.id.clone();
        div()
            .size_full()
            .px(px(4.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                Checkbox::new("include", self.selected.contains(&plan.id))
                    .disabled(!matches!(self.state, State::Ready))
                    .on_change(
                        cx.listener(move |this, on: &bool, _, cx| this.select(std::iter::once(id.clone()), *on, cx)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(line)
                    .child(div().truncate().text_size(text::SMALL).text_color(tokens.fg3).child(place.join(" · "))),
            )
            .child(Badge::new(t!(&format!("arknights.comparison.{compared}"))).tone(if compared == "different" {
                Tone::Accent
            } else {
                Tone::Neutral
            }))
            .into_any_element()
    }

    fn outfits(&self, report: &Analysis, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let locked = !matches!(self.state, State::Ready);
        let sections = report.sections.iter().enumerate().filter_map(|(at, section)| {
            let own = report.plans.iter().filter(|plan| plan.appearance_section_id == section.id);
            let ids: Vec<_> = own.map(|plan| plan.id.clone()).collect();
            let chosen = ids.iter().filter(|id| self.selected.contains(*id)).count();
            (!ids.is_empty()).then(|| {
                let count = ids.len();
                Checkbox::new(("outfit", at), chosen == count)
                    .mixed(chosen > 0 && chosen < count)
                    .label(format!("{} ({count})", section.name))
                    .disabled(locked)
                    .on_change(cx.listener(move |this, on: &bool, _, cx| this.select(ids.iter().cloned(), *on, cx)))
                    .into_any_element()
            })
        });
        sections.collect()
    }
}

impl Render for Tools {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let hint = div().text_color(tokens.fg3).child(t!("arknights.copyHint"));
        let status = match &self.state {
            State::Analyzing => Some((t!("arknights.analyzing"), true)),
            State::Creating => Some((t!("arknights.creating"), true)),
            _ => None,
        };
        let page = div().size_full().flex().flex_col().gap(px(12.)).child(hint).children(status.map(|(text, _)| {
            div().flex().items_center().gap(px(8.)).text_color(tokens.fg2).child(Spinner::new()).child(text)
        }));
        if let State::Failed(error) = &self.state {
            let view = cx.weak_entity();
            return page.child(InlineError::new(error.clone()).on_retry(move |_, cx| {
                let _ = view.update(cx, |this, cx| this.analyze(cx));
            }));
        }
        let created = if let State::Created(text) = &self.state { Some(text.clone()) } else { None };
        let Some(report) = &self.report else { return page };
        let outfits = self.outfits(report, cx);
        let collisions: Vec<_> =
            report.collisions.iter().map(|collision| t!("arknights.errors.collision", name = collision.key)).collect();
        let summary =
            t!("arknights.summary", count = report.plans.len(), matched = report.matched, renamed = report.renamed);
        let ready = matches!(self.state, State::Ready);
        page.children(self.error.clone().map(|error| Notice::new(Tone::Danger, error)))
            .children(created.map(|text| Notice::new(Tone::Success, text)))
            .children(collisions.into_iter().map(|text| Notice::new(Tone::Danger, text)))
            .children((!report.warnings.is_empty()).then(|| Notice::new(Tone::Warning, report.warnings.join("\n"))))
            .child(div().child(summary))
            .when(report.is_bundle, |page| {
                page.child(div().text_color(tokens.fg3).child(t!("arknights.selectionHint")))
            })
            .child(div().flex().flex_wrap().gap(px(14.)).children(outfits))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Button::new("differences", t!("arknights.selectDifferences"))
                            .small()
                            .disabled(!ready)
                            .on_click(cx.listener(|this, _, _, cx| {
                                let plans = this.report.iter().flat_map(|report| &report.plans);
                                this.selected = plans
                                    .filter(|plan| plan.comparison != "identical")
                                    .map(|plan| plan.id.clone())
                                    .collect();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("none", t!("arknights.clearSelection")).small().ghost().disabled(!ready).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.selected.clear();
                                cx.notify();
                            }),
                        ),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(text::SMALL)
                            .text_color(tokens.fg3)
                            .child(t!("arknights.selectedCount", count = self.selected.len())),
                    ),
            )
            .child(div().flex_1().min_h(px(160.)).rounded(radius::CONTROL).bg(tokens.control).child(
                VirtualList::new("plans", &self.list, report.plans.len(), cx.processor(Self::row)).item_height(ROW),
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::{Analysis, ResourcePlan, preselect};

    #[test]
    fn only_what_is_the_authors_own_is_selected_at_first() {
        let plan = |id: &str, section: &str, comparison: &str, stock: bool| ResourcePlan {
            id: id.into(),
            matched: true,
            comparison: comparison.into(),
            android_stock: stock,
            appearance_section_id: section.into(),
            ..Default::default()
        };
        let report = |is_bundle: bool, plans: Vec<ResourcePlan>| Analysis {
            token: String::new(),
            is_bundle,
            plans,
            matched: 0,
            renamed: 0,
            warnings: Vec::new(),
            sections: Vec::new(),
            collisions: Vec::new(),
        };
        let ids = |report: &Analysis| {
            let mut ids: Vec<_> = preselect(report).into_iter().collect();
            ids.sort();
            ids
        };
        let loose = vec![plan("a", "base", "identical", false), plan("b", "skin", "different", true)];
        assert_eq!(ids(&report(false, loose.clone())), ["a"]);
        assert!(ids(&report(true, loose)).is_empty(), "a pack of several outfits is left to the user");
        let single = vec![plan("a", "base", "identical", false), plan("b", "base", "different", true)];
        assert_eq!(ids(&report(true, single)), ["b"]);
    }
}
