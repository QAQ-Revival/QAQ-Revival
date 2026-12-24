//! The files of a post: size and scan, a button to fetch each, and how far it is.

use qaqr_core::{
    api::{
        downloads::{self, DownloadAction, DownloadStatus, DownloadTask},
        sites::{FileScan, PostFile, ScanStatus},
    },
    task,
    view::downloads::file_size,
};
use qaqr_ui::{label::Tone, prelude::*};

use super::{PostEvent, PostSheet};
use crate::sites::{
    failure::Failure,
    transfers::{Transfer, file_key},
};

impl PostSheet {
    /// Files and MEGA shares. Nothing when the post has none.
    pub(super) fn render_downloads(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let post = self.post().clone();
        let files: Vec<PostFile> = post.files().into_iter().cloned().collect();
        let shares = self.render_mega(files.is_empty(), cx);
        if files.is_empty() && shares.is_none() {
            return None;
        }
        // One file is what the user came for; among several he chooses.
        let only = files.len() == 1 && shares.is_none();
        let tokens = cx.tokens().clone();
        let rows = files.iter().map(|file| self.render_file(file, only, cx)).collect::<Vec<_>>();
        let parts = rows.into_iter().chain(shares).map(|part| {
            div().py(px(12.)).border_t_1().border_color(tokens.line).child(part)
        });
        Some(div().flex().flex_col().border_b_1().border_color(tokens.line).children(parts).into_any_element())
    }

    fn render_file(&self, file: &PostFile, only: bool, cx: &mut Context<Self>) -> AnyElement {
        let tokens = cx.tokens().clone();
        let post = self.post().clone();
        let key = file_key(&post, file);
        let name =
            SharedString::from(if file.name.is_empty() { t!("downloads.post.unnamedAttachment") } else { file.name.clone() });
        let mut facts: Vec<String> = file_size(file.size).into_iter().collect();
        if !file.version.is_empty() {
            facts.push(file.version.clone());
        }
        if file.preview_only {
            facts.push(t!("downloads.post.attachmentPreviewOnly"));
        }
        let transfers = self.shared.transfers.read(cx);
        let state = transfers.state(&key);
        let (progress, trouble) = match &state {
            Transfer::Listed(task) => (progress_of(task), Some(task.error_text()).filter(|text| !text.is_empty())),
            Transfer::Failed(failure) => (None, Some(failure.message.to_string())),
            _ => (None, None),
        };
        if let Transfer::Listed(task) = &state {
            facts.push(status_text(task));
            let loaders = self.banana.iter().flat_map(|banana| &banana.loaders);
            if let Some(loader) = loaders.into_iter().find(|loader| loader.id == task.loader) {
                facts.push(t!("downloads.gamebanana.loaderTarget", loader = loader.label));
            }
        }
        let verify = match &state {
            Transfer::Failed(failure) => failure.verify.clone(),
            _ => None,
        };
        let control = match state {
            _ if file.preview_only => None,
            Transfer::Idle | Transfer::Failed(_) => Some(self.fetch_button(file, only, false, cx)),
            Transfer::Starting => Some(self.fetch_button(file, only, true, cx)),
            Transfer::Listed(task) => task_button(task, self.character()),
        };
        div()
            .id(ElementId::Name(key.into()))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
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
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(name.clone())
                                    .tooltip(qaqr_ui::label::tooltip(name)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .text_size(text::SMALL)
                                    .text_color(tokens.fg3)
                                    .child(div().truncate().child(facts.join(" · ")))
                                    .when_some(file.scan.as_ref(), |line, scan| line.child(scan_mark(scan, &tokens))),
                            ),
                    )
                    .children(control),
            )
            .when(!file.description.is_empty(), |row| {
                row.child(div().text_size(text::SMALL).text_color(tokens.fg2).child(file.description.clone()))
            })
            .when_some(progress, |row, progress| row.child(ProgressBar::new(progress).thin()))
            .when_some(trouble, |row, text| {
                row.child(div().text_size(text::SMALL).text_color(tokens.danger).child(text))
            })
            .when_some(verify, |row, url| {
                row.child(
                    div().flex().child(
                        Button::new("verify", t!("downloads.site.loginOrVerify"))
                            .small()
                            .on_click(cx.listener(move |_, _, _, cx| cx.emit(PostEvent::Verify(url.clone())))),
                    ),
                )
            })
            .into_any_element()
    }

    /// Fetches the file; with several loaders a menu beside it says which one it is for.
    fn fetch_button(&self, file: &PostFile, main: bool, busy: bool, cx: &mut Context<Self>) -> AnyElement {
        let fetch = {
            let file = file.clone();
            move |this: &mut Self, loader: String, cx: &mut Context<Self>| {
                let post = this.post().clone();
                this.shared
                    .transfers
                    .update(cx, |transfers, cx| transfers.fetch_file(&post, &file, loader, cx));
            }
        };
        let button = Button::new("fetch", t!("common.actions.download"))
            .icon(Lucide::Download)
            .small()
            .loading(busy)
            .tooltip(t!("downloads.post.downloadWithManager"))
            .on_click({
                let fetch = fetch.clone();
                cx.listener(move |this, _, _, cx| fetch(this, String::new(), cx))
            });
        let button = if main { button.primary() } else { button };
        let loaders = self.banana.as_ref().map(|banana| banana.loaders.clone()).unwrap_or_default();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .child(button)
            .when(!loaders.is_empty(), |line| {
                line.child(
                    IconButton::new("loader", Lucide::ChevronDown, t!("downloads.gamebanana.chooseLoader"))
                        .small()
                        .disabled(busy)
                        .align_end()
                        .menu(view_menu(cx, move |_, _, cx| {
                            Menu::new().items(loaders.iter().map(|loader| {
                                let (fetch, id) = (fetch.clone(), loader.id.clone());
                                MenuItem::new(t!("downloads.gamebanana.installTo", loader = loader.label))
                                    .icon(Lucide::Download)
                                    .on_click(cx.listener(move |this, _, _, cx| fetch(this, id.clone(), cx)))
                            }))
                        })),
                )
            })
            .into_any_element()
    }
}

