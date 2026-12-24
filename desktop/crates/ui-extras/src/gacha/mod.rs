//! The wish history of Wuthering Waves: how far the next five-star is, and what the last ones took.

mod consent;
mod detail;
mod pools;
mod source;

use std::{rc::Rc, sync::Arc};

use qaqr_core::{
    api::wuwa::{self, GACHA_PROGRESS, GachaExport, GachaState, PoolSummary},
    error::{Result, is_canceled},
    task,
    view::gacha::{Pull, pulls},
};
use qaqr_ui::prelude::*;

/// Which entries of a pool are listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Rarity {
    #[default]
    Five,
    Four,
    All,
}

/// The page. The window keeps it alive while another page is shown.
pub struct GachaPage {
    /// Nothing until it was read for the first time.
    state: Option<GachaState>,
    accepted: bool,
    /// What the user typed or pasted; it is used instead of the newest address in the log.
    url: SharedString,
    typed: bool,
    /// Something other than fetching is running.
    pending: bool,
    error: Option<SharedString>,
    /// The pool at the right, all of them without one.
    pool: Option<u32>,
    rarity: Rarity,
    /// The entries of the shown pool, or of all of them.
    pulls: Rc<Vec<Pull>>,
    /// Positions of those the filter leaves.
    listed: Rc<Vec<usize>>,
    list: VirtualState,
}

impl Drop for GachaPage {
    fn drop(&mut self) {
        wuwa::wuwa_gacha_close();
    }
}

