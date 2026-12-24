//! The post that is open over the wall.

use std::sync::Arc;

use qaqr_core::api::sites::{Creator, Post};
use qaqr_ui::prelude::*;

use super::{ArchiveView, Content, Shelf};
use crate::sites::post::{OpenedPost, PostEvent, PostSheet};

impl ArchiveView {
    pub(super) fn open_post(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Shelf { content: Content::Posts(feed), .. }) = self.shelves.get_mut(&self.place) else { return };
        if index < feed.items.len() {
            feed.current = Some(index);
            let posts = feed.items.clone();
            self.show_posts(posts, index, window, cx);
        }
    }

    fn show_posts(&mut self, posts: Vec<Arc<Post>>, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (source, shared) = (self.source, self.shared.clone());
        let sheet = cx.new(|cx| PostSheet::new(source, posts, index, shared, cx));
        cx.subscribe_in(&sheet, window, Self::hear_post).detach();
        let closed = cx.weak_entity();
        self.post = Some(OpenedPost::open(
            sheet,
            move |_, cx| {
                let _ = closed.update(cx, |this, cx| {
                    this.post = None;
                    cx.notify();
                });
            },
            window,
            cx,
        ));
        self.tell_sheet(cx);
        cx.notify();
    }

    /// Opens a post by `service:user:id`, which need not be in a list.
    pub(in crate::sites) fn open_item(&mut self, item: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut parts = item.splitn(3, ':');
        let (Some(service), Some(user), Some(id)) = (parts.next(), parts.next(), parts.next()) else { return };
        let mut post = Post::new(self.source, service, id);
        post.user = user.to_owned();
        post.creator = self.creator(&format!("{service}:{user}")).cloned().unwrap_or_else(|| Creator {
            service: service.to_owned(),
            id: user.to_owned(),
            ..Default::default()
        });
        self.show_posts(vec![Arc::new(post)], 0, window, cx);
    }

    fn hear_post(&mut self, _: &Entity<PostSheet>, event: &PostEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            PostEvent::Close => {
                if let Some(post) = &self.post {
                    post.close(window, cx);
                }
            }
            PostEvent::Author(creator) => {
                if let Some(post) = &self.post {
                    post.close(window, cx);
                }
                self.open_author(creator.clone(), cx);
            }
            PostEvent::Favorite(creator) => self.toggle_favorite(creator, cx),
            PostEvent::Read(post) => self.mark_post_read(post, cx),
            // Keeps the place in the wall at the post that is shown.
            PostEvent::Shown(key) => {
                if let Some(Shelf { content: Content::Posts(feed), .. }) = self.shelves.get_mut(&self.place)
                    && let Some(index) = feed.position(key)
                {
                    feed.current = Some(index);
                    feed.scroll.reveal(index);
                }
                self.tell_sheet(cx);
                cx.notify();
            }
            PostEvent::Link(url) => crate::sites::open_in_browser(url.clone(), cx),
            PostEvent::Verify(url) => crate::sites::open_in_browser(url.clone(), cx),
        }
    }

    /// The sheet shows the heart of the author too.
    pub(super) fn tell_sheet(&mut self, cx: &mut Context<Self>) {
        let Some(opened) = &self.post else { return };
        let sheet = opened.sheet.clone();
        let creator = sheet.read(cx).post().creator.clone();
        let heart = self.ready.then(|| self.heart(&creator));
        sheet.update(cx, |sheet, cx| sheet.set_heart(heart, cx));
    }
}
