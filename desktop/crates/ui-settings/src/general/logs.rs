//! What the manager did, newest first, with the details of one entry beside the list.

use std::{ops::Range, time::Duration};

use qaqr_core::{
    api::desktop::{self, Area, Level, LogEntry, LogFilter, RETENTION_CHOICES},
    task,
};
use qaqr_ui::{label::Tone, prelude::*, surface::hairline};

use crate::{
    registry::{Head, SettingsPart},
    status::handler,
    work::{Loaded, act},
};

/// Typing pauses this long before the logs are searched.
const PAUSE: Duration = Duration::from_millis(180);
const ROW: Pixels = px(46.);
/// Below this width the details take the lower half instead of the right side.
const NARROW: Pixels = px(860.);

pub struct LogsPage {
    filter: LogFilter,
    rows: Loaded<Vec<LogEntry>>,
    more: bool,
    days: u32,
    selected: usize,
    reading: Option<Task<()>>,
    /// Older entries are being added to the list.
    adding: bool,
    busy: bool,
    scroll: UniformListScrollHandle,
    details: ScrollHandle,
    focus: FocusHandle,
}

fn label(name: &str) -> String {
    t!(format!("settings.logs.{name}"))
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Info => "info",
        Level::Warn => "warn",
        Level::Error => "error",
    }
}

fn level_tone(level: Level) -> Tone {
    match level {
        Level::Info => Tone::Neutral,
        Level::Warn => Tone::Warning,
        Level::Error => Tone::Danger,
    }
}

fn time(entry: &LogEntry, format: &str) -> String {
    use chrono::{Local, TimeZone};
    Local.timestamp_millis_opt(entry.time).single().map(|time| time.format(format).to_string()).unwrap_or_default()
}

fn full_text(entry: &LogEntry) -> String {
    let text = format!(
        "{}  [{}]  {}\n{}\n{}",
        time(entry, "%Y-%m-%d %H:%M:%S"),
        entry.level.name(),
        label(entry.area.name()),
        entry.title,
        entry.detail
    );
    text.trim_end().to_owned()
}