impl GachaPage {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.spawn(async |this, cx| {
            let mut changes = GACHA_PROGRESS.stream();
            while let Some(change) = changes.latest().await {
                let known = this.update(cx, |this, cx| {
                    if let Some(state) = &mut this.state {
                        (state.busy, state.progress) = (change.busy, change.progress);
                    }
                    if !change.busy {
                        this.read(cx);
                    }
                    cx.notify();
                });
                if known.is_err() {
                    break;
                }
            }
        })
        .detach();
        let mut this = Self {
            state: None,
            accepted: false,
            url: SharedString::default(),
            typed: false,
            pending: false,
            error: None,
            pool: None,
            rarity: Rarity::Five,
            pulls: Rc::default(),
            listed: Rc::default(),
            list: VirtualState::new(cx),
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async |this, cx| {
            let state = task::attempt(|| Ok(wuwa::wuwa_gacha_state())).await;
            let _ = this.update(cx, |this, cx| {
                match state {
                    Ok(state) => this.receive(state),
                    Err(error) => this.error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn receive(&mut self, state: GachaState) {
        if !state.url.is_empty() && !self.typed {
            self.url = state.url.clone().into();
        }
        let same = |a: &Option<Arc<_>>, b: &Option<Arc<_>>| match (a, b) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        let changed = self.state.as_ref().is_none_or(|known| !same(&known.snapshot, &state.snapshot));
        self.state = Some(state);
        if changed {
            if self.shown_pool().is_none() {
                self.pool = None;
            }
            self.sort_out();
        }
    }

    fn pools(&self) -> &[PoolSummary] {
        self.state.as_ref().and_then(|state| state.summary.as_ref()).map(|summary| summary.pools.as_slice()).unwrap_or_default()
    }

    fn shown_pool(&self) -> Option<&PoolSummary> {
        let id = self.pool?;
        self.pools().iter().find(|pool| pool.id == id)
    }

    fn show(&mut self, pool: Option<u32>, cx: &mut Context<Self>) {
        if self.pool != pool {
            self.pool = pool;
            self.list.scroll_to_top();
            self.sort_out();
        }
        cx.notify();
    }

    fn set_rarity(&mut self, rarity: Rarity, cx: &mut Context<Self>) {
        self.rarity = rarity;
        self.filter();
        cx.notify();
    }

    /// Reads the entries of what is shown out of the records.
    fn sort_out(&mut self) {
        let snapshot = self.state.as_ref().and_then(|state| state.snapshot.as_ref());
        let shown = snapshot.iter().flat_map(|snapshot| &snapshot.pools).filter(|(id, _)| self.pool.is_none_or(|pool| pool == **id));
        let mut entries: Vec<Pull> = shown.flat_map(|(_, records)| pulls(records)).collect();
        if self.pool.is_none() {
            // Each pool is sorted already; entries of the same moment keep their order.
            entries.sort_by(|a, b| b.time.cmp(&a.time));
        }
        self.pulls = Rc::new(entries);
        self.filter();
    }

    fn filter(&mut self) {
        let fits = |pull: &Pull| match self.rarity {
            Rarity::Five => pull.quality == 5,
            Rarity::Four => pull.quality == 4,
            Rarity::All => true,
        };
        self.listed = Rc::new((0..self.pulls.len()).filter(|index| fits(&self.pulls[*index])).collect());
    }

    fn is_busy(&self) -> bool {
        self.pending || self.state.as_ref().is_some_and(|state| state.busy)
    }

    /// Runs a call that answers with the new state, nothing when the user backed out.
    fn run(
        &mut self,
        cx: &mut Context<Self>,
        done: impl FnOnce(&GachaState) -> Option<Toast> + 'static,
        work: impl FnOnce() -> Result<Option<GachaState>> + Send + 'static,
    ) {
        self.pending = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(work).await;
            let _ = this.update(cx, |this, cx| {
                this.pending = false;
                match result {
                    Ok(Some(state)) => {
                        if let Some(toast) = done(&state) {
                            toast.show(cx);
                        }
                        this.typed = false;
                        this.receive(state);
                    }
                    Ok(None) => {}
                    Err(error) if is_canceled(&error) => Toast::new(t!("gacha.canceled")).info().show(cx),
                    Err(error) => this.error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Fetches the records with what the user typed, else with the newest address in the game's log.
    fn fetch(&mut self, cx: &mut Context<Self>) {
        let known = self.url.trim().to_owned();
        let typed = self.typed && !known.is_empty();
        self.run(
            cx,
            |state| {
                let complete = state.snapshot.as_ref().is_some_and(|snapshot| snapshot.complete);
                complete.then(|| Toast::new(t!("gacha.fetched")).success())
            },
            move || {
                let url = match typed {
                    true => known,
                    false => match wuwa::wuwa_gacha_extract() {
                        Ok(state) => state.url,
                        // An address from before may still do.
                        Err(_) if !known.is_empty() => known,
                        Err(error) => return Err(error),
                    },
                };
                wuwa::wuwa_gacha_fetch(&url).map(Some)
            },
        );
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async |_, _| {
            if let Err(error) = task::attempt(|| Ok(wuwa::wuwa_gacha_cancel())).await {
                log::warn!("wish history: {error:#}");
            }
        })
        .detach();
    }

    fn extract(&mut self, cx: &mut Context<Self>, work: fn() -> Result<Option<GachaState>>) {
        self.typed = false;
        self.run(cx, |_| Some(Toast::new(t!("gacha.extracted")).success()), work);
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        self.run(cx, |_| Some(Toast::new(t!("gacha.imported")).success()), wuwa::wuwa_gacha_import);
    }

    fn export(&mut self, format: GachaExport, cx: &mut Context<Self>) {
        self.pending = true;
        cx.notify();
        let url = self.url.to_string();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || wuwa::wuwa_gacha_export(format, &url)).await;
            let _ = this.update(cx, |this, cx| {
                this.pending = false;
                match result {
                    Ok(Some(path)) => Toast::new(t!("gacha.saved", path = path.display())).success().show(cx),
                    Ok(None) => {}
                    Err(error) => Toast::error(&error).show(cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let url = self.url.to_string();
        cx.spawn(async move |_, cx| {
            let result = task::attempt(move || wuwa::wuwa_gacha_copy(&url)).await;
            cx.update(|cx| match result {
                Ok(url) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(url));
                    Toast::new(t!("gacha.copied")).success().show(cx);
                }
                Err(error) => Toast::error(&error).show(cx),
            });
        })
        .detach();
    }
}

impl Render for GachaPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let alone = |content: AnyElement| {
            Panes::new("gacha", "qaqr.panes.gacha").content(content).into_any_element()
        };
        let Some(state) = &self.state else {
            let place = div().size_full().p(px(24.)).flex().items_center().justify_center();
            return alone(match &self.error {
                Some(error) => {
                    let again = cx.listener(|this, _: &(), _, cx| {
                        this.error = None;
                        this.read(cx);
                    });
                    place.child(InlineError::new(error.clone()).on_retry(move |window, cx| again(&(), window, cx)))
                }
                None => place.child(Spinner::new().color(tokens.fg3)),
            }
            .into_any_element());
        };
        if !state.authorized {
            return alone(self.render_consent(cx).into_any_element());
        }
        if state.summary.is_none() || state.snapshot.is_none() {
            return alone(self.render_beginning(cx).into_any_element());
        }
        let list = self.render_pools(cx).into_any_element();
        let content = self.render_detail(window, cx).into_any_element();
        Panes::new("gacha", "qaqr.panes.gacha").list(list).content(content).into_any_element()
    }
}
