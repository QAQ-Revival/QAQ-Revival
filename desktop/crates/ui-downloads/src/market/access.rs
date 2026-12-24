//! Turning developer mode on and off, and its button in the bar.

use qaqr_core::{api::developer as api, task};
use qaqr_ui::prelude::*;

use super::{
    parts::in_window,
    publishing::{Tool, publishing},
};

actions!(qaqr_developer, [ToggleDeveloperMode]);

pub(super) fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("ctrl-shift-l", ToggleDeveloperMode, None)]);
    cx.on_action(|_: &ToggleDeveloperMode, cx| {
        in_window(cx, |window, cx| {
            if cx.session().read(cx).developer_mode() {
                leave(cx);
            } else {
                sign_in(window, cx);
            }
        });
    });
}

fn leave(cx: &mut App) {
    api::dev_lock();
    cx.session().update(cx, |session, cx| session.set_developer_mode(false, cx));
}

struct SignIn {
    password: Entity<InputState>,
    error: Option<SharedString>,
    busy: bool,
}

/// Asks for the password. The dialog stays open while it is wrong.
fn sign_in(window: &mut Window, cx: &mut App) {
    // The key may be held down.
    if cx.has_global::<Asking>() {
        return;
    }
    cx.set_global(Asking);
    let password = cx.new(|cx| InputState::new(window, cx).masked(true));
    let form = cx.new(|_| SignIn { password: password.clone(), error: None, busy: false });
    let answers = form.clone();
    Dialog::new(t!("settings.developer.title"))
        .small()
        .icon(Lucide::Wrench, Tone::Accent)
        .focus(&password.focus_handle(cx))
        .body(form)
        .buttons(move |_, cx| {
            let busy = answers.read(cx).busy;
            let answers = answers.clone();
            vec![
                DialogButton::cancel(),
                DialogButton::new(t!("common.actions.confirm"))
                    .primary()
                    .busy(busy)
                    .keep_open()
                    .on_click(move |window, cx| answers.update(cx, |form, cx| form.submit(window, cx))),
            ]
        })
        .on_closed(|_, cx| {
            if cx.has_global::<Asking>() {
                cx.remove_global::<Asking>();
            }
        })
        .open(window, cx);
}

/// The password dialog is open.
struct Asking;

impl Global for Asking {}

impl SignIn {
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let password = self.password.read(cx).value().to_string();
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = task::attempt(move || api::dev_unlock(&password)).await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(()) => {
                        close_layer(window, cx);
                        cx.session().update(cx, |session, cx| session.set_developer_mode(true, cx));
                    }
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for SignIn {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        TextField::of(&self.password)
            .password()
            .on_change(cx.listener(|this, _: &SharedString, _, cx| {
                this.error = None;
                cx.notify();
            }))
            .placeholder(t!("settings.developer.passwordPlaceholder"))
            .error(self.error.clone())
    }
}

/// The button in the bar with everything developer mode adds outside the pages. It draws nothing
/// while the mode is off. The view it is put into has to observe the session.
#[derive(IntoElement)]
pub struct DeveloperMenu;

impl RenderOnce for DeveloperMenu {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        if !cx.session().read(cx).developer_mode() {
            return div().into_any_element();
        }
        let tool = |tool: Tool| {
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                publishing(cx).update(cx, |publishing, cx| publishing.show_tool(tool, window, cx));
            }
        };
        IconButton::new("developer", Lucide::Wrench, t!("settings.developer.title"))
            .active(true)
            .align_end()
            .menu(move |_, _| {
                Menu::new()
                    .item(MenuItem::new(t!("mods.ai.recommendAll")).icon(Lucide::Sparkles).on_click(tool(Tool::Naming)))
                    .item(MenuItem::new(t!("market.links.checkInvalid")).icon(Lucide::Link2Off).on_click(tool(Tool::Links)))
                    .item(MenuItem::new(t!("market.cloud.batchTitle")).icon(Lucide::CloudUpload).on_click(tool(Tool::Cloud)))
                    .separator()
                    .item(MenuItem::new(t!("desktop.developer.leave")).icon(Lucide::LogOut).on_click(|_, _, cx| leave(cx)))
            })
            .into_any_element()
    }
}