impl LogsPage {
    pub const FINDS: &[&str] = &["settings.logs.retention", "settings.logs.export", "settings.logs.clear"];

    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            filter: LogFilter::default(),
            rows: Loaded::Reading,
            more: false,
            days: 7,
            selected: 0,
            reading: None,
            adding: false,
            busy: false,
            scroll: UniformListScrollHandle::new(),
            details: ScrollHandle::new(),
            focus: cx.focus_handle(),
        }
    }

    /// Reads from the newest entry on. An older reading still on its way is dropped.
    fn read(&mut self, pause: Duration, cx: &mut Context<Self>) {
        let filter = LogFilter { offset: 0, ..self.filter.clone() };
        self.adding = false;
        self.reading = Some(cx.spawn(async move |this, cx| {
            if !pause.is_zero() {
                cx.background_executor().timer(pause).await;
            }
            let result = task::attempt(move || desktop::manager_logs(&filter)).await;
            let _ = this.update(cx, |page, cx| {
                let result = result.map(|found| {
                    (page.more, page.days) = (found.more, found.days);
                    found.rows
                });
                page.rows.receive(result, cx);
                page.selected = 0;
                page.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            });
        }));
    }

    /// Adds the next older entries once the end of the list comes into view.
    fn read_older(&mut self, cx: &mut Context<Self>) {
        let Some(offset) = self.rows.get().map(Vec::len).filter(|_| self.more && !self.adding) else { return };
        self.adding = true;
        let filter = LogFilter { offset, ..self.filter.clone() };
        self.reading = Some(cx.spawn(async move |this, cx| {
            let result = task::attempt(move || desktop::manager_logs(&filter)).await;
            let _ = this.update(cx, |page, cx| {
                page.adding = false;
                match (result, page.rows.get_mut()) {
                    (Ok(mut found), Some(rows)) => {
                        rows.append(&mut found.rows);
                        page.more = found.more;
                    }
                    (Err(error), _) => {
                        page.more = false;
                        Toast::error(&error).show(cx);
                    }
                    _ => {}
                }
                cx.notify();
            });
        }));
    }

    fn work<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> qaqr_core::error::Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        cx.notify();
        act(cx, work, |page, value, cx| {
            page.busy = false;
            if let Some(value) = value {
                done(page, value, cx);
            }
        });
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        let filter = self.filter.clone();
        self.work(
            move || desktop::export_manager_logs(&filter),
            |_, count, cx| {
                if let Some(count) = count {
                    Toast::new(t!("settings.logs.exported", count = count)).success().show(cx);
                }
            },
            cx,
        );
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let agreed = handler(cx, |page, _, cx| {
            page.work(desktop::clear_manager_logs, |page, (), cx| page.read(Duration::ZERO, cx), cx);
        });
        let question = Question::new(label("confirm")).detail(label("confirmText")).action(label("clear"));
        question.danger().then(window, cx, agreed);
    }

    fn keep(&mut self, days: &u32, _: &mut Window, cx: &mut Context<Self>) {
        let days = *days;
        self.days = days;
        self.work(move || desktop::manager_log_retention(days), |page, _, cx| page.read(Duration::ZERO, cx), cx);
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        let last = self.rows.get().map_or(0, |rows| rows.len().saturating_sub(1));
        self.selected = index.min(last);
        self.details.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    fn step(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let index = match event.keystroke.key.as_str() {
            "up" => self.selected.saturating_sub(1),
            "down" => self.selected + 1,
            "home" => 0,
            "end" => usize::MAX,
            _ => return,
        };
        cx.stop_propagation();
        self.select(index, cx);
        self.scroll.scroll_to_item(self.selected, ScrollStrategy::Nearest);
    }

    fn row(&self, index: usize, tokens: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let entry = self.rows.get()?.get(index)?;
        let active = index == self.selected;
        let tone = level_tone(entry.level);
        Some(
            div()
                .w_full()
                .h(ROW)
                .px(px(14.))
                .child(
                    div()
                        .id(index)
                        .size_full()
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .rounded(radius::CONTROL)
                        .cursor_pointer()
                        .map(|row| {
                            if active { row.bg(tokens.accent_soft) } else { row.hover(|style| style.bg(tokens.hover)) }
                        })
                        .child(div().size(px(6.)).flex_none().rounded_full().bg(match tone {
                            Tone::Neutral => tokens.line_strong,
                            tone => tone.color(tokens),
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(1.))
                                .child(div().truncate().text_color(tokens.fg).child(entry.title.clone()))
                                .child(div().truncate().text_size(text::TINY).text_color(tokens.fg3).child(format!(
                                    "{} · {}",
                                    label(entry.area.name()),
                                    time(entry, "%m-%d %H:%M:%S")
                                ))),
                        )
                        .on_click(cx.listener(move |page, _, window, cx| {
                            page.focus.focus(window, cx);
                            page.select(index, cx);
                        })),
                )
                .into_any_element(),
        )
    }

    fn list(&self, count: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let page = cx.entity();
        uniform_list("log-entries", count, move |range: Range<usize>, _, cx| {
            page.update(cx, |page, cx| {
                if range.end + 20 >= count {
                    page.read_older(cx);
                }
                let tokens = cx.tokens().clone();
                range.filter_map(|index| page.row(index, &tokens, cx)).collect::<Vec<_>>()
            })
        })
        .track_scroll(&self.scroll)
        .size_full()
    }

    fn filters(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let areas = [Area::Mod, Area::Import, Area::Settings, Area::Game, Area::System];
        let area = areas
            .into_iter()
            .fold(Segmented::new("log-area", self.filter.area).option(None, label("all")), |choice, area| {
                choice.option(Some(area), label(area.name()))
            });
        let level = [Level::Info, Level::Warn, Level::Error].into_iter().fold(
            Select::new("log-level", self.filter.level).width(px(112.)).option(None, label("level")),
            |choice, level| choice.option(Some(level), label(level_name(level))),
        );
        div()
            .flex_none()
            .px(px(24.))
            .pb(px(12.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(area.on_change(cx.listener(|page, area: &Option<Area>, _, cx| {
                page.filter.area = *area;
                page.read(Duration::ZERO, cx);
                cx.notify();
            })))
            .child(div().flex_1().min_w(px(180.)).child(
                SearchField::new("log-search", self.filter.query.clone()).placeholder(label("search")).on_change(
                    cx.listener(|page, query: &SharedString, _, cx| {
                        page.filter.query = query.trim().to_owned();
                        page.read(PAUSE, cx);
                    }),
                ),
            ))
            .child(level.on_change(cx.listener(|page, level: &Option<Level>, _, cx| {
                page.filter.level = *level;
                page.read(Duration::ZERO, cx);
                cx.notify();
            })))
    }

    fn entry(&self, tokens: &Tokens, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let entry = self.rows.get()?.get(self.selected)?;
        let tone = level_tone(entry.level);
        let copied = full_text(entry);
        let badge = |text: String| Badge::new(text);
        Some(
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_none()
                        .px(px(18.))
                        .pt(px(14.))
                        .pb(px(12.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(badge(label(level_name(entry.level))).tone(tone))
                                .child(badge(label(entry.area.name())))
                                .child(
                                    div()
                                        .flex_1()
                                        .pl(px(4.))
                                        .text_size(text::SMALL)
                                        .text_color(tokens.fg3)
                                        .child(time(entry, "%Y-%m-%d %H:%M:%S")),
                                )
                                .child(IconButton::new("log-copy", Lucide::Copy, label("copy")).small().on_click(
                                    cx.listener(move |_, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                                        Toast::new(label("copied")).success().show(cx);
                                    }),
                                )),
                        )
                        .child(
                            div().text_size(text::LARGE).font_weight(FontWeight::SEMIBOLD).child(entry.title.clone()),
                        ),
                )
                .child(hairline(tokens))
                .child(
                    div()
                        .id("log-detail")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.details)
                        .px(px(18.))
                        .py(px(12.))
                        .font_family(theme::FONT_MONO)
                        .text_size(text::SMALL)
                        .line_height(px(19.))
                        .text_color(tokens.fg2)
                        .child(entry.detail.clone()),
                ),
        )
    }
}

impl SettingsPart for LogsPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        let retention = RETENTION_CHOICES.into_iter().fold(
            Select::new("log-retention", self.days).width(px(136.)),
            |choice, days| {
                choice.option(days, if days == 0 { label("off") } else { t!("settings.logs.days", days = days) })
            },
        );
        let none = self.rows.get().is_none_or(Vec::is_empty);
        head.action(div().text_size(text::SMALL).text_color(cx.tokens().fg3).child(label("retention")))
            .action(retention.locked(self.busy).on_change(cx.listener(Self::keep)))
            .action(
                IconButton::new("log-refresh", Lucide::RefreshCw, label("refresh"))
                    .on_click(cx.listener(|page, _, _, cx| page.read(Duration::ZERO, cx))),
            )
            .action(
                Button::new("log-export", label("export"))
                    .icon(Lucide::Download)
                    .disabled(self.busy || none)
                    .on_click(cx.listener(|page, _, _, cx| page.export(cx))),
            )
            .action(
                Button::new("log-clear", label("clear"))
                    .ghost()
                    .icon(Lucide::Trash)
                    .disabled(self.busy || none)
                    .on_click(cx.listener(|page, _, window, cx| page.clear(window, cx))),
            )
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        if shown {
            self.read(Duration::ZERO, cx);
        }
    }
}

