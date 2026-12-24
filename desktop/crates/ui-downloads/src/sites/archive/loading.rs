//! Reading a place page by page, and searching it.

use std::{sync::Arc, time::Duration};

use qaqr_core::{
    api::sites::{
        ArchivePage, CreatorRequest, PostRequest, UpdateRequest, archive_get_updates, archive_list_creators,
        archive_list_posts,
    },
    error::Result,
    task,
    view::downloads::{date_time, is_search_too_short},
};
use qaqr_ui::prelude::*;

use super::{ArchiveView, Content, Place, Shelf};
use crate::sites::{
    failure::Failure,
    feed::{Chunk, Load},
};

impl ArchiveView {
    pub(super) fn load(&mut self, place: Place, load: Load, force: bool, cx: &mut Context<Self>) {
        let source = self.source;
        let creator = match &place {
            Place::Author(key) => self.creator(key).cloned(),
            _ => None,
        };
        let Some(shelf) = self.shelves.get_mut(&place) else { return };
        match &mut shelf.content {
            Content::Posts(feed) => {
                let Some(offset) = feed.begin(load) else { return };
                let (query, service) = (shelf.query.clone(), shelf.service.clone());
                let updates = place == Place::Updates;
                // The updates are on the disk, so a list that is read again keeps its length.
                let wanted = if load == Load::Again { feed.items.len() } else { 0 };
                let key = place.clone();
                feed.run(cx.spawn(async move |this, cx| {
                    settle(load, cx).await;
                    let answer = task::attempt(move || {
                        if updates {
                            let mut request = UpdateRequest { query, service, offset };
                            let mut page = archive_get_updates(source, &request)?;
                            while page.has_more && page.items.len() < wanted {
                                request.offset = page.offset + page.page_size;
                                let next = archive_get_updates(source, &request)?;
                                page = ArchivePage { items: [page.items, next.items].concat(), ..next };
                            }
                            Ok(page)
                        } else {
                            archive_list_posts(source, &PostRequest { creator, query, offset })
                        }
                    })
                    .await;
                    let _ = this.update(cx, |this, cx| {
                        let answer = this.remarks(&key, answer).map(|page| Chunk {
                            next: page.has_more.then_some(page.offset + page.page_size),
                            total: page.total,
                            items: page.items.into_iter().map(Arc::new).collect(),
                        });
                        if let Some(Shelf { content: Content::Posts(feed), .. }) = this.shelves.get_mut(&key) {
                            let failure = feed.receive(answer);
                            let more = feed.wants_more();
                            this.after_answer(key, failure, more, cx);
                        }
                    });
                }));
            }
            Content::Authors(feed) => {
                let Some(offset) = feed.begin(load) else { return };
                let request = CreatorRequest {
                    query: shelf.query.clone(),
                    service: shelf.service.clone(),
                    sort: shelf.sort,
                    offset,
                    force,
                    ..Default::default()
                };
                feed.run(cx.spawn(async move |this, cx| {
                    settle(load, cx).await;
                    let answer = task::attempt(move || archive_list_creators(source, &request)).await;
                    let _ = this.update(cx, |this, cx| {
                        let answer = this.remarks(&place, answer).map(|page| Chunk {
                            next: page.has_more.then_some(page.offset + page.page_size),
                            total: page.total,
                            items: page.items,
                        });
                        if let Some(Shelf { content: Content::Authors(feed), .. }) = this.shelves.get_mut(&place) {
                            let failure = feed.receive(answer);
                            let more = feed.wants_more();
                            this.after_answer(place, failure, more, cx);
                        }
                    });
                }));
            }
        }
        cx.notify();
    }

    fn after_answer(&mut self, place: Place, failure: Option<Failure>, more: bool, cx: &mut Context<Self>) {
        if let Some(failure) = failure {
            Toast::new(failure.message).danger().show(cx);
        }
        if more {
            self.load(place, Load::More, false, cx);
        }
        cx.notify();
    }

    /// Keeps what a page says besides its entries.
    fn remarks<T>(&mut self, place: &Place, answer: Result<ArchivePage<T>>) -> Result<ArchivePage<T>> {
        if let Ok(page) = &answer {
            if let Some(shelf) = self.shelves.get_mut(place)
                && !page.services.is_empty()
            {
                shelf.services.clone_from(&page.services);
            }
            self.warning = (!page.warning.is_empty()).then(|| {
                let since = date_time(page.cached_at).map(|date| t!("downloads.archive.cachedAt", date = date));
                format!("{}{}", page.warning, since.unwrap_or_default()).into()
            });
        }
        answer
    }

    /// Reads the place again, without what the program remembers.
    pub(in crate::sites) fn reload(&mut self, cx: &mut Context<Self>) {
        qaqr_ui::picture::forget_failures(cx);
        if self.unreadable.is_some() {
            self.load_state(cx);
        }
        self.load(self.place.clone(), Load::Again, true, cx);
    }

    pub(in crate::sites) fn is_loading(&self) -> bool {
        self.shelves.get(&self.place).is_some_and(|shelf| match &shelf.content {
            Content::Posts(feed) => feed.is_loading(),
            Content::Authors(feed) => feed.is_loading(),
        })
    }

    /// Updates and authors are searched while typing, the site itself only on Enter.
    pub(super) fn type_query(&mut self, text: &SharedString, cx: &mut Context<Self>) {
        let place = self.place.clone();
        let Some(shelf) = self.shelves.get_mut(&place) else { return };
        shelf.typed = text.clone();
        let here = matches!(place, Place::Updates | Place::Authors);
        if here || (text.trim().is_empty() && !shelf.query.is_empty()) {
            self.search(cx);
        }
        cx.notify();
    }

    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        let place = self.place.clone();
        let Some(shelf) = self.shelves.get_mut(&place) else { return };
        let query = shelf.typed.trim().to_owned();
        if matches!(place, Place::Latest | Place::Author(_)) && is_search_too_short(&query) {
            Toast::new(t!("downloads.archive.searchMinimum")).key("archive-search").show(cx);
            return;
        }
        if shelf.query != query {
            shelf.query = query;
            let load = if matches!(place, Place::Updates | Place::Authors) { Load::Refine } else { Load::Anew };
            self.load(place, load, false, cx);
        }
    }

    pub(super) fn filter(&mut self, change: impl FnOnce(&mut Shelf), cx: &mut Context<Self>) {
        let place = self.place.clone();
        if let Some(shelf) = self.shelves.get_mut(&place) {
            change(shelf);
            self.load(place, Load::Anew, false, cx);
        }
    }

    pub(super) fn clear_filters(&mut self, cx: &mut Context<Self>) {
        self.filter(
            |shelf| {
                shelf.typed = SharedString::default();
                shelf.query.clear();
                shelf.service = None;
            },
            cx,
        );
    }
}

/// Waits until the user stopped typing. The next letter drops the request that waits.
async fn settle(load: Load, cx: &AsyncApp) {
    if load == Load::Refine {
        cx.background_executor().timer(Duration::from_millis(120)).await;
    }
}
