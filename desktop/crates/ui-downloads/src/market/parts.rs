//! What the developer sheets share: headings, progress, results and the log.

use qaqr_core::{
    api::developer::LogLevel,
    view::{
        batch::{BatchResult, BatchState},
        publish::LogLine,
    },
};
use qaqr_ui::{
    log_view::{LogState, LogView},
    prelude::*,
};

use super::publishing::{Publishing, Tool};

const SCOPE_WIDTH: Pixels = px(208.);
/// What the batch script expects as the password of the archives it makes.
pub const ARCHIVE_PASSWORD: &str = "qsl";

/// Runs `work` in the window the user is in, once what is happening now is done with it.
pub fn in_window(cx: &mut App, work: impl FnOnce(&mut Window, &mut App) + 'static) {
    cx.defer(move |cx| {
        let window = cx.active_window().or_else(|| cx.windows().first().copied());
        if let Some(window) = window {
            let _ = window.update(cx, |_, window, cx| work(window, cx));
        }
    });
}

pub fn copy_text(text: String, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    Toast::new(t!("common.status.copied")).success().key("copied").show(cx);
}

/// Takes the batch script for a tool, or says that another one is using it.
pub fn take_script(publishing: &WeakEntity<Publishing>, tool: Tool, cx: &mut App) -> bool {
    let taken = publishing.update(cx, |publishing, _| publishing.take_batch(tool)).unwrap_or(false);
    if !taken {
        Toast::new(t!("desktop.developer.batchBusy")).warning().key("batch-busy").show(cx);
    }
    taken
}

/// The characters on the left, what is done with their Mods beside them.
pub fn columns(scope: impl IntoElement, page: impl IntoElement, tokens: &Tokens) -> impl IntoElement {
    let scope = div()
        .w(SCOPE_WIDTH)
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(heading(t!("market.cloud.chooseCharacters"), None, tokens))
        .child(div().flex_1().min_h_0().child(scope));
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .gap(px(14.))
        .child(scope)
        .child(div().w(px(1.)).h_full().flex_none().bg(tokens.line))
        .child(div().flex_1().min_w_0().h_full().child(page))
}

/// A sheet that gives its content all the space, with the game it is about below the title.
pub fn sheet(title: String, game: &SharedString) -> Sheet {
    let sheet = Sheet::new(title).fill();
    if game.is_empty() { sheet } else { sheet.subtitle(game.clone()) }
}

/// A quiet heading over a part of a sheet, with something at its end.
pub fn heading(text: impl Into<SharedString>, end: Option<AnyElement>, tokens: &Tokens) -> impl IntoElement {
    div()
        .h(px(24.))
        .w_full()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(text::SMALL)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.fg2)
                .child(text.into()),
        )
        .children(end)
}

/// What is being done and how much of it is.
pub fn progress(
    message: String,
    count: Option<String>,
    fraction: Option<f32>,
    detail: Option<String>,
    tokens: &Tokens,
) -> impl IntoElement + use<> {
        div()
        .w_full()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .gap(px(12.))
                .child(div().flex_1().min_w_0().truncate().text_color(tokens.fg).child(message))
                .children(count.map(|count| div().flex_none().text_color(tokens.fg3).child(count))),
        )
        .child(ProgressBar::new(fraction))
        .children(detail.map(|detail| div().truncate().text_size(text::SMALL).text_color(tokens.fg3).child(detail)))
}

pub fn batch_progress(state: &BatchState, tokens: &Tokens) -> Option<impl IntoElement + use<>> {
    state.running.then(|| {
        let count = (state.total > 0).then(|| format!("{}/{}", state.current, state.total));
        progress(state.message.clone(), count, state.fraction(), None, tokens)
    })
}

/// How a batch ended and what failed in it.
pub fn batch_result(title: String, result: &BatchResult, action: Option<AnyElement>) -> impl IntoElement {
    let failures = result.failures.iter().map(|failure| {
        let character = if failure.char.is_empty() { String::new() } else { format!("[{}] ", failure.char) };
        let name = if failure.name.is_empty() { String::new() } else { format!("{}: ", failure.name) };
        format!("{character}{name}{}", failure.error)
    });
    let text = failures.collect::<Vec<_>>().join("\n");
    let tone = if result.errors > 0 { Tone::Danger } else { Tone::Success };
    let notice = if text.is_empty() { Notice::new(tone, title) } else { Notice::new(tone, text).title(title) };
    notice.when_some(action, |notice, action| notice.action(action))
}

pub fn tone_of(level: LogLevel) -> Tone {
    match level {
        LogLevel::Info => Tone::Neutral,
        LogLevel::Warn => Tone::Warning,
        LogLevel::Error => Tone::Danger,
        LogLevel::Success => Tone::Success,
        LogLevel::Progress => Tone::Accent,
    }
}

/// A log that can be folded away.
pub struct LogBlock {
    pub state: LogState,
    pub open: bool,
}

impl LogBlock {
    pub fn new(cx: &mut App) -> Self {
        Self { state: LogState::new(cx), open: true }
    }

    /// The lines get up to `height`, `line` reads one of `count` of them.
    pub fn render(
        &self,
        count: usize,
        height: Pixels,
        copy: impl Fn(&App) -> String + 'static,
        toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        line: impl Fn(usize, &App) -> Option<LogLine> + 'static,
    ) -> AnyElement {
        let arrow = if self.open { Lucide::ChevronDown } else { Lucide::ChevronRight };
        let label = t!("market.cloud.logsHeading", logsCount = count);
        let head = div()
            .flex()
            .items_center()
            .child(div().ml(px(-10.)).child(Button::new("log", label).ghost().small().icon(arrow).on_click(toggle)))
            .child(div().flex_1())
            .child(
                IconButton::new("copy-log", Lucide::Copy, t!("market.cloud.copyLogs"))
                    .small()
                    .on_click(move |_, _, cx| copy_text(copy(cx), cx)),
            );
        let lines = self.open.then(|| {
            div().h(height.min(px(20. * count as f32 + 18.))).child(LogView::new("lines", &self.state, count, move |index, cx| {
                line(index, cx).map(|line| (line.message.into(), tone_of(line.level))).unwrap_or_default()
            }))
        });
        div().w_full().flex().flex_col().flex_none().gap(px(4.)).child(head).children(lines).into_any_element()
    }
}

/// The log of a batch run, `block` and `state` find it in the view.
pub fn batch_log<V: 'static>(
    log: &LogBlock,
    height: Pixels,
    block: fn(&mut V) -> &mut LogBlock,
    state: fn(&V) -> &BatchState,
    count: usize,
    cx: &Context<V>,
) -> Option<AnyElement> {
    let (reader, copier) = (cx.entity(), cx.entity());
    (count > 0).then(|| {
        log.render(
            count,
            height,
            move |cx| state(copier.read(cx)).log_text(),
            cx.listener(move |view, _, _, cx| {
                let log = block(view);
                log.open = !log.open;
                cx.notify();
            }),
            move |index, cx| state(reader.read(cx)).logs.get(index).cloned(),
        )
    })
}
