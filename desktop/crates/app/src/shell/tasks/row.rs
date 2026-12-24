//! One task in the list.

use qaqr_ui::prelude::*;

/// How a task stands, drawn at its left.
pub enum Mark {
    /// Runs, with how much is done when that is known.
    Running(Option<f32>),
    Paused(f32),
    Waiting,
    /// Needs an answer before it goes on.
    Question,
    Done,
    Failed,
    Canceled,
}

/// `[mark] name          [actions]`
/// `       what it does now`
#[derive(IntoElement)]
pub struct Row {
    id: SharedString,
    name: SharedString,
    mark: Mark,
    icon: Lucide,
    /// Short facts, joined on one line.
    facts: Vec<String>,
    notes: Vec<(Tone, SharedString)>,
    actions: Vec<AnyElement>,
    below: Option<AnyElement>,
}

impl Row {
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>, icon: Lucide, mark: Mark) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            mark,
            icon,
            facts: Vec::new(),
            notes: Vec::new(),
            actions: Vec::new(),
            below: None,
        }
    }
    pub fn fact(mut self, fact: impl Into<Option<String>>) -> Self {
        self.facts.extend(fact.into().filter(|fact| !fact.is_empty()));
        self
    }
    pub fn note(mut self, tone: Tone, note: impl Into<SharedString>) -> Self {
        self.notes.push((tone, note.into()));
        self
    }
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
    pub fn below(mut self, element: impl IntoElement) -> Self {
        self.below = Some(element.into_any_element());
        self
    }
}

impl Mark {
    fn render(self, name: Lucide, tokens: &Tokens) -> AnyElement {
        let symbol = |name: Lucide, tone: Tone| {
            div()
                .size(px(34.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(tone.fill(tokens))
                .child(icon(name, px(16.), tone.color(tokens)))
                .into_any_element()
        };
        let ring = |fraction: f32, tone: Tone| {
            div()
                .relative()
                .size(px(34.))
                .flex()
                .items_center()
                .justify_center()
                .child(div().absolute().inset_0().child(ProgressRing::new(fraction).size(px(34.)).tone(tone)))
                .child(icon(name, px(14.), tone.color(tokens)))
                .into_any_element()
        };
        match self {
            Mark::Running(Some(fraction)) => ring(fraction, Tone::Accent),
            Mark::Running(None) => div()
                .size(px(34.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(tokens.accent_soft)
                .child(Spinner::new().color(tokens.accent_text))
                .into_any_element(),
            Mark::Paused(fraction) => ring(fraction, Tone::Warning),
            Mark::Waiting => symbol(Lucide::Clock, Tone::Neutral),
            Mark::Question => symbol(Lucide::CircleQuestionMark, Tone::Warning),
            Mark::Done => symbol(Lucide::Check, Tone::Success),
            Mark::Failed => symbol(Lucide::CircleAlert, Tone::Danger),
            Mark::Canceled => symbol(Lucide::Ban, Tone::Neutral),
        }
    }
}

impl RenderOnce for Row {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let facts = self.facts.join(" · ");
        div()
            .id(self.id)
            .flex()
            .flex_col()
            .px(px(10.))
            .py(px(8.))
            .rounded(radius::CARD)
            .hover(|style| style.bg(tokens.hover))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(div().flex_none().child(self.mark.render(self.icon, &tokens)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .id("name")
                                    .truncate()
                                    .text_color(tokens.fg)
                                    .tooltip(qaqr_ui::label::tooltip(self.name.clone()))
                                    .child(self.name),
                            )
                            .when(!facts.is_empty(), |column| {
                                column.child(div().truncate().text_size(text::SMALL).text_color(tokens.fg3).child(facts))
                            }),
                    )
                    .child(div().flex().flex_none().items_center().gap(px(2.)).children(self.actions)),
            )
            .children(self.notes.into_iter().map(|(tone, note)| {
                let color = if tone == Tone::Neutral { tokens.fg3 } else { tone.color(&tokens) };
                div().pl(px(46.)).pt(px(2.)).text_size(text::SMALL).text_color(color).child(note)
            }))
            .children(self.below.map(|below| div().pl(px(46.)).pt(px(8.)).child(below)))
    }
}
