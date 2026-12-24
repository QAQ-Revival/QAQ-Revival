//! What is being unpacked, which passwords are missing, and how far the install is.

use qaqr_core::api::imports::PrepareStatus;
use qaqr_ui::{label::tooltip, prelude::*};

use super::sheet::{INSET, ImportSheet};

fn percent(done: usize, total: usize) -> Option<f32> {
    (total > 0).then(|| done as f32 / total as f32)
}

impl ImportSheet {
    pub(super) fn preparing(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let count = self.flow.read(cx).steps.len();
        VirtualList::new("steps", &self.list, count, cx.processor(Self::step))
            .item_height(px(46.))
            .padding(INSET)
            .into_any_element()
    }

    fn step(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let Some(step) = self.flow.read(cx).steps.get(index) else { return div().into_any_element() };
        let error = step.error.clone().unwrap_or_default();
        let known = percent(step.current_bytes as usize, step.total_bytes as usize);
        let running = step.status == PrepareStatus::Running;
        let sign = match step.status {
            PrepareStatus::Pending => icon(Lucide::Circle, px(16.), tokens.fg3.opacity(0.5)).into_any_element(),
            PrepareStatus::Running => match known {
                Some(fraction) => ProgressRing::new(fraction).size(px(16.)).into_any_element(),
                None => Spinner::new().into_any_element(),
            },
            PrepareStatus::Done => icon(Lucide::Check, px(16.), tokens.success).into_any_element(),
            PrepareStatus::Skipped => icon(Lucide::Minus, px(16.), tokens.fg3).into_any_element(),
            PrepareStatus::Error => icon(Lucide::X, px(16.), tokens.danger).into_any_element(),
        };
        div()
            .id("step")
            .size_full()
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(sign)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(step.status == PrepareStatus::Pending, |name| name.text_color(tokens.fg2))
                    .child(div().truncate().child(step.name.clone()))
                    .when(!error.is_empty(), |line| {
                        line.child(div().truncate().text_size(text::TINY).text_color(tokens.danger).child(error.clone()))
                    }),
            )
            .when(running && !step.message.is_empty(), |line| {
                line.child(
                    div().flex_none().text_size(text::SMALL).text_color(tokens.fg3).child(step.message.clone()),
                )
            })
            .when(!error.is_empty(), |line| line.tooltip(tooltip(error)))
            .into_any_element()
    }

    /// One field for each locked archive.
    pub(super) fn passwords(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let questions = self.flow.read(cx).questions.clone();
        let several = questions.len() > 1;
        div()
            .id("passwords")
            .size_full()
            .overflow_y_scroll()
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .children(questions.iter().enumerate().map(|(position, question)| {
                let index = question.index;
                let value = self.passwords.get(&index).cloned().unwrap_or_default();
                let field = TextField::new(("password", index), value.clone())
                    .password()
                    .when(position == 0, |field| field.autofocus())
                    .error(question.wrong.then(|| t!("characters.import.passwordWrong").into()))
                    .on_change(cx.listener(move |this, value: &SharedString, _, cx| {
                        this.passwords.insert(index, value.clone());
                        cx.notify();
                    }))
                    .on_submit(cx.listener(|this, _: &SharedString, _, cx| this.go_on(cx)));
                let label = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().min_w_0().truncate().child(question.name.clone()))
                    .when(several && !value.is_empty(), |line| {
                        line.child(
                            Button::new(("same", index), t!("desktop.import.samePassword")).small().ghost().on_click(
                                cx.listener(move |this, _, _, cx| {
                                    for question in &this.flow.read(cx).questions {
                                        this.passwords.insert(question.index, value.clone());
                                    }
                                    cx.notify();
                                }),
                            ),
                        )
                    });
                div().flex().flex_col().gap(px(6.)).child(label).child(field)
            }))
            .into_any_element()
    }

    pub(super) fn installing(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let progress = &self.flow.read(cx).progress;
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.))
            .p(px(24.))
            .child(
                div()
                    .font_family(theme::FONT_DISPLAY)
                    .text_size(text::DISPLAY)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{} / {}", progress.done, progress.total)),
            )
            .child(div().w(px(280.)).child(ProgressBar::new(percent(progress.done, progress.total))))
            .child(
                div()
                    .h(px(20.))
                    .max_w(px(420.))
                    .truncate()
                    .text_color(tokens.fg2)
                    .child(progress.current.clone()),
            )
            .into_any_element()
    }

    pub(super) fn looking(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens();
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .text_color(tokens.fg2)
            .child(Spinner::new())
            .child(t!("desktop.import.looking"))
            .into_any_element()
    }
}
