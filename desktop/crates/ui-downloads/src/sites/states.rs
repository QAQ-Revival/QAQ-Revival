//! What the content shows when there are no entries, and what follows the last one.

use qaqr_ui::{label::Tone, prelude::*};

use super::{
    art::Look,
    bar::BAR,
    card::{directory, placeholder, wall},
    failure::Failure,
};

fn below_bar(content: impl IntoElement) -> AnyElement {
    div().size_full().pt(BAR).flex().items_center().justify_center().child(content).into_any_element()
}

pub fn empty(icon: Lucide, title: String, detail: String, action: Option<Button>) -> AnyElement {
    let state = EmptyState::new(icon, title).detail(detail);
    below_bar(match action {
        Some(action) => state.action(action),
        None => state,
    })
}

/// The first page could not be read.
pub fn failed(failure: &Failure, retry: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    let button = Button::new("retry", t!("common.actions.retry"))
        .icon(Lucide::RefreshCw)
        .on_click(move |_, window, cx| retry(window, cx));
    let button = match &failure.detail {
        Some(detail) => button.tooltip(detail.clone()),
        None => button,
    };
    below_bar(
        EmptyState::new(Lucide::CloudOff, t!("downloads.archive.temporarilyUnavailable"))
            .tone(Tone::Danger)
            .detail(failure.message.clone())
            .action(button),
    )
}

/// Cards without pictures, in the places the real ones will have.
pub fn waiting(look: Look) -> AnyElement {
    Waiting(Box::new(move |scroll| wall("waiting", scroll, 24, look, |_, _, cx| placeholder(cx)))).into_any_element()
}

/// The same for the directory of authors.
pub fn waiting_authors() -> AnyElement {
    Waiting(Box::new(|scroll| directory(scroll, 24, |_, _, cx| placeholder(cx)))).into_any_element()
}

/// A grid tells once per number of entries that its end is near. The stand-ins have a state of
/// their own, or the first page would not be followed by the second.
#[derive(IntoElement)]
struct Waiting(Box<dyn FnOnce(&VirtualState) -> VirtualGrid>);

impl RenderOnce for Waiting {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scroll = window.use_keyed_state("waiting", cx, |_, cx| VirtualState::new(cx)).read(cx).clone();
        (self.0)(&scroll)
    }
}

/// Below the last entry: the next page is on its way, or could not be read. Without either there
/// is nothing, so that the space below the last row is the same as above the first.
pub fn tail(
    loading: bool,
    failure: Option<&Failure>,
    retry: impl Fn(&mut Window, &mut App) + 'static,
) -> Option<AnyElement> {
    let line = div().h(px(44.)).w_full().flex().items_center().justify_center();
    match failure {
        Some(failure) => {
            Some(line.child(InlineError::new(failure.message.clone()).on_retry(retry)).into_any_element())
        }
        None => loading.then(|| line.child(Spinner::new()).into_any_element()),
    }
}
