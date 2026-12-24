//! The scripts a running game has loaded, on request.

use std::ops::Range;

use qaqr_core::{api::endfield, task};
use qaqr_ui::prelude::*;

use super::text;

const ROW: Pixels = px(26.);
/// How many lines are visible at a time.
const LINES: usize = 12;

#[derive(Default)]
pub struct LoadedScripts {
    generation: u32,
    open: bool,
    /// The files of `generation`, or why they could not be read.
    files: Option<Result<Vec<SharedString>, SharedString>>,
    query: SharedString,
    /// Positions that match the search.
    found: Vec<usize>,
}

impl LoadedScripts {
    /// A reload changes the generation and with it the list.
    pub fn follow(&mut self, generation: u32) {
        if self.generation != generation {
            *self = Self { generation, ..Self::default() };
        }
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        *self = Self { generation: self.generation, ..Self::default() };
        cx.notify();
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let generation = self.generation;
        self.files = None;
        cx.spawn(async move |this, cx| {
            let answer = task::attempt(move || endfield::efmr_loaded_scripts(generation)).await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.files = Some(match answer {
                    Ok(scripts) if scripts.generation == generation => {
                        Ok(scripts.files.into_iter().map(SharedString::from).collect())
                    }
                    Ok(_) => Err(text("scripts.stale").into()),
                    Err(error) => Err(format!("{error:#}").into()),
                });
                this.search();
                cx.notify();
            });
        })
        .detach();
    }

    fn search(&mut self) {
        let query = self.query.trim().replace('/', "\\").to_lowercase();
        let Some(Ok(files)) = &self.files else { return };
        let found = files.iter().enumerate().filter(|(_, file)| file.to_lowercase().contains(&query));
        self.found = found.map(|(index, _)| index).collect();
    }

    fn list(&self, files: usize, cx: &mut Context<Self>) -> AnyElement {
        let count = t!("settings.efmrKeys.scripts.count", matched = self.found.len(), total = files);
        let tokens = cx.tokens().clone();
        let lines = cx.processor(|this, range: Range<usize>, _, cx| {
            let tokens = cx.tokens().clone();
            let Some(Ok(files)) = &this.files else { return Vec::new() };
            let shown = this.found[range].iter().map(|index| files[*index].clone());
            shown
                .map(|file| {
                    div()
                        .h(ROW)
                        .flex()
                        .items_center()
                        .font_family(theme::FONT_MONO)
                        .text_size(text::SMALL)
                        .text_color(tokens.fg2)
                        .child(div().min_w_0().truncate().child(file))
                })
                .collect()
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div().flex_1().child(
                            SearchField::new("script-search", self.query.clone())
                                .placeholder(text("scripts.search"))
                                .on_change(cx.listener(|this, query: &SharedString, _, cx| {
                                    this.query = query.clone();
                                    this.search();
                                    cx.notify();
                                })),
                        ),
                    )
                    .child(div().flex_none().text_size(text::SMALL).text_color(tokens.fg3).child(count)),
            )
            .child(
                uniform_list("scripts", self.found.len(), lines).h(ROW * self.found.len().min(LINES) as f32).w_full(),
            )
            .into_any_element()
    }
}

impl Render for LoadedScripts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.weak_entity();
        let content = match &self.files {
            None => Skeleton::new().width(px(360.)).into_any_element(),
            Some(Err(error)) => InlineError::new(error.clone())
                .on_retry(move |_, cx| {
                    let _ = view.update(cx, |this, cx| this.read(cx));
                })
                .into_any_element(),
            Some(Ok(files)) if files.is_empty() => {
                EmptyState::new(Lucide::FileCode, text("scripts.empty")).into_any_element()
            }
            Some(Ok(files)) => self.list(files.len(), cx),
        };
        Disclosure::new("scripts", text("scripts.title"))
            .open(self.open)
            .on_toggle(cx.listener(|this, open: &bool, _, cx| {
                this.open = *open;
                if *open {
                    this.read(cx);
                }
                cx.notify();
            }))
            .child(div().py(px(8.)).child(content))
    }
}
