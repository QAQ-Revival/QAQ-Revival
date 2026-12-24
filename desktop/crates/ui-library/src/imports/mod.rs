//! Importing Mods: choosing files, looking into them, filing what they hold, installing it.
//!
//! One import runs at a time. It is a sheet over whatever page is open. While it works it can be
//! put aside: it goes on, and a message says when it needs an answer or is done.
//!
//! ```ignore
//! imports::start(paths, ImportTarget { character: Some("佩丽卡".into()), ..Default::default() }, window, cx);
//! ```

mod choose;
mod confirm;
mod flow;
mod progress;
mod result;
mod sheet;
mod source;

use std::path::PathBuf;

use qaqr_core::{api::downloads, task};
use qaqr_ui::{file_drop::DropPlan, prelude::*};

use crate::library::{LibraryExt as _, LoadState};
pub use flow::{FlowEvent, ImportFlow, Phase, Section};
use sheet::ImportSheet;

/// What is known about an import before it begins.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportTarget {
    /// Every Mod goes to this character. The user can still change it.
    pub character: Option<SharedString>,
    /// The character to start from instead of guessing by name. Each Mod can go elsewhere.
    pub suggested: Option<SharedString>,
    /// The outfit of `character`. Without one the Mod's name decides.
    pub section: Option<SharedString>,
    /// The loader to install to; the one that fits when missing.
    pub loader: Option<SharedString>,
    /// The Mod's name when only one is found.
    pub name: Option<SharedString>,
}

/// The import that is going on.
#[derive(Default)]
pub struct Imports {
    running: Option<Running>,
}

struct Running {
    flow: Entity<ImportFlow>,
    sheet: Entity<ImportSheet>,
    /// The open sheet; nothing while the import is put aside.
    layer: Option<LayerHandle>,
    _events: Subscription,
}

struct Current(Entity<Imports>);

impl Global for Current {}

/// How an import that was put aside is doing.
#[derive(Clone, Debug, PartialEq)]
pub struct Background {
    pub title: SharedString,
    /// Nothing while the amount of work is not known.
    pub fraction: Option<f32>,
    /// It waits for the user.
    pub needs_answer: bool,
    pub is_done: bool,
}

/// Changes whenever [`background`] may say something else.
pub fn changes(cx: &mut App) -> Entity<Imports> {
    if !cx.has_global::<Current>() {
        let imports = cx.new(|_| Imports::default());
        cx.set_global(Current(imports));
    }
    cx.global::<Current>().0.clone()
}

fn flow(cx: &mut App) -> Option<Entity<ImportFlow>> {
    changes(cx).read(cx).running.as_ref().map(|running| running.flow.clone())
}

/// The import that is put aside, if there is one.
pub fn background(cx: &mut App) -> Option<Background> {
    let imports = changes(cx);
    let running = imports.read(cx).running.as_ref().filter(|running| running.layer.is_none())?;
    let flow = running.flow.read(cx);
    let part = |done: usize, all: usize| (all > 0).then(|| done as f32 / all as f32);
    let (title, fraction) = match flow.phase() {
        Phase::Installing => (t!("desktop.import.installing"), part(flow.progress.done, flow.progress.total)),
        Phase::Preparing => (t!("desktop.import.preparing"), part(flow.prepared_count(), flow.steps.len())),
        Phase::Done => (t!("desktop.import.finished"), Some(1.)),
        _ => (t!("desktop.import.waiting"), None),
    };
    Some(Background {
        title: title.into(),
        fraction,
        needs_answer: !flow.phase().is_busy() && flow.phase() != Phase::Done,
        is_done: flow.phase() == Phase::Done,
    })
}

/// What a drop of these files would do, for a `FileDrop`.
pub fn drop_plan(paths: &[PathBuf], target: Option<&SharedString>, cx: &App) -> DropPlan {
    let ready = cx.has_global::<crate::library::Current>()
        && !matches!(cx.global::<crate::library::Current>().0.read(cx).state(), LoadState::MissingFolder);
    if !ready {
        return DropPlan::refuse(t!("characters.import.configureBeforeDrop"));
    }
    let title = match target {
        Some(name) => t!("desktop.library.dropOn", name = name),
        None => t!("characters.import.title"),
    };
    let names = paths.iter().take(3).filter_map(|path| path.file_name()).map(|name| name.to_string_lossy().into_owned());
    let mut names = names.collect::<Vec<_>>().join(&t!("common.listSeparator"));
    if paths.len() > 3 {
        names = t!("desktop.import.andMore", names = names, count = paths.len());
    }
    DropPlan::new(title).detail(names).icon(Lucide::PackageOpen)
}

/// Asks where the Mods come from.
pub fn open(target: ImportTarget, window: &mut Window, cx: &mut App) {
    begin(target, window, cx);
}

/// Imports files and folders, or adds them to an import whose choice is still open.
pub fn start(paths: Vec<PathBuf>, target: ImportTarget, window: &mut Window, cx: &mut App) {
    if paths.is_empty() {
        return;
    }
    if let Some(flow) = begin(target, window, cx) {
        flow.update(cx, |flow, cx| flow.add_paths(paths, cx));
    }
}

