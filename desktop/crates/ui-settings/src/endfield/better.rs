//! Installation and the launch switch for Better Endfield Next.

use qaqr_core::{
    api::{
        endfield::{self, BetterStatus},
        games,
    },
    error::Result,
    task,
};
use qaqr_ui::prelude::*;

use crate::{
    games::{open_path, placeholder_rows, source_button},
    registry::{Head, PageDef, SettingsPart, groups},
    status::{Acting, Acts, Status, act, handler, say},
};

pub fn page() -> PageDef {
    PageDef::game("be", |_, window, cx| {
        cx.new(|cx| BetterPage {
            status: Status::new(&[], endfield::be_status, window, cx),
            acting: Acting::default(),
        })
        .into()
    })
    .finds(
        "",
        &["desktop.better.toggle", "desktop.better.library", "desktop.better.configure", "desktop.better.program"],
    )
}

struct BetterPage {
    status: Entity<Status<BetterStatus>>,
    acting: Acting,
}

impl Acts for BetterPage {
    fn acting(&mut self) -> &mut Acting {
        &mut self.acting
    }
}

impl BetterPage {
    fn change(&mut self, id: &'static str, work: impl FnOnce() -> Result<()> + Send + 'static, cx: &mut Context<Self>) {
        act(
            self,
            id,
            task::attempt(work),
            move |page, (), cx| {
                if id == "install" {
                    say(t!("desktop.better.started"), cx);
                }
                page.status.update(cx, |status, cx| status.refresh(cx));
            },
            cx,
        );
    }

    fn install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        Question::new(t!("desktop.better.wizard"))
            .detail(t!("desktop.better.wizardHint"))
            .action(t!("desktop.better.download"))
            .then(window, cx, move |_, cx| {
                let _ = this.update(cx, |page, cx| page.change("install", endfield::be_install, cx));
            });
    }
}

impl SettingsPart for BetterPage {
    fn head(&mut self, head: Head, _: &mut Window, cx: &mut Context<Self>) -> Head {
        head.description(t!("desktop.better.summary"))
            .action(
                Button::new("check", t!("desktop.better.check"))
                    .icon(Lucide::RefreshCw)
                    .loading(self.acting.is("check"))
                    .disabled(self.acting.is_busy())
                    .on_click(cx.listener(|page, _, _, cx| page.change("check", endfield::be_check, cx))),
            )
            .action(source_button(
                "source",
                "https://github.com/Dr-hydra/Better-Endfield/releases",
            ))
    }

    fn shown(&mut self, shown: bool, _: Option<SharedString>, _: &mut Window, cx: &mut Context<Self>) {
        self.acting.clear();
        self.status.update(cx, |status, cx| status.show(shown, cx));
    }
}

impl Render for BetterPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.status.read(cx);
        let page = groups().children(self.acting.notice()).children(status.failure());
        let Some(state) = status.value().cloned() else {
            return page.when(status.is_loading(), |page| page.child(placeholder_rows(5)));
        };
        let installed = state.program.is_some();
        let busy = self.acting.is_busy();
        let version = state.version.unwrap_or_else(|| {
            if installed { t!("desktop.better.recognised") } else { t!("desktop.better.missing") }
        });
        let summary = match &state.latest {
            Some(latest) => format!("{} · {}", version, t!("desktop.better.available", version = latest)),
            None => version,
        };
        let setup = SettingRow::new("setup", "Better Endfield Next")
            .description(summary)
            .control(
                Button::new(
                    "install",
                    if state.current {
                        t!("desktop.better.current")
                    } else if installed {
                        t!("desktop.better.update")
                    } else {
                        t!("desktop.better.install")
                    },
                )
                .icon(Lucide::Download)
                .when(!installed, |button| button.primary())
                .disabled(busy || state.current)
                .loading(self.acting.is("install"))
                .on_click(cx.listener(|page, _, window, cx| page.install(window, cx))),
            );
        let toggle = SettingRow::new("launch", t!("desktop.better.toggle"))
            .description(t!("desktop.better.toggleHint"))
            .control(
                Switch::new("launch", state.enabled)
                    .disabled(busy || (!state.enabled && (!installed || state.xinput)))
                    .on_change(cx.listener(|page, on: &bool, _, cx| {
                        let on = *on;
                        page.change(
                            "launch",
                            move || games::game_set_loader_enabled("endfield", "be", on),
                            cx,
                        );
                    })),
            );
        let manage = SettingRow::new("manage", t!("desktop.better.configure"))
            .description(t!("desktop.better.configureHint"))
            .control(
                Button::new("open", t!("desktop.better.open"))
                    .icon(Lucide::ExternalLink)
                    .loading(self.acting.is("open"))
                    .disabled(!installed || busy)
                    .on_click(cx.listener(|page, _, _, cx| page.change("open", endfield::be_open, cx))),
            );
        let program = PathRow::new("program", t!("desktop.better.program"), state.program.as_deref())
            .placeholder(t!("desktop.better.choose"))
            .busy(self.acting.is("choose"))
            .on_choose(handler(cx, |page, _, cx| {
                page.change("choose", || endfield::be_choose(false), cx)
            }));
        let reset = state.custom.then(|| {
            SettingRow::new("reset", t!("desktop.better.auto"))
                .description(t!("desktop.better.autoHint"))
                .control(
                    Button::new("reset", t!("desktop.better.auto"))
                        .disabled(busy)
                        .on_click(cx.listener(|page, _, _, cx| page.change("reset", || endfield::be_choose(true), cx))),
                )
        });
        let mods = state.mods.clone();
        let folder = PathRow::new("mods", t!("desktop.better.folder"), Some(&state.mods))
            .description(t!("desktop.better.importHint"))
            .on_open(move |_, cx| open_path(&mods, cx));
        page.child(
            SettingGroup::new("BEM")
                .child(setup)
                .child(toggle)
                .children(state.xinput.then(|| Notice::new(Tone::Warning, t!("desktop.better.proxy"))))
                .child(manage)
                .child(program)
                .children(reset),
        )
        .child(SettingGroup::new(t!("desktop.better.library")).child(folder))
    }
}
