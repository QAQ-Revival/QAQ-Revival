//! The site itself: signing in, passing a verification, and which section belongs to the game.

use qaqr_core::{
    api::sites::{
        SITE_CHANGED, VisitOutcome, VisitReason, VisitRequest, mod_site_clear, mod_site_configure, mod_site_describe,
        mod_site_visit,
    },
    error::is_canceled,
    task::{self, CancelToken},
};
use qaqr_ui::prelude::*;

use super::{BananaView, Load, SOURCE, command};
use crate::sites::failure::Failure;

/// The user is on the site, in a window of its own.
pub(super) struct Visit {
    cancel: CancelToken,
}

impl Drop for Visit {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl BananaView {
    pub(super) fn follow_site(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut changes = SITE_CHANGED.stream();
            while let Some(change) = changes.next().await {
                let alive = this.update(cx, |_: &mut Self, cx| {
                    if change.source == SOURCE
                        && let Some(error) = change.error
                    {
                        Toast::new(error).danger().show(cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Reads which section the game has, then its list.
    pub(super) fn describe(&mut self, cx: &mut Context<Self>) {
        let game_id = self.game_id.clone();
        self.unreadable = None;
        cx.spawn(async move |this, cx| {
            let answer = task::attempt(move || mod_site_describe(SOURCE, &game_id)).await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(state) => {
                        this.site = Some(state);
                        if this.has_section() {
                            if this.lines.is_empty() {
                                this.load_categories(cx);
                            }
                            this.load(Load::First, cx);
                        }
                    }
                    Err(error) => this.unreadable = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn sign_in(&mut self, cx: &mut Context<Self>) {
        self.visit("".into(), VisitReason::Browse, cx);
    }

    pub(super) fn browse(&mut self, target: SharedString, cx: &mut Context<Self>) {
        self.visit(target, VisitReason::Browse, cx);
    }

    pub(super) fn verify(&mut self, url: SharedString, cx: &mut Context<Self>) {
        self.visit(url, VisitReason::Verify, cx);
    }

    fn visit(&mut self, target: SharedString, reason: VisitReason, cx: &mut Context<Self>) {
        if self.visit.is_some() {
            return;
        }
        let cancel = CancelToken::new();
        self.visit = Some(Visit { cancel: cancel.clone() });
        cx.notify();
        let request = VisitRequest { source: SOURCE, game_id: self.game_id.clone(), target: target.to_string(), reason };
        cx.spawn(async move |this, cx| {
            let answer = task::attempt(move || mod_site_visit(&request, &cancel)).await;
            let _ = this.update(cx, |this, cx| {
                this.visit = None;
                match answer {
                    Ok(VisitOutcome::Finished) => this.after_visit(cx),
                    Ok(VisitOutcome::Canceled) => {}
                    Err(error) if is_canceled(&error) => {}
                    Err(error) => Toast::new(Failure::from(error).message).danger().show(cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The site accepted the user: what failed before can work now.
    fn after_visit(&mut self, cx: &mut Context<Self>) {
        let game_id = self.game_id.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(state) = task::attempt(move || mod_site_describe(SOURCE, &game_id)).await {
                let _ = this.update(cx, |this, cx| {
                    this.site = Some(state);
                    cx.notify();
                });
            }
        })
        .detach();
        qaqr_ui::picture::forget_failures(cx);
        if self.feed.failure().is_some() {
            self.load(Load::Retry, cx);
        }
        if self.uncategorized.is_some() {
            self.load_categories(cx);
        }
        if let Some(opened) = &self.post {
            opened.sheet.update(cx, |sheet, cx| sheet.retry(cx));
        }
    }

    pub(in crate::sites) fn cancel_visit(&mut self, cx: &mut Context<Self>) {
        self.visit = None;
        cx.notify();
    }

    pub(in crate::sites) fn is_visiting(&self) -> bool {
        self.visit.is_some()
    }

    pub(in crate::sites) fn site_menu(&self, cx: &mut Context<Self>) -> Menu {
        let signed_in = self.site.as_ref().is_some_and(|state| state.has_session);
        Menu::new()
            .title(if signed_in { t!("downloads.site.sessionSaved") } else { t!("downloads.site.noSession") })
            .item(
                MenuItem::new(t!("downloads.site.loginOrVerify"))
                    .icon(Lucide::LogIn)
                    .disabled(self.visit.is_some())
                    .on_click(cx.listener(|this, _, _, cx| this.sign_in(cx))),
            )
            .item(
                MenuItem::new(t!("downloads.site.sectionSettings"))
                    .icon(Lucide::Link)
                    .disabled(self.site.is_none())
                    .on_click(cx.listener(|this, _, window, cx| this.ask_section(window, cx))),
            )
            .separator()
            .item(
                MenuItem::new(t!("downloads.site.clearSession"))
                    .icon(Lucide::LogOut)
                    .danger()
                    .disabled(!signed_in)
                    .on_click(cx.listener(|this, _, window, cx| this.ask_sign_out(window, cx))),
            )
    }

    fn ask_sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sign_out = command(cx, |this, cx| {
            let game_id = this.game_id.clone();
            cx.spawn(async move |this, cx| {
                let answer = task::attempt(move || mod_site_clear(SOURCE, &game_id)).await;
                let _ = this.update(cx, |this, cx| {
                    match answer {
                        Ok(state) => {
                            this.site = Some(state);
                            this.load(Load::Again, cx);
                        }
                        Err(error) => Toast::new(Failure::from(error).message).danger().show(cx),
                    }
                    cx.notify();
                });
            })
            .detach();
        });
        Question::new(t!("downloads.site.clearSession"))
            .detail(t!("downloads.site.clearSessionConfirm"))
            .action(t!("common.actions.confirmClear"))
            .danger()
            .then(window, cx, sign_out);
    }

    /// Asks which page of the site belongs to the game.
    pub(super) fn ask_section(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.site.as_ref().map(|state| state.site.url.clone()).unwrap_or_default();
        let field = cx.new(|cx| InputState::new(window, cx).default_value(url));
        let focus = field.read(cx).focus_handle(cx);
        let (shown, view) = (field.clone(), cx.weak_entity());
        Dialog::new(t!("downloads.site.sectionSettings"))
            .focus(&focus)
            .body_with(move |_, _| Labeled::new(t!("downloads.site.gameSectionUrl"), TextField::of(&shown).max_length(2000)))
            .buttons(move |_, _| {
                let (reset, save, field) = (view.clone(), view.clone(), field.clone());
                vec![
                    DialogButton::new(t!("common.actions.restoreDefault")).leading().on_click(move |_, cx| {
                        let _ = reset.update(cx, |this, cx| this.configure(String::new(), cx));
                    }),
                    DialogButton::cancel(),
                    DialogButton::new(t!("downloads.site.saveSection")).primary().on_click(move |_, cx| {
                        let url = field.read(cx).value().trim().to_owned();
                        let _ = save.update(cx, |this, cx| this.configure(url, cx));
                    }),
                ]
            })
            .open(window, cx);
    }

    /// An empty address restores the section the program knows.
    fn configure(&mut self, url: String, cx: &mut Context<Self>) {
        let game_id = self.game_id.clone();
        cx.spawn(async move |this, cx| {
            let answer = task::attempt(move || mod_site_configure(SOURCE, &game_id, &url)).await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(state) => {
                        this.site = Some(state);
                        if this.has_section() {
                            this.load_categories(cx);
                            this.load(Load::Anew, cx);
                        }
                    }
                    Err(error) => Toast::new(Failure::from(error).message).danger().show(cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
