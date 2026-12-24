//! Favourite authors: the heart, the check for new posts, and what the user has seen.

use std::collections::BTreeMap;

use qaqr_core::{
    api::sites::{CheckResult, Creator, MarkRead, Post, archive_check_updates, archive_mark_read, archive_set_favorite},
    task,
};
use qaqr_ui::prelude::*;

use super::{ArchiveView, Content, Place, Shelf, author_key};
use crate::sites::{failure::Failure, feed::Load};

impl ArchiveView {
    pub(super) fn toggle_favorite(&mut self, creator: &Creator, cx: &mut Context<Self>) {
        let key = author_key(creator);
        if !self.ready || !self.saving.insert(key.clone()) {
            return;
        }
        let (source, creator) = (self.source, creator.clone());
        let favorite = self.favorite(&key).is_none();
        self.known.entry(key.clone()).or_insert_with(|| creator.clone());
        self.tell_sheet(cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let name = creator.name.clone();
            let answer = task::attempt(move || archive_set_favorite(source, &creator, favorite)).await;
            let _ = this.update(cx, |this, cx| {
                this.saving.remove(&key);
                match answer {
                    Ok(state) => {
                        this.receive_state(state, cx);
                        let text = if favorite {
                            t!("downloads.archive.authorFavorited", name = name)
                        } else {
                            t!("downloads.archive.authorUnfavorited", name = name)
                        };
                        Toast::new(text).success().show(cx);
                        if !favorite && let Some(shelf) = this.shelves.get_mut(&Place::Updates) {
                            if let Content::Posts(feed) = &mut shelf.content {
                                feed.retain(|post| author_key(&post.creator) != key);
                            }
                        }
                    }
                    Err(error) => Toast::new(Failure::from(error).message).danger().show(cx),
                }
                this.progress = None;
                this.tell_sheet(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn check(&mut self, cx: &mut Context<Self>) {
        if self.is_checking() || self.state.favorites.is_empty() {
            return;
        }
        self.checking = true;
        cx.notify();
        let source = self.source;
        cx.spawn(async move |this, cx| {
            let answer = task::attempt(move || archive_check_updates(source)).await;
            let _ = this.update(cx, |this, cx| {
                this.checking = false;
                match answer {
                    Ok(result) => {
                        report_check(&result, cx);
                        this.receive_state(result.state, cx);
                        this.load(Place::Updates, Load::Again, false, cx);
                    }
                    Err(error) => {
                        let message = Failure::from(error).message;
                        Toast::new(t!("downloads.archive.checkFailed", message = message)).danger().show(cx);
                    }
                }
                this.progress = None;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn is_checking(&self) -> bool {
        self.checking || self.state.checking
    }

    /// Acknowledges changes and takes their posts off the list of updates.
    pub(super) fn mark_read(&mut self, what: MarkRead, cx: &mut Context<Self>) {
        if self.marking {
            return;
        }
        self.marking = true;
        cx.notify();
        let source = self.source;
        cx.spawn(async move |this, cx| {
            let request = what.clone();
            let answer = task::attempt(move || archive_mark_read(source, &request)).await;
            let _ = this.update(cx, |this, cx| {
                this.marking = false;
                match answer {
                    Ok(state) => {
                        this.receive_state(state, cx);
                        this.withdraw(&what, cx);
                    }
                    Err(error) => Toast::new(Failure::from(error).message).danger().show(cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes what was acknowledged off the list of updates.
    fn withdraw(&mut self, what: &MarkRead, cx: &mut Context<Self>) {
        // Changes that came meanwhile stay unread, and are listed then.
        let left = match what {
            MarkRead::Post { .. } => false,
            MarkRead::Creator { creator, .. } => {
                self.favorite(&author_key(creator)).is_some_and(|favorite| favorite.unread())
            }
            MarkRead::All { .. } => self.state.post_update_count > 0,
        };
        let Some(Shelf { content: Content::Posts(feed), .. }) = self.shelves.get_mut(&Place::Updates) else { return };
        if left {
            return self.load(Place::Updates, Load::Again, false, cx);
        }
        feed.retain(|post| match what {
            MarkRead::Post { creator, post_id, .. } => {
                post.id != *post_id || author_key(&post.creator) != author_key(creator)
            }
            MarkRead::Creator { creator, .. } => author_key(&post.creator) != author_key(creator),
            MarkRead::All { .. } => false,
        });
        if feed.items.is_empty() {
            self.load(Place::Updates, Load::Again, false, cx);
        }
    }

    pub(super) fn mark_post_read(&mut self, post: &Post, cx: &mut Context<Self>) {
        if let Some(change) = &post.change {
            let what = MarkRead::Post {
                creator: post.creator.clone(),
                post_id: post.id.clone(),
                token: change.token.clone(),
            };
            self.mark_read(what, cx);
        }
    }

    pub(super) fn mark_author_read(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(favorite) = self.favorite(key) {
            let what = MarkRead::Creator { creator: favorite.creator.clone(), token: favorite.read_token.clone() };
            self.mark_read(what, cx);
        }
    }

    pub(super) fn mark_all_read(&mut self, cx: &mut Context<Self>) {
        let unread = self.state.favorites.iter().filter(|favorite| favorite.unread());
        let tokens: BTreeMap<String, String> =
            unread.map(|favorite| (author_key(&favorite.creator), favorite.read_token.clone())).collect();
        self.mark_read(MarkRead::All { tokens: Some(tokens) }, cx);
    }
}

fn report_check(result: &CheckResult, cx: &mut App) {
    let partial = !result.failures.is_empty();
    let status =
        if partial { t!("downloads.archive.checkPartial") } else { t!("downloads.archive.checkComplete") };
    let baselines = if result.baselines > 0 {
        t!("downloads.archive.baselinesCreated", baselines = result.baselines)
    } else {
        String::new()
    };
    let text = t!(
        "downloads.archive.checkResult",
        status = status,
        checked = result.checked,
        total = result.total,
        postUpdateCount = result.state.post_update_count,
        otherStatus = baselines,
    );
    if partial {
        let failures: Vec<String> =
            result.failures.iter().map(|failure| format!("{}：{}", failure.creator.name, failure.error)).collect();
        let detail = t!("downloads.archive.checkErrors", map = failures.join("；"));
        Toast::new(text).warning().detail(detail).show(cx);
    } else {
        Toast::new(text).success().show(cx);
    }
}