/// The bar of a download that is going on. `Some(None)` while its size is unknown.
pub(super) fn progress_of(task: &DownloadTask) -> Option<Option<f32>> {
    match task.status {
        DownloadStatus::Queued | DownloadStatus::Checking => Some(None),
        DownloadStatus::Downloading | DownloadStatus::Paused => {
            Some((task.total > 0).then_some(task.percent as f32 / 100.))
        }
        DownloadStatus::Completed | DownloadStatus::Error | DownloadStatus::Canceled => None,
    }
}

pub(super) fn status_text(task: &DownloadTask) -> String {
    match task.status {
        DownloadStatus::Queued => t!("downloads.status.waiting"),
        DownloadStatus::Checking => t!("downloads.status.verifying"),
        DownloadStatus::Downloading if task.total > 0 => format!("{:.0}%", task.percent),
        DownloadStatus::Downloading => t!("downloads.status.downloading"),
        DownloadStatus::Paused => t!("downloads.status.paused"),
        DownloadStatus::Completed => t!("downloads.status.completed"),
        DownloadStatus::Error => t!("downloads.status.failed"),
        DownloadStatus::Canceled => t!("downloads.status.canceled"),
    }
}

/// The next step for a file in the list: import it, try again, or look at the list.
pub(super) fn task_button(task: &DownloadTask, character: Option<String>) -> Option<AnyElement> {
    let id = task.task_id.clone();
    let button = match task.status {
        DownloadStatus::Completed if task.can_import => {
            let loader = Some(task.loader.clone()).filter(|loader| !loader.is_empty());
            Button::new("import", t!("desktop.downloads.import"))
                .icon(Lucide::PackagePlus)
                .small()
                .primary()
                .on_click(move |_, _, cx| session::import_download_for(id.clone(), loader.clone(), character.clone(), cx))
                .into_any_element()
        }
        DownloadStatus::Error | DownloadStatus::Canceled => {
            Button::new("again", t!("downloads.actions.retryDownload"))
                .icon(Lucide::RotateCw)
                .small()
                .on_click(move |_, _, cx| {
                    let id = id.clone();
                    cx.spawn(async move |cx| {
                        let answer =
                            task::attempt(move || downloads::control_download(&id, DownloadAction::Retry)).await;
                        if let Err(error) = answer {
                            cx.update(|cx| Toast::new(Failure::from(error).message).danger().show(cx));
                        }
                    })
                    .detach();
                })
                .into_any_element()
        }
        _ => IconButton::new("list", Lucide::ListVideo, t!("downloads.center.title"))
            .small()
            .on_click(|_, _, cx| session::show_downloads(cx))
            .into_any_element(),
    };
    Some(button)
}

/// What the site's virus scanner says.
fn scan_mark(scan: &FileScan, tokens: &Tokens) -> impl IntoElement + use<> {
    let (tone, label) = match scan.status {
        ScanStatus::Clean => (Tone::Success, t!("downloads.gamebanana.scanClean")),
        ScanStatus::Pending => (Tone::Warning, t!("downloads.gamebanana.scanPending")),
        ScanStatus::Flagged => (Tone::Danger, t!("downloads.gamebanana.scanFlagged", result = scan.result)),
    };
    let hint = if scan.detail.is_empty() { label.clone() } else { format!("{label}\n{}", scan.detail) };
    let name = if scan.status == ScanStatus::Clean { Lucide::ShieldCheck } else { Lucide::ShieldAlert };
    div()
        .id("scan")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .text_color(tone.color(tokens))
        .child(icon(name, px(13.), tone.color(tokens)))
        // Good news needs no words.
        .when(scan.status != ScanStatus::Clean, |mark| mark.child(label))
        .tooltip(qaqr_ui::label::tooltip(hint))
}
