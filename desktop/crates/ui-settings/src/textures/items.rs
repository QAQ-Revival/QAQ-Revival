//! The textures worth handling, what would become of them, and the bar that does it.

use qaqr_core::api::maintenance::{self, ConverterStatus, Flag, Steps, TextureKind};
use qaqr_ui::{collection::VirtualList, prelude::*, surface::hairline};

use super::{TexturesPage, Work, change, label};
use crate::{BAR, work::bytes};

const ROW: Pixels = px(54.);
const ACTIONS: Pixels = px(62.);
const SIZE: Pixels = px(92.);
const FORMAT: Pixels = px(104.);
const MEMORY: Pixels = px(76.);
const CHANGE: Pixels = px(150.);

type Step = (&'static str, fn(&mut Steps) -> &mut bool);

const STEPS: [Step; 3] = [
    ("compress", |steps| &mut steps.compress),
    ("downscale", |steps| &mut steps.downscale),
    ("mips", |steps| &mut steps.mips),
];

impl TexturesPage {
    /// The whole page scrolls as one list: the estimate and the choices, the textures, the backups.
    pub(super) fn items(&mut self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bar = if self.has_actions() { ACTIONS } else { px(0.) };
        VirtualList::new(
            "textures",
            &self.list,
            self.listed.len(),
            cx.processor(|page, index: usize, _, cx| page.item(index, cx)),
        )
        .item_height(ROW)
        .gap(px(0.))
        .padding(px(24.))
        .top(BAR - px(16.))
        .bottom(bar + px(32.))
        .header(self.header(tokens, cx))
        .footer(self.runs(tokens, cx))
    }

    fn header(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let report = self.report.get();
        let busy = self.working.is_some();
        let filter = Flag::ALL
            .into_iter()
            .fold(Segmented::new("texture-filter", self.filter).option(None, label("filterAll")), |choice, flag| {
                choice.option(Some(flag), flag.label())
            });
        let converter = report.and_then(|report| match report.converter {
            ConverterStatus::Ready { .. } => None,
            ConverterStatus::Missing => Some(label("backendMissing")),
            ConverterStatus::WrongChecksum => Some(label("backendChecksum")),
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(28.))
            .children(report.map(|report| self.budget(report, tokens)))
            .child(SettingGroup::new(label("itemsTitle")).children(STEPS.iter().map(|(name, step)| {
                let (mut steps, step) = (self.steps, *step);
                let on = *step(&mut steps);
                SettingRow::new(*name, label(&format!("steps.{name}")))
                    .description(label(&format!("steps.{name}Hint")))
                    .control(
                        Switch::new(("step", *name as *const str as *const u8 as usize), on).disabled(busy).on_change(
                            cx.listener(move |page, on: &bool, _, cx| {
                                let mut steps = page.steps;
                                *step(&mut steps) = *on;
                                page.set_steps(steps, cx);
                            }),
                        ),
                    )
            })))
            .children(converter.map(|text| Notice::new(Tone::Warning, text)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(div().flex().child(filter.on_change(cx.listener(|page, flag: &Option<Flag>, _, cx| {
                        page.filter = *flag;
                        page.sift();
                        cx.notify();
                    }))))
                    .child(self.columns(tokens, cx)),
            )
    }

    fn columns(&self, tokens: &Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (mut all, mut some) = (0, 0);
        for path in self.convertible() {
            all += 1;
            some += usize::from(self.selected.contains(path));
        }
        let whole = all > 0 && some == all;
        let cell = |width: Pixels, name: &str| div().w(width).flex_none().text_right().child(label(name));
        div()
            .w_full()
            .flex()
            .flex_col()
            .text_size(text::SMALL)
            .text_color(tokens.fg3)
            .child(
                div()
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        Checkbox::new("select-all", whole)
                            .mixed(some > 0 && !whole)
                            .disabled(self.working.is_some() || !self.can_convert() || all == 0)
                            .on_change(cx.listener(|page, on: &bool, _, cx| {
                                page.selected =
                                    if *on { page.convertible().cloned().collect() } else { Default::default() };
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1().child(label("columnTexture")))
                    .child(cell(SIZE, "columnSize"))
                    .child(cell(FORMAT, "columnFormat"))
                    .child(cell(MEMORY, "columnMemory"))
                    .child(cell(CHANGE, "columnChange")),
            )
            .child(hairline(tokens))
            .when(self.listed.is_empty(), |table| table.child(div().py(px(18.)).child(label("empty"))))
    }

    fn item(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let found = self
            .listed
            .get(index)
            .and_then(|index| Some((self.report.get()?.items.get(*index)?, self.outcomes.get(*index)?)));
        let Some((texture, outcome)) = found else { return div().into_any_element() };
        let small = |text: String| div().truncate().text_size(text::TINY).text_color(tokens.fg3).child(text);
        let cell = |width: Pixels| div().w(width).flex_none().flex().flex_col().items_end().gap(px(1.));
        let owner = format!("{} / {}", texture.character, texture.mod_name);
        let owner =
            if texture.loader_label.is_empty() { owner } else { format!("{} · {owner}", texture.loader_label) };
        let path = texture.path.clone();
        let result = match &outcome.plan {
            None => cell(CHANGE).child(
                small(outcome.reason.unwrap_or(maintenance::Reason::NothingToDo).label())
                    .max_w_full()
                    .whitespace_normal(),
            ),
            Some(plan) => {
                let mut parts = Vec::new();
                if texture.format.is_none_or(|format| format.name != plan.format) {
                    parts.push(t!("settings.textures.planFormat", format = plan.format));
                }
                if (plan.width, plan.height) != (texture.width, texture.height) {
                    parts.push(t!("settings.textures.planResize", width = plan.width, height = plan.height));
                }
                if plan.mips > texture.mips {
                    parts.push(label("planMips"));
                }
                let color = if outcome.saving >= 0 { tokens.success } else { tokens.warning };
                cell(CHANGE)
                    .child(div().text_color(color).child(change(outcome.saving)))
                    .child(small(parts.join(" · ")).max_w_full())
            }
        };
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(tokens.line)
            .child(
                Checkbox::new(("texture", index), self.selected.contains(&path))
                    .disabled(self.working.is_some() || !self.can_convert() || outcome.plan.is_none())
                    .on_change(cx.listener(move |page, on: &bool, _, cx| {
                        if *on {
                            page.selected.insert(path.clone());
                        } else {
                            page.selected.remove(&path);
                        }
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("name")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .tooltip(qaqr_ui::label::tooltip(texture.path.display().to_string()))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().min_w_0().truncate().child(texture.relative.clone()))
                            .children(texture.flags.iter().map(|flag| {
                                div().flex_none().text_size(text::TINY).text_color(tokens.warning).child(flag.label())
                            })),
                    )
                    .child(small(owner)),
            )
            .child(cell(SIZE).child(format!("{}×{}", texture.width, texture.height)))
            .child(
                cell(FORMAT)
                    .child(div().truncate().child(texture.format.map_or("—", |format| format.name)))
                    .when(texture.kind == TextureKind::Dds, |cell| cell.child(small(format!("Mip {}", texture.mips)))),
            )
            .child(cell(MEMORY).child(bytes(texture.vram)))
            .child(result)
            .into_any_element()
    }

    fn has_actions(&self) -> bool {
        self.working == Some(Work::Convert) || !self.selected.is_empty()
    }

    /// Rises from the lower edge once something is picked, and shows how far the work is.
    pub(super) fn actions(&self, tokens: &Tokens, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if !self.has_actions() {
            return None;
        }
        let report = self.report.get()?;
        let bar = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(ACTIONS)
            .occlude()
            .px(px(24.))
            .flex()
            .items_center()
            .gap(px(14.))
            .rounded_b(radius::ISLAND - px(1.))
            .border_t_1()
            .border_color(tokens.line)
            .bar(tokens);
        if self.working == Some(Work::Convert) {
            let (done, total) = self.progress.as_ref().map_or((0, self.selected.len()), |now| (now.done, now.total));
            return Some(
                bar.child(t!("settings.textures.progress", done = done, total = total))
                    .child(div().flex_1().child(ProgressBar::new(done as f32 / total.max(1) as f32)))
                    .child(Button::new("stop", label("stop")).on_click(cx.listener(|_, _, _, cx| {
                        crate::work::act(cx, || Ok(maintenance::textures_cancel()), |_, _, _| ());
                    }))),
            );
        }
        let saving: i64 = report
            .items
            .iter()
            .zip(&self.outcomes)
            .filter(|(texture, _)| self.selected.contains(&texture.path))
            .map(|(_, outcome)| outcome.saving)
            .sum();
        Some(
            bar.child(div().flex_1().text_color(tokens.fg2).child(t!(
                "settings.textures.selected",
                count = self.selected.len(),
                size = change(saving)
            )))
            .child(Button::new("clear-selection", t!("common.actions.clearSelection")).ghost().on_click(cx.listener(
                |page, _, _, cx| {
                    page.selected.clear();
                    cx.notify();
                },
            )))
            .child(
                Button::new("convert", label("optimize"))
                    .primary()
                    .disabled(self.working.is_some())
                    .on_click(cx.listener(|page, _, _, cx| page.convert(cx))),
            ),
        )
    }
}