/// Imports a finished download, as often as the user wants. `loader` replaces the one picked for
/// the download; an empty one leaves it to the import. `character` is what the site says the Mod
/// is for. It is only a suggestion, for a game that knows the name.
pub fn start_download(
    task_id: String,
    loader: Option<String>,
    character: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let library = cx.library();
    let game = library.read(cx).game_id().to_owned();
    if game.is_empty() || *library.read(cx).state() == LoadState::MissingFolder {
        Toast::new(t!("characters.import.configureBeforeImport")).warning().show_in(window, cx);
        return;
    }
    window
        .spawn(cx, async move |cx| {
            let found = task::attempt(move || downloads::download_import_source(&task_id, loader.as_deref())).await;
            let _ = cx.update(|window, cx| match found {
                Err(error) => Toast::error(&error).show_in(window, cx),
                Ok(_) if cx.library().read(cx).game_id() != game => {
                    Toast::new(t!("characters.import.gameChanged")).warning().show_in(window, cx);
                }
                Ok(source) => {
                    let loader = (!source.loader.is_empty()).then(|| source.loader.into());
                    let suggested = character.map(Into::into);
                    start(source.paths, ImportTarget { loader, suggested, ..Default::default() }, window, cx);
                }
            });
        })
        .detach();
}

/// Shows the import again that was put aside.
pub fn show(window: &mut Window, cx: &mut App) {
    let imports = changes(cx);
    let Some(running) = imports.read(cx).running.as_ref() else { return };
    if running.layer.as_ref().is_some_and(|layer| layer.is_open(cx)) {
        return;
    }
    let sheet = running.sheet.clone();
    let accept = sheet.clone();
    let layer = Sheet::new(t!("characters.import.title"))
        .width(sheet::WIDTH)
        .bare()
        .body(sheet)
        // The sheet draws its own buttons; this one is what Enter presses.
        .buttons(move |_, _| {
            let sheet = accept.clone();
            let go_on = move |_: &mut Window, cx: &mut App| sheet.update(cx, |sheet, cx| sheet.go_on(cx));
            vec![DialogButton::new("").primary().keep_open().on_click(go_on)]
        })
        .before_close(|window, cx| {
            dismiss(window, cx);
            false
        })
        .open(window, cx);
    imports.update(cx, |imports, cx| {
        if let Some(running) = &mut imports.running {
            running.layer = Some(layer);
        }
        cx.notify();
    });
}

/// The flow to add files to. Nothing when another import is in the way, which is shown instead.
fn begin(target: ImportTarget, window: &mut Window, cx: &mut App) -> Option<Entity<ImportFlow>> {
    if let Some(flow) = flow(cx) {
        match flow.read(cx).phase() {
            Phase::Source | Phase::Choose => {
                show(window, cx);
                return Some(flow);
            }
            Phase::Done => close(window, cx),
            _ => {
                show(window, cx);
                Toast::new(t!("desktop.import.busy")).info().show_in(window, cx);
                return None;
            }
        }
    }
    let flow = cx.new(|cx| ImportFlow::new(target, cx));
    let sheet = cx.new(|cx| ImportSheet::new(flow.clone(), cx));
    let imports = changes(cx);
    let events = window.subscribe(&flow, cx, |flow, _: &FlowEvent, _, cx| tell(&flow, cx));
    imports.update(cx, |imports, cx| {
        cx.observe(&flow, |_, _, cx| cx.notify()).detach();
        imports.running = Some(Running { flow: flow.clone(), sheet, layer: None, _events: events });
        cx.notify();
    });
    show(window, cx);
    Some(flow)
}

/// Says that an import that was put aside needs the user.
fn tell(flow: &Entity<ImportFlow>, cx: &mut App) {
    const KEY: &str = "import";
    if background(cx).is_none() {
        return;
    }
    let message = match flow.read(cx).phase() {
        Phase::Scanning | Phase::Preparing | Phase::Installing => return,
        Phase::Done => {
            let failed = flow.read(cx).outcomes.iter().filter(|outcome| outcome.error.is_some()).count();
            let done = flow.read(cx).outcomes.len() - failed;
            if failed == 0 {
                Toast::new(t!("desktop.import.done", count = done)).success()
            } else {
                let text = t!("characters.import.resultSummary", filterCount = done, otherFilterCount = failed);
                Toast::new(text).warning().sticky()
            }
        }
        _ => Toast::new(t!("desktop.import.waiting")).info().sticky(),
    };
    message.key(KEY).action(t!("desktop.import.look"), show).show(cx);
}

/// Puts the import aside while it works, and gives it up otherwise.
fn dismiss(window: &mut Window, cx: &mut App) {
    let Some(flow) = flow(cx) else { return };
    let phase = flow.read(cx).phase();
    if phase.is_busy() && phase != Phase::Scanning {
        let layer = changes(cx).update(cx, |imports, cx| {
            cx.notify();
            imports.running.as_mut().and_then(|running| running.layer.take())
        });
        if let Some(layer) = layer {
            layer.close(window, cx);
        }
    } else {
        close(window, cx);
    }
}

/// Ends the import and forgets it.
fn close(window: &mut Window, cx: &mut App) {
    let running = changes(cx).update(cx, |imports, cx| {
        cx.notify();
        imports.running.take()
    });
    let Some(running) = running else { return };
    running.flow.update(cx, |flow, _| flow.discard());
    if let Some(layer) = running.layer {
        layer.close(window, cx);
    }
}
