//! Marked Mods, a tool of developer mode: gather Mods, move them to a folder, and back.

use std::{collections::BTreeMap, path::PathBuf};

use qaqr_core::{
    api::developer::{
        MARKED_MODS_CHANGED, MarkedMod, MoveRecord, dev_get_marked_mods, dev_mark_mod, dev_unmark_mod,
        mark_get_move_record, mark_move_mods, mark_restore_mods, mark_select_dest_folder,
    },
    error::Result,
    prefs, task,
};
use qaqr_ui::prelude::*;

use super::{character::CharacterMods, say};

const DESTINATION: &str = "qaqm-mark-dest";
/// Where marks were kept before the service had them.
const OLD_MARKS: &str = "qaqm-marked-mods";

/// How many failures a message names.
const NAMED: usize = 3;

/// The marks of the current game and what is done with them.
pub struct MarkTools {
    mods: Entity<CharacterMods>,
    marked: Vec<MarkedMod>,
    destination: Option<PathBuf>,
    record: Option<MoveRecord>,
    moving: bool,
    closed: bool,
    _session: Subscription,
    _marks: Task<()>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
struct OldMark {
    name: String,
    character_name: String,
    game_id: String,
}

impl MarkTools {
    pub fn new(mods: &Entity<CharacterMods>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            mods: mods.clone(),
            marked: Vec::new(),
            destination: prefs::get(DESTINATION).filter(|path| !path.is_empty()).map(PathBuf::from),
            record: None,
            moving: false,
            closed: false,
            _session: cx.subscribe(&cx.session(), |this, _, event, cx| {
                if matches!(event, SessionEvent::DeveloperModeChanged) {
                    this.read(cx);
                }
            }),
            _marks: cx.spawn(async move |this, cx| {
                let mut changes = MARKED_MODS_CHANGED.stream();
                while changes.latest().await.is_some() {
                    if this.update(cx, |this, cx| this.read(cx)).is_err() {
                        break;
                    }
                }
            }),
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        if !cx.session().read(cx).developer_mode() {
            self.marked.clear();
            return cx.notify();
        }
        let game = self.mods.read(cx).game_id().to_string();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(move || {
                take_over_old_marks(&game)?;
                Ok((dev_get_marked_mods(&game)?, mark_get_move_record()?))
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok((marked, record)) => (this.marked, this.record) = (marked, record),
                    Err(error) => log::warn!("marked Mods: {error:#}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn work<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        then: impl FnOnce(&mut Self, Result<T>, &mut Context<Self>) + 'static,
    ) {
        self.moving = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = task::attempt(work).await;
            let _ = this.update(cx, |this, cx| {
                this.moving = false;
                then(this, result, cx);
                this.read(cx);
            });
        })
        .detach();
    }

    fn choose_destination(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result = task::attempt(mark_select_dest_folder).await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(Some(folder)) => {
                        prefs::set(DESTINATION, folder.display().to_string());
                        this.destination = Some(folder);
                    }
                    Ok(None) => {}
                    Err(error) => say::error(error.to_string(), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn move_marked(&mut self, cx: &mut Context<Self>) {
        let Some(destination) = self.destination.clone() else { return };
        let entries = self.marked.clone();
        self.work(cx, move || mark_move_mods(entries, &destination), |_, result, cx| match result {
            Ok(outcomes) => {
                let failed: Vec<_> = outcomes
                    .iter()
                    .filter_map(|outcome| Some((outcome.entry.name.as_str(), outcome.result.as_ref().err()?)))
                    .collect();
                let done = outcomes.len() - failed.len();
                let text = t!("mods.marked.moveSummary", ok = done, status = failures(&failed));
                if failed.is_empty() { say::success(text, cx) } else { say::error(text, cx) }
            }
            Err(error) => say::error(t!("mods.marked.moveFailed", error = error), cx),
        });
    }

    fn move_back(&mut self, cx: &mut Context<Self>) {
        let Some(moves) = self.record.as_ref().map(|record| record.moves.clone()) else { return };
        self.work(cx, move || mark_restore_mods(&moves), |_, result, cx| match result {
            Ok(outcomes) => {
                let failed: Vec<_> = outcomes
                    .iter()
                    .filter_map(|outcome| Some((outcome.name.as_str(), outcome.result.as_ref().err()?)))
                    .collect();
                let done = outcomes.len() - failed.len();
                let text = t!("mods.marked.moveBackSummary", ok = done, status = failures(&failed));
                if failed.is_empty() { say::success(text, cx) } else { say::error(text, cx) }
            }
            Err(error) => say::error(t!("mods.marked.moveBackFailed", error = error), cx),
        });
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        let entries = self.marked.clone();
        let work = move || {
            for entry in &entries {
                dev_unmark_mod(&entry.game_id, &entry.character_name, &entry.name)?;
            }
            Ok(())
        };
        self.work(cx, work, |_, result, cx| match result {
            Ok(()) => say::success(t!("mods.marked.cleared"), cx),
            Err(error) => say::error(error.to_string(), cx),
        });
    }

    /// The row of tools, while there is something marked or something to move back.
    pub fn bar(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let count = self.marked.len();
        let moved = self.record.as_ref().map_or(0, |record| record.moves.len());
        if !cx.session().read(cx).developer_mode() || (count == 0 && (moved == 0 || self.closed)) {
            return None;
        }
        let tokens = cx.tokens().clone();
        let folder = self.destination.as_ref().map(|path| {
            let name = path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned());
            (name, path.display().to_string())
        });
        let (label, hint) =
            folder.unwrap_or_else(|| (t!("mods.marked.noTargetFolder"), t!("mods.marked.chooseTargetFolder")));
        Some(
            div()
                .h(px(40.))
                .pl(px(12.))
                .pr(px(6.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(radius::CONTROL)
                .bg(tokens.control)
                .child(icon(Lucide::Bookmark, px(15.), tokens.accent_text))
                .child(div().flex_1().min_w_0().truncate().child(t!("mods.marked.heading", keysCount = count)))
                .child(
                    Button::new("folder", label)
                        .ghost()
                        .small()
                        .icon(Lucide::FolderOpen)
                        .tooltip(hint)
                        .on_click(cx.listener(|this, _, _, cx| this.choose_destination(cx))),
                )
                .child(
                    Button::new("move", t!("mods.marked.moveToTarget"))
                        .small()
                        .loading(self.moving)
                        .disabled(count == 0 || self.destination.is_none())
                        .on_click(cx.listener(|this, _, _, cx| this.move_marked(cx))),
                )
                .when(moved > 0, |row| {
                    row.child(
                        Button::new("back", t!("mods.marked.moveBack", movesCount = moved))
                            .small()
                            .disabled(self.moving)
                            .on_click(cx.listener(|this, _, _, cx| this.move_back(cx))),
                    )
                })
                .child(
                    IconButton::new("clear", Lucide::X, t!(if count > 0 { "mods.marked.clearAll" } else { "common.actions.close" }))
                        .small()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if count > 0 {
                                this.clear(cx);
                            } else {
                                this.closed = true;
                                cx.notify();
                            }
                        })),
                ),
        )
    }
}

fn failures(failed: &[(&str, &String)]) -> String {
    if failed.is_empty() {
        return String::new();
    }
    let names: Vec<_> = failed.iter().take(NAMED).map(|(name, error)| format!("{name}：{error}")).collect();
    let more = if failed.len() > NAMED { "；..." } else { "" };
    t!("mods.marked.failureSummary", fail = failed.len(), failDetail = names.join("；"), status = more)
}

/// Marks of a game that only the interface knew are handed to the service, once.
fn take_over_old_marks(game_id: &str) -> Result<()> {
    let Some(mut old) = prefs::json::<BTreeMap<PathBuf, OldMark>>(OLD_MARKS) else { return Ok(()) };
    let known = dev_get_marked_mods(game_id)?;
    for (path, mark) in old.iter().filter(|(_, mark)| mark.game_id == game_id && !mark.name.is_empty()) {
        if !mark.character_name.is_empty() && !known.iter().any(|known| known.path == *path) {
            dev_mark_mod(game_id, &mark.character_name, &mark.name, path)?;
        }
    }
    let count = old.len();
    old.retain(|_, mark| mark.game_id != game_id);
    if old.is_empty() {
        prefs::remove(OLD_MARKS);
    } else if old.len() < count {
        // Those of other games wait until their page opens.
        let rest: BTreeMap<_, _> = old
            .iter()
            .map(|(path, mark)| {
                let mark = serde_json::json!({ "name": mark.name, "characterName": mark.character_name, "gameId": mark.game_id });
                (path, mark)
            })
            .collect();
        prefs::set_json(OLD_MARKS, &rest);
    }
    Ok(())
}