impl Render for LogsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        // The rail and the navigation take the rest of the window.
        let narrow = window.viewport_size().width - px(330.) < NARROW;
        let count = self.rows.get().map(Vec::len);
        let list = match count {
            None => {
                let placeholder = self.rows.placeholder(handler(cx, |page, _, cx| page.read(Duration::ZERO, cx)));
                div().px(px(24.)).child(placeholder).into_any_element()
            }
            Some(0) => EmptyState::new(Lucide::ScrollText, label("nothing")).into_any_element(),
            Some(count) => self.list(count, cx).into_any_element(),
        };
        div()
            .size_full()
            .pt(crate::BAR + px(12.))
            .flex()
            .flex_col()
            .child(self.filters(cx))
            .child(hairline(&tokens))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(narrow, |body| body.flex_col())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .py(px(6.))
                            .key_context("LogEntries")
                            .track_focus(&self.focus)
                            .on_key_down(cx.listener(|page, event, _, cx| page.step(event, cx)))
                            .child(list),
                    )
                    .children(self.entry(&tokens, cx).map(|entry| {
                        let pane = div().flex_none().border_color(tokens.line).child(entry);
                        if narrow {
                            pane.w_full().h(relative(0.45)).border_t_1()
                        } else {
                            pane.w(relative(0.42)).h_full().border_l_1()
                        }
                    })),
            )
    }
}
