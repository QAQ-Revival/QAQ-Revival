//! The loader of Arknights: its files, the resources it takes from the enabled Mods, and the backup of the folders as
//! they were before they were arranged by part.

use qaqr_core::{
    api::arknights::{self as api, BackupAction, LayoutBackup, Status as Loader},
    error::Result,
    task,
};
use qaqr_ui::prelude::*;

use crate::{
    games::{open_path, placeholder_rows, source_button},
    registry::groups,
    status::{Acting, Acts, Status, act},
};

const SOURCE: &str = "https://github.com/QAQ-Revival/Arknights-Mod-Tools";

/// The part of the loader's overview that only Arknights has.
pub struct LoaderFiles {
    status: Entity<Status<Loader>>,
    acting: Acting,
}

impl Acts for LoaderFiles {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

fn size(bytes: u64) -> String {
    match bytes {
        0..1_048_576 => format!("{} KB", (bytes as f64 / 1024.).round().max(1.)),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.),
    }
}

impl LoaderFiles {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { status: Status::new(&[], || Ok(api::arknights_status()), window, cx), acting: Acting::default() }
    }

    pub fn show(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.acting.clear();
        self.status.update(cx, |status, cx| status.show(shown, cx));
    }

    /// Runs an action, says what it answers and reads the state again. The answer may need attention.
    fn change(
        &mut self,
        id: &'static str,
        work: impl FnOnce() -> Result<(Tone, String)> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let done = |part: &mut Self, (tone, said): (Tone, String), cx: &mut Context<Self>| {
            part.status.update(cx, |status, cx| status.refresh(cx));
            Toast::new(said).tone(tone).show(cx);
        };
        act(self, id, task::attempt(work), done, cx);
    }

    fn prepare(&mut self, cx: &mut Context<Self>) {
        let work = || {
            let result = api::arknights_prepare_loader()?;
            let done = t!("arknights.settings.prepared", bundleCount = result.bundle_count);
            Ok(result.notice.map_or((Tone::Success, done), |notice| (Tone::Warning, notice)))
        };
        self.change("prepare", work, cx);
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let work = || {
            let result = api::arknights_sync()?;
            let done = t!("arknights.settings.synced", modCount = result.mod_count, fileCount = result.file_count);
            Ok((Tone::Success, done))
        };
        self.change("sync", work, cx);
    }

    fn backup(&mut self, action: BackupAction, window: &mut Window, cx: &mut Context<Self>) {
        let (title, question, button, done) = match action {
            BackupAction::Remove => ("removeTitle", "removeQuestion", t!("common.actions.delete"), "removed"),
            BackupAction::Restore => ("restoreTitle", "restoreQuestion", t!("arknights.layout.restore"), "restored"),
        };
        let text = |name: &str| t!(format!("arknights.layout.{name}"));
        let asked = Question::new(text(title)).detail(text(question)).action(button);
        let asked = if action == BackupAction::Remove { asked.danger() } else { asked };
        let answer = asked.confirm(window, cx);
        let done = text(done);
        cx.spawn(async move |this, cx| {
            if answer.await {
                let work = move || api::arknights_layout_backup(action).map(|_| (Tone::Success, done));
                let _ = this.update(cx, |part, cx| part.change("backup", work, cx));
            }
        })
        .detach();
    }

    fn backup_row(&self, backup: &LayoutBackup, cx: &mut Context<Self>) -> SettingRow {
        let busy = self.acting.is_busy();
        SettingRow::new("backup", t!("arknights.layout.backup"))
            .description(t!("arknights.layout.backupHint", size = size(backup.bytes), count = backup.packages))
            .control(
                Button::new("restore", t!("arknights.layout.restore")).disabled(busy).on_click(
                    cx.listener(|part, _, window, cx| part.backup(BackupAction::Restore, window, cx)),
                ),
            )
            .control(
                Button::new("remove", t!("arknights.layout.remove")).danger().disabled(busy).on_click(
                    cx.listener(|part, _, window, cx| part.backup(BackupAction::Remove, window, cx)),
                ),
            )
    }
}

impl Render for LoaderFiles {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.status.read(cx);
        let part = groups().children(self.acting.notice()).children(status.failure());
        let Some(loader) = status.value().cloned() else {
            return part.when(status.is_loading(), |part| part.child(placeholder_rows(3)));
        };
        let busy = self.acting.is_busy();
        let migration = loader.migration_error.clone();
        let migration = migration.map(|error| t!("settings.mi.legacyMigrationDeferred", error = error));
        let sync = loader.sync.as_ref().and_then(|sync| sync.error.clone());
        let sync = sync.map(|error| t!("arknights.syncFailed", error = error));
        let broken = loader.component.component_error.clone();
        let incomplete = !loader.component.worker_ready;
        let program = Some(loader.component.loader.as_path()).filter(|_| loader.component.loader_ready);
        let folder = program.and_then(|file| file.parent()).map(|folder| folder.to_path_buf());
        let destination = loader.destination.clone();
        let mut row = PathRow::new("loader", t!("arknights.settings.loader"), program)
            .description(t!("arknights.settings.loaderHint"))
            .action(
                Button::new("prepare", t!("arknights.settings.prepare"))
                    .loading(self.acting.is("prepare"))
                    .disabled(busy)
                    .on_click(cx.listener(|part, _, _, cx| part.prepare(cx))),
            )
            .action(source_button("source", SOURCE));
        if let Some(folder) = folder {
            row = row.on_open(move |_, cx| open_path(&folder, cx));
        }
        let files = SettingGroup::new("")
            .child(row)
            .child(
                PathRow::new("destination", t!("arknights.settings.destination"), Some(loader.destination.as_path()))
                    .description(t!("arknights.settings.destinationHint"))
                    .on_open(move |_, cx| open_path(&destination, cx))
                    .action(
                        Button::new("sync", t!("arknights.settings.sync"))
                            .loading(self.acting.is("sync"))
                            .disabled(busy)
                            .on_click(cx.listener(|part, _, _, cx| part.sync(cx))),
                    ),
            )
            .children(loader.layout.backup.as_ref().map(|backup| self.backup_row(backup, cx)));
        part.children(broken.map(|error| Notice::new(Tone::Danger, error)))
            .children(sync.map(|error| Notice::new(Tone::Danger, error)))
            .children(migration.map(|text| Notice::new(Tone::Warning, text)))
            .when(incomplete, |part| {
                part.child(Notice::new(Tone::Warning, t!("arknights.settings.workerMissing")))
            })
            .child(files)
    }
}
