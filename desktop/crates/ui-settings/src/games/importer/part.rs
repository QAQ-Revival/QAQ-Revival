//! The runtime or the Core with its official and repaired builds.

use qaqr_core::api::install::{ImporterComponent, ImporterPart, ImporterStatus, LocalKind, Variant};
use qaqr_ui::prelude::*;

use super::ImporterPage;
use crate::{
    games::source_button,
    versions::{Component, ForkRelease, VersionRow, VersionState},
};

pub fn find(status: &ImporterStatus, part: ImporterPart) -> Option<&ImporterComponent> {
    status.components.iter().find(|component| component.id == part)
}

fn key(part: ImporterPart) -> &'static str {
    match part {
        ImporterPart::Runtime => "runtime",
        ImporterPart::Core => "core",
    }
}

fn kind_name(kind: LocalKind) -> String {
    t!(match kind {
        LocalKind::Official => "settings.mi.fork.kinds.official",
        LocalKind::Fork => "settings.mi.fork.kinds.fork",
        LocalKind::Outdated => "settings.mi.fork.kinds.outdated",
        LocalKind::Vulkan => "settings.mi.fork.kinds.vulkan",
        LocalKind::Other => "settings.mi.fork.kinds.other",
    })
}

impl ImporterPage {
    /// `preview` shows the versions while another renderer's runtime is in use.
    pub(super) fn part(&self, part: &ImporterComponent, preview: bool, cx: &mut Context<Self>) -> Component {
        let id = key(part.id);
        let kind = part.local.kind;
        let locked = self.is_locked(cx);
        let row_id = |variant: &str| SharedString::from(format!("{id}-{variant}"));

        // Files that are neither build get a line of their own, so what is on disk is never hidden.
        let unknown = (!preview && matches!(kind, LocalKind::Other | LocalKind::Vulkan)).then(|| {
            VersionRow::new(row_id("local"), kind_name(kind)).in_use(true).local(part.local.version.clone()).unpublished()
        });
        let official = self.official_row(part, preview, locked, row_id("official"), cx);
        let fork = part.switchable.then(|| self.fork_row(part, preview, locked, row_id("fork"), cx));

        let description = if part.switchable { "description" } else { "officialDescription" };
        let mut component = Component::new(part.name.clone())
            .tag(t!(format!("settings.mi.fork.{id}.tag")))
            .description(t!(format!("settings.mi.fork.{id}.{description}")))
            .rows(unknown)
            .row(official)
            .rows(fork);
        if !part.source.is_empty() {
            component = component.action(source_button(row_id("source"), &part.source));
        }
        let text = |tone: Tone, text: SharedString| {
            div().text_size(text::SMALL).text_color(tone.color(cx.tokens())).child(text)
        };
        let reason = part.reason.clone().filter(|_| !preview);
        let note = self.note.as_ref().filter(|(of, _)| *of == part.id).map(|(_, note)| note.clone());
        let failed = !part.updates.error.is_empty();
        component
            .note(reason.map(|reason| text(Tone::Warning, reason.into())))
            .note(note.map(|note| text(Tone::Neutral, note)))
            .note(failed.then(|| text(Tone::Danger, t!("games.updates.failed").into())))
    }

    fn official_row(
        &self,
        part: &ImporterComponent,
        preview: bool,
        locked: bool,
        id: SharedString,
        cx: &mut Context<Self>,
    ) -> VersionRow {
        let (kind, release) = (part.local.kind, &part.updates);
        let state = if !release.error.is_empty() {
            VersionState::Failed
        } else if release.update_available {
            VersionState::Update
        } else if !release.latest.is_empty() {
            VersionState::Current
        } else {
            VersionState::Unknown
        };
        let used = kind == LocalKind::Official;
        let local = if used { part.local.version.clone() } else { part.official.clone() };
        let switch = (part.switchable && !used && !preview).then(|| {
            let target = part.clone();
            Button::new("use-official", t!("settings.versions.use"))
                .small()
                .disabled(locked || !part.can_use_official)
                .on_click(cx.listener(move |page, _, window, cx| {
                    page.use_variant(&target, Variant::Official, window, cx);
                }))
        });
        // Once a check found the official version current there is nothing for an update to do.
        let update = (part.can_update_official && state != VersionState::Current).then(|| {
            let target = part.clone();
            let hint = if part.switchable { "updateHint" } else { "officialUpdateHint" };
            let button = Button::new("update-official", t!("settings.mi.update"))
                .small()
                .disabled(locked)
                .tooltip(t!(format!("settings.mi.fork.{}.{hint}", key(part.id))))
                .on_click(cx.listener(move |page, _, _, cx| page.update_official(&target, cx)));
            if release.update_available { button.primary() } else { button }
        });
        VersionRow::new(id, kind_name(LocalKind::Official))
            .in_use(used && !preview && part.switchable)
            .local(local)
            .latest(Some(release.latest.clone()), state)
            .action(switch)
            .action(update)
    }

    fn fork_row(
        &self,
        part: &ImporterComponent,
        preview: bool,
        locked: bool,
        id: SharedString,
        cx: &mut Context<Self>,
    ) -> VersionRow {
        let kind = part.local.kind;
        let outdated = kind == LocalKind::Outdated;
        let held = part.fork.as_ref().and_then(|fork| fork.version.clone());
        let behind = if part.fork.is_some() && outdated { VersionState::Update } else { VersionState::Current };
        let release = ForkRelease::new(part.fork_updates.as_ref(), held.as_deref(), behind);
        let switch = (!preview && kind != LocalKind::Fork && !outdated).then(|| {
            let target = part.clone();
            Button::new("use-fork", t!("settings.versions.use"))
                .small()
                .disabled(locked || !part.can_use_fork)
                .on_click(cx.listener(move |page, _, window, cx| page.use_variant(&target, Variant::Fork, window, cx)))
        });
        let update = |hint: &str| {
            Button::new("update-fork", t!("settings.mi.update"))
                .primary()
                .small()
                .disabled(locked)
                .tooltip(t!(format!("settings.versions.{hint}")))
        };
        let target = part.clone();
        let update = if release.released {
            let download = cx.listener(move |page, _, _, cx| page.update_fork(&target, cx));
            Some(update("downloadForkHint").on_click(download))
        } else if outdated && part.can_use_fork {
            // Without a newer release the build at hand replaces the older one in use.
            let replace = cx.listener(move |page, _, window, cx| page.use_variant(&target, Variant::Fork, window, cx));
            Some(update("updateForkHint").on_click(replace))
        } else {
            None
        };
        let build = part.fork.as_ref().filter(|_| !outdated).map(|fork| fork.build.clone());
        VersionRow::new(id, kind_name(LocalKind::Fork))
            .in_use(!preview && (kind == LocalKind::Fork || outdated))
            .local(if outdated { part.local.version.clone() } else { held })
            .build(build)
            .latest(release.latest, release.state)
            .action(switch)
            .action(update)
    }
}
