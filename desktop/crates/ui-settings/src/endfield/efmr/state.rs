//! EFMR as every page of it shows it: one state, one way to change it, and the reload that hands changes to a
//! running game.

use std::time::Duration;

use qaqr_core::{
    api::{
        endfield::{
            self, CameraField, CameraSettings, CameraValue, EfmrStatus, NativeOptions, OptionField, ProfileChange,
        },
        install::ComponentSource,
        overlay::{self, Reload},
    },
    error::Result,
    task,
};
use qaqr_ui::prelude::*;

use crate::{
    outbox::{Delivery, Outbox, Sends, send},
    registry::{Head, groups},
    status::Status,
};

/// How often a game that has yet to read changes is asked whether it still runs.
const LOOK: Duration = Duration::from_secs(4);
/// One message for a row of changes.
const SAVED: &str = "efmr-saved";

pub struct Efmr {
    pub status: Entity<Status<EfmrStatus>>,
    options: Outbox<OptionField, String>,
    camera: Outbox<CameraField, CameraValue>,
    /// The running game has not read the last changes.
    waiting: bool,
    looking: bool,
    reloading: bool,
}

struct Shared(WeakEntity<Efmr>);

impl Global for Shared {}

impl Efmr {
    /// The state all pages share, for a page that is drawn again when it changes.
    pub fn of<P: 'static>(window: &mut Window, cx: &mut Context<P>) -> Entity<Self> {
        let kept = cx.try_global::<Shared>().and_then(|shared| shared.0.upgrade());
        let efmr = kept.unwrap_or_else(|| {
            let efmr = cx.new(|cx| Self {
                status: Status::new(&[ComponentSource::Efmr], endfield::efmr_status, window, cx),
                options: Outbox::default(),
                camera: Outbox::default(),
                waiting: false,
                looking: false,
                reloading: false,
            });
            cx.set_global(Shared(efmr.downgrade()));
            efmr
        });
        cx.observe(&efmr, |_, _, cx| cx.notify()).detach();
        efmr
    }

    pub fn show(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.status.update(cx, |status, cx| status.show(shown, cx));
    }

    pub fn read<'a>(&self, cx: &'a App) -> Option<&'a EfmrStatus> {
        self.status.read(cx).value()
    }

    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut EfmrStatus)) {
        self.status.update(cx, |status, cx| {
            if let Some(mut value) = status.value().cloned() {
                change(&mut value);
                status.publish(value, cx);
            }
        });
    }

    pub fn set_option(&mut self, field: OptionField, value: impl Into<String>, cx: &mut Context<Self>) {
        self.set_options([(field, value.into())], cx);
    }

    /// Several options that only make sense together. A shortcut has to come alone.
    pub fn set_options(&mut self, changes: impl IntoIterator<Item = (OptionField, String)>, cx: &mut Context<Self>) {
        send(self, changes, cx);
    }

    pub fn set_camera<V: Into<CameraValue>>(
        &mut self,
        changes: impl IntoIterator<Item = (CameraField, V)>,
        cx: &mut Context<Self>,
    ) {
        send(self, changes.into_iter().map(|(field, value)| (field, value.into())), cx);
    }

    pub fn set_profile(&mut self, changes: Vec<ProfileChange>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let answer = task::attempt(move || {
                let mut last = None;
                for change in changes {
                    last = Some(endfield::efmr_set_uid(change)?);
                }
                Ok(last)
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                let answer = answer.map(|profile| {
                    if let Some(profile) = profile {
                        this.change(cx, |status| {
                            status.uid = Some(profile.uid);
                            status.names = status.names.is_some().then_some(profile.names);
                        });
                    }
                });
                this.saved(answer, cx);
            });
        })
        .detach();
    }

    /// Says how a change went. A running game reads it only on a reload.
    pub fn saved(&mut self, answer: Result<()>, cx: &mut Context<Self>) {
        match answer {
            Ok(()) => {
                Toast::new(t!("settings.efmr.options.saved")).success().key(SAVED).show(cx);
                self.waiting = true;
                self.look(cx);
            }
            Err(error) => {
                Toast::error(&error).key(SAVED).show(cx);
                // The controls go back to what is saved.
                self.status.update(cx, |status, cx| status.refresh(cx));
            }
        }
        cx.notify();
    }

    /// Drops the offer to reload once no game is there to do it.
    fn look(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.looking, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                let running = task::attempt(|| Ok(endfield::efmr_is_running())).await.unwrap_or(false);
                let go_on = this.update(cx, |this, cx| {
                    if !running && std::mem::take(&mut this.waiting) {
                        cx.notify();
                    }
                    this.looking = this.waiting;
                    this.looking
                });
                if !go_on.unwrap_or(false) {
                    break;
                }
                cx.background_executor().timer(LOOK).await;
            }
        })
        .detach();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.reloading, true) {
            return;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = task::attempt(overlay::trigger_reload).await;
            let _ = this.update(cx, |this, cx| {
                this.reloading = false;
                match answer {
                    Ok(reload) => {
                        this.waiting = false;
                        let toast = match &reload {
                            Reload::Channel(report) if report.failures > 0 => {
                                Toast::new(t!("desktop.efmr.appliedWithFailures", count = report.failures)).warning()
                            }
                            Reload::Channel(_) => Toast::new(t!("desktop.efmr.applied")).success(),
                            Reload::Keys | Reload::None => Toast::new(t!("desktop.efmr.keySent")).info(),
                        };
                        toast.key(SAVED).show(cx);
                    }
                    Err(error) => Toast::error(&error).key(SAVED).show(cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The button in the title bar while the running game has not read the last changes.
    pub fn head(this: &Entity<Self>, head: Head, cx: &App) -> Head {
        let state = this.read(cx);
        if !state.waiting && !state.reloading {
            return head;
        }
        let efmr = this.downgrade();
        head.action(
            Button::new("efmr-apply", t!("desktop.efmr.apply"))
                .primary()
                .icon(Lucide::RotateCw)
                .loading(state.reloading)
                .tooltip(t!("desktop.efmr.applyHint"))
                .on_click(move |_, _, cx| {
                    let _ = efmr.update(cx, |efmr, cx| efmr.reload(cx));
                }),
        )
    }
}

impl Sends<OptionField, String> for Efmr {
    type Answer = NativeOptions;

    fn outbox(&mut self) -> &mut Outbox<OptionField, String> {
        &mut self.options
    }
    fn deliver(&self) -> Delivery<OptionField, String, NativeOptions> {
        Box::new(|changes| endfield::efmr_set_option(&changes))
    }
    fn delivered(&mut self, answer: Result<NativeOptions>, cx: &mut Context<Self>) {
        let answer = answer.map(|options| self.change(cx, |status| status.options = Some(options)));
        self.saved(answer, cx);
    }
}

impl Sends<CameraField, CameraValue> for Efmr {
    type Answer = CameraSettings;

    fn outbox(&mut self) -> &mut Outbox<CameraField, CameraValue> {
        &mut self.camera
    }
    fn deliver(&self) -> Delivery<CameraField, CameraValue, CameraSettings> {
        Box::new(|changes| endfield::efmr_set_camera(&changes))
    }
    fn delivered(&mut self, answer: Result<CameraSettings>, cx: &mut Context<Self>) {
        let answer = answer.map(|camera| self.change(cx, |status| status.camera = Some(camera)));
        self.saved(answer, cx);
    }
}

/// What a page of settings shows before there is something to set, or `None` when `draw` can go on.
pub fn unavailable(efmr: &Entity<Efmr>, supported: impl FnOnce(&EfmrStatus) -> bool, cx: &App) -> Option<AnyElement> {
    let status = efmr.read(cx).status.read(cx);
    if let Some(failure) = status.failure().filter(|_| status.value().is_none()) {
        return Some(failure.into_any_element());
    }
    let Some(value) = status.value() else {
        return Some(placeholder().into_any_element());
    };
    if !value.installed {
        let install = Button::new("install", t!("settings.efmr.installAction"))
            .primary()
            .on_click(|_, _, cx| session::open(Route::GameSettings(Some("efmr".into())), cx));
        return Some(
            EmptyState::new(Lucide::Box, t!("settings.efmr.native.notInstalled")).action(install).into_any_element(),
        );
    }
    let update = || {
        Button::new("update", t!("settings.mi.update"))
            .on_click(|_, _, cx| session::open(Route::GameSettings(Some("efmr".into())), cx))
    };
    (!supported(value)).then(|| {
        EmptyState::new(Lucide::CircleArrowUp, t!("settings.efmr.native.unsupported"))
            .action(update())
            .into_any_element()
    })
}

/// Keeps the room of two groups while their values are read.
pub fn placeholder() -> impl IntoElement {
    groups().children((0..2).map(|_| {
        SettingGroup::new("").children((0..3).map(|_| {
            div()
                .h(px(52.))
                .flex()
                .items_center()
                .justify_between()
                .child(Skeleton::new().width(px(220.)))
                .child(Skeleton::new().width(px(38.)).height(px(22.)))
        }))
    }))
}
