//! The version of the game itself, and how updates are looked for.

use qaqr_core::{
    api::{
        games::{self, GameInfo, LaunchRequest},
        install::{ClientRegion, ClientState},
    },
    task,
};
use qaqr_ui::prelude::*;

use crate::{
    registry::groups,
    status::{Acting, Acts, act},
};

/// Whether the game is up to date. It is a part of the page with the game's folders.
pub struct ClientVersion {
    game_id: String,
    acting: Acting,
}

impl Acts for ClientVersion {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

impl ClientVersion {
    pub fn new(game: &GameInfo, _: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&cx.updates(), |_, _, cx| cx.notify()).detach();
        Self { game_id: game.id.clone(), acting: Acting::default() }
    }

    fn open_launcher(&mut self, cx: &mut Context<Self>) {
        let game_id = self.game_id.clone();
        let work = task::attempt(move || games::launch_game(LaunchRequest::Official, Some(&game_id)));
        act(self, "official", work, |_, _, _| {}, cx);
    }
}

/// A time from a file as the clock on the wall shows it.
pub(super) fn local_time(text: &str) -> String {
    match chrono::DateTime::parse_from_rfc3339(text) {
        Ok(time) => time.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string(),
        Err(_) => text.to_owned(),
    }
}

/// When the last check was, or that there was none.
pub fn last_checked(cx: &App) -> String {
    let at = cx.updates().read(cx).record().and_then(|record| record.last_checked_at);
    match at.and_then(chrono::DateTime::from_timestamp_millis) {
        Some(time) => {
            let time = time.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M");
            t!("games.updates.lastChecked", time = time)
        }
        None => t!("games.updates.states.unchecked"),
    }
}

/// Checks the client and all components.
pub fn check_button(cx: &App) -> Button {
    let updates = cx.updates().read(cx);
    let checking = updates.is_checking();
    let label = if checking { t!("games.updates.checking") } else { t!("settings.mi.check") };
    Button::new("check-updates", label)
        .icon(Lucide::RefreshCw)
        .loading(checking)
        .disabled(updates.record().is_none() || updates.is_busy())
        .on_click(|_, _, cx| updates::check(cx))
}

impl Render for ClientVersion {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let updates = cx.updates().read(cx);
        let record = updates.record().cloned();
        let error = match (updates.error(), &record) {
            (Some(error), _) => Some(error.clone()),
            (None, Some(record)) if record.storage_error => Some(t!("games.updates.storageError").into()),
            _ => None,
        };
        let client = record.as_ref().map(|record| record.client.clone()).unwrap_or_default();
        let region = client.region.map(|region| t!(format!("games.updates.regions.{}", region.key())));
        let badge = match client.state {
            ClientState::Current => Some((Tone::Success, t!("settings.versions.current"))),
            ClientState::Available => Some((Tone::Info, format!("{} {}", t!("settings.versions.latest"), client.latest))),
            _ => None,
        };
        let note = match client.state {
            ClientState::Current | ClientState::Unchecked => None,
            ClientState::Available | ClientState::Incomplete | ClientState::Verify => Some(Tone::Info),
            ClientState::RegionRequired | ClientState::Unconfigured => Some(Tone::Warning),
            ClientState::Error => Some(Tone::Danger),
            _ => Some(Tone::Neutral),
        };
        let version = match &record {
            None if error.is_none() => t!("settings.mi.loading"),
            _ if client.installed.is_empty() => t!("games.updates.unknown"),
            _ => client.installed.clone(),
        };
        let mut row = SettingRow::new("client", version)
            .description(region.unwrap_or_else(|| t!("settings.versions.official")))
            .control(
                Button::new("official", t!("games.updates.openOfficial"))
                    .icon(Lucide::ExternalLink)
                    .loading(self.acting.is("official"))
                    .on_click(cx.listener(|page, _, _, cx| page.open_launcher(cx))),
            );
        if let Some((tone, text)) = badge {
            row = row.badge(Badge::new(text).tone(tone));
        }
        if let Some(tone) = note {
            row = row.note(tone, t!(format!("games.updates.states.{}", client.state.key())));
        } else if !client.pre_download.is_empty() {
            row = row.note(Tone::Info, t!("games.updates.preDownload", version = client.pre_download));
        }
        let (enabled, chosen) = record.as_ref().map_or((true, ClientRegion::Auto), |record| (record.enabled, record.region));
        let locked = record.as_ref().is_none_or(|record| record.checking);
        let mut regions = Select::new("region", chosen).locked(locked);
        for region in ClientRegion::ALL {
            regions = regions.option(region, t!(format!("games.updates.regions.{}", region.key())));
        }
        groups()
            .children(self.acting.notice())
            .child(
                SettingGroup::new(t!("settings.game.clientVersion"))
                    .description(last_checked(cx))
                    .action(check_button(cx).small())
                    .children(error.map(|error| Notice::new(Tone::Danger, error)))
                    .child(row),
            )
            .child(
                SettingGroup::new(t!("settings.game.updateOptions"))
                    .child(
                        SettingRow::new("automatic", t!("games.updates.automatic"))
                            .description(t!("games.updates.automaticHint"))
                            .control(Switch::new("automatic", enabled).disabled(locked).on_change(
                                move |enabled, _, cx| updates::configure(*enabled, chosen, cx),
                            )),
                    )
                    .child(
                        SettingRow::new("region-row", t!("games.updates.region"))
                            .description(t!("games.updates.regionHint"))
                            .control(regions.on_change(move |region, _, cx| updates::configure(enabled, *region, cx))),
                    ),
            )
    }
}
