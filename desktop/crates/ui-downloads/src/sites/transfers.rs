//! What became of the files of posts that were given to the download list.

use std::collections::{HashMap, HashSet};

use qaqr_core::{
    api::{
        downloads::{self, AttachmentRequest, DOWNLOADS, DownloadEvent, DownloadTask, MegaPick, MegaRequest},
        sites::{Post, PostFile},
    },
    error::Result,
    task,
};
use qaqr_ui::prelude::*;

use super::failure::Failure;

/// The state of one file.
pub enum Transfer<'a> {
    Idle,
    /// It is being added to the list.
    Starting,
    /// It could not be added.
    Failed(&'a Failure),
    Listed(&'a DownloadTask),
}

#[derive(Default)]
pub struct Transfers {
    tasks: HashMap<String, DownloadTask>,
    /// The tasks of a file or share, by [`file_key`] or [`mega_key`].
    listed: HashMap<String, Vec<String>>,
    starting: HashSet<String>,
    failed: HashMap<String, Failure>,
}

pub fn file_key(post: &Post, file: &PostFile) -> String {
    format!("{}/{}", post.key(), file.path)
}

pub fn mega_key(post: &Post) -> String {
    format!("{}/mega", post.key())
}

impl Transfers {
    pub fn follow(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            cx.spawn(async move |this, cx| {
                let mut events = DOWNLOADS.stream();
                while let Some(event) = events.next().await {
                    if this.update(cx, |this: &mut Self, cx| this.hear(event, cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
            Self::default()
        })
    }

    fn hear(&mut self, event: DownloadEvent, cx: &mut Context<Self>) {
        match event {
            DownloadEvent::Changed(changed) => {
                if let Some(task) = self.tasks.get_mut(&changed.task_id) {
                    *task = *changed;
                    cx.notify();
                }
            }
            DownloadEvent::Removed(ids) => {
                for id in ids {
                    self.tasks.remove(&id);
                }
                cx.notify();
            }
        }
    }

    pub fn state(&self, key: &str) -> Transfer<'_> {
        if self.starting.contains(key) {
            return Transfer::Starting;
        }
        if let Some(failure) = self.failed.get(key) {
            return Transfer::Failed(failure);
        }
        let mut tasks = self.listed.get(key).into_iter().flatten().filter_map(|id| self.tasks.get(id));
        tasks.next_back().map_or(Transfer::Idle, Transfer::Listed)
    }

    /// Adds an attachment to the list. The loader is remembered for the import, empty for the one
    /// that fits.
    pub fn fetch_file(&mut self, post: &Post, file: &PostFile, loader: String, cx: &mut Context<Self>) {
        let request =
            AttachmentRequest { source: post.source, post: post.reference(), file: file.path.clone(), loader };
        self.start(file_key(post, file), cx, move || Ok(vec![downloads::download_attachment(&request)?]));
    }

    pub fn fetch_mega(&mut self, post: &Post, links: Vec<MegaPick>, cx: &mut Context<Self>) {
        let request = MegaRequest { links, name: post.title.clone() };
        self.start(mega_key(post), cx, move || downloads::download_mega(&request));
    }

    fn start(
        &mut self,
        key: String,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Result<Vec<DownloadTask>> + Send + 'static,
    ) {
        if !self.starting.insert(key.clone()) {
            return;
        }
        self.failed.remove(&key);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = task::attempt(work).await;
            let _ = this.update(cx, |this, cx| {
                this.starting.remove(&key);
                match answer {
                    Ok(tasks) => {
                        this.listed.insert(key, tasks.iter().map(|task| task.task_id.clone()).collect());
                        this.tasks.extend(tasks.into_iter().map(|task| (task.task_id.clone(), task)));
                        session::show_downloads(cx);
                    }
                    Err(error) => {
                        this.failed.insert(key, error.into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
