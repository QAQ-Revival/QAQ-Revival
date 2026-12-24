//! Putting a library in order: first the folders of older versions, then Mods in another
//! character's folder and files that belong to none. Nothing moves before the user agreed.

use std::collections::HashSet;

use qaqr_core::{
    api::characters::{
        self, ImportPreview, LooseItem, LooseReason, LooseScan, MisplacedItem, MisplacedScan, OrganizationPreview,
    },
    error::Result,
    task,
};
use qaqr_ui::{label::tooltip, prelude::*};

use crate::library::LibraryExt as _;

/// Shows what could be moved. False when everything is where it belongs.
pub(super) fn open(preview: OrganizationPreview, window: &mut Window, cx: &mut App) -> bool {
    if preview.legacy_import.has_candidates {
        ask_legacy(preview.legacy_import, window, cx);
        return true;
    }
    review(preview.loose_root_folders, preview.misplaced_mod_folders, window, cx)
}

/// Folders of an older arrangement. They come first, because what is loose is only known afterwards.
fn ask_legacy(preview: ImportPreview, window: &mut Window, cx: &mut App) {
    let detail = if preview.mod_count > 0 {
        t!(
            "characters.organization.availableMods",
            categoryCount = preview.category_count,
            modCount = preview.mod_count
        )
    } else {
        t!("characters.organization.emptyCategoriesHint", categoryCount = preview.category_count)
    };
    let mut lines: Vec<String> = Vec::new();
    for moved in &preview.preview_moves {
        lines.push(format!("{} / {}  →  {}", moved.source_category_name, moved.mod_name, moved.target_display_name));
    }
    let token = preview.token;
    Question::new(t!("characters.organization.unclassifiedTitle"))
        .detail(format!("{detail}\n{}", t!("characters.organization.moveRules")))
        .lines(lines)
        .icon(Lucide::FolderTree, Tone::Accent)
        .cancel_label(t!("common.actions.skipForNow"))
        .action(t!("characters.organization.confirm"))
        .run(move |_, window, cx| {
            let token = token.clone();
            Some(window.spawn(cx, async move |cx| {
                let done = task::attempt(move || characters::migrate_legacy_import(&token)).await?;
                let conflicts = done.summary.skipped_conflicts.len();
                let text = match (done.summary.migrated_mod_count, conflicts) {
                    (0, 0) => t!("characters.organization.noOldCategories"),
                    (0, _) => t!("characters.organization.conflictsSkipped", conflictCount = conflicts),
                    (moved, _) => {
                        let status = if conflicts > 0 {
                            t!("characters.organization.conflictsSuffix", conflictCount = conflicts)
                        } else {
                            String::new()
                        };
                        t!("characters.organization.categoriesResult", migratedModCount = moved, status = status)
                    }
                };
                let _ = cx.update(|window, cx| {
                    Toast::new(text).success().show_in(window, cx);
                    cx.library().update(cx, |library, cx| library.reload(cx));
                });
                // What is still loose is another question.
                let next = task::attempt(characters::preview_character_organization).await?;
                let _ = cx.update(|window, cx| {
                    if !next.legacy_import.has_candidates {
                        review(next.loose_root_folders, next.misplaced_mod_folders, window, cx);
                    }
                });
                Ok(())
            }))
        })
        .then(window, cx, |_, _| {});
}

struct Group {
    title: String,
    /// Where its things go.
    target: String,
    items: Vec<Item>,
}

struct Item {
    id: String,
    name: String,
    reason: String,
    path: String,
    /// It is a Mod for another character; otherwise it is put aside.
    misplaced: bool,
    /// Nothing but its name speaks against it. Many Mods have an English one, and putting one aside
    /// turns it off, so the user has to choose it.
    doubtful: bool,
}

struct Review {
    groups: Vec<Group>,
    chosen: HashSet<String>,
    busy: bool,
    error: Option<SharedString>,
}

fn misplaced_reason(item: &MisplacedItem) -> String {
    let alias = if item.matched_alias.is_empty() {
        String::new()
    } else {
        t!("characters.organization.matchedAlias", matchedAlias = item.matched_alias)
    };
    let source = if item.source_character_name.is_empty() {
        t!("characters.organization.modsRoot")
    } else {
        item.source_character_name.clone()
    };
    t!(
        "characters.organization.moveExplanation",
        source = source,
        aliasText = alias,
        target = item.target_character_name
    )
}

fn loose_reason(reason: LooseReason) -> String {
    t!(match reason {
        LooseReason::NonChineseFolder => "desktop.library.foreignName",
        LooseReason::ResourceDirectory => "characters.organization.resourcesAtCategoryRoot",
        LooseReason::LooseFile => "characters.organization.filesOutsideMod",
        LooseReason::RootFile => "characters.organization.filesAtModsRoot",
        LooseReason::RootFolder => "characters.organization.unknownCategory",
    })
}

fn loose(item: &LooseItem) -> Item {
    Item {
        id: item.id.clone(),
        name: item.name.clone(),
        reason: loose_reason(item.reason),
        path: item.path.display().to_string(),
        misplaced: false,
        doubtful: item.reason == LooseReason::NonChineseFolder,
    }
}

impl Review {
    fn new(scan: LooseScan, misplaced: MisplacedScan) -> Self {
        let mut groups = Vec::new();
        for group in misplaced.groups {
            let name = group.target_character_name;
            groups.push(Group {
                title: t!("characters.organization.moveToCharacter", targetCharacterName = name),
                target: t!("characters.organization.keepFolderName", targetCharacterName = name),
                items: group
                    .items
                    .iter()
                    .map(|item| Item {
                        id: item.id.clone(),
                        name: item.name.clone(),
                        reason: misplaced_reason(item),
                        path: item.path.display().to_string(),
                        misplaced: true,
                        doubtful: false,
                    })
                    .collect(),
            });
        }
        let at_root: Vec<_> = scan.root_folders.iter().chain(&scan.root_files).map(loose).collect();
        if !at_root.is_empty() {
            groups.push(Group {
                title: t!("characters.organization.modsRoot"),
                target: t!("characters.organization.rootQuarantineExample"),
                items: at_root,
            });
        }
        for group in &scan.character_groups {
            groups.push(Group {
                title: group.character_name.clone(),
                target: t!("characters.organization.characterQuarantineExample", characterName = group.character_name),
                items: group.items.iter().map(loose).collect(),
            });
        }
        groups.retain(|group| !group.items.is_empty());
        let sure = groups.iter().flat_map(|group| &group.items).filter(|item| !item.doubtful);
        let chosen = sure.map(|item| item.id.clone()).collect();
        Self { groups, chosen, busy: false, error: None }
    }

    fn choose<'a>(&mut self, ids: impl IntoIterator<Item = &'a String>, on: bool, cx: &mut Context<Self>) {
        for id in ids {
            if on {
                self.chosen.insert(id.clone());
            } else {
                self.chosen.remove(id);
            }
        }
        cx.notify();
    }

    fn items(&self) -> impl Iterator<Item = &Item> {
        self.groups.iter().flat_map(|group| &group.items)
    }

    /// The chosen things of one sort.
    fn picked(&self, misplaced: bool) -> Vec<String> {
        let sort = self.items().filter(|item| item.misplaced == misplaced && self.chosen.contains(&item.id));
        sort.map(|item| item.id.clone()).collect()
    }

    fn carry_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (misplaced, loose) = (self.picked(true), self.picked(false));
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result: Result<(usize, usize)> = task::attempt(move || {
                let moved = match misplaced.is_empty() {
                    true => 0,
                    false => characters::move_misplaced_mod_folders(Some(&misplaced))?.moved.len(),
                };
                let aside = match loose.is_empty() {
                    true => 0,
                    false => characters::quarantine_loose_root_folders(Some(&loose))?.moved.len(),
                };
                Ok((moved, aside))
            })
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                cx.library().update(cx, |library, cx| library.reload(cx));
                match result {
                    Ok((moved, aside)) => {
                        close_layer(window, cx);
                        Toast::new(t!("characters.organization.completed", movedCount = moved, quarantinedCount = aside))
                            .success()
                            .show_in(window, cx);
                    }
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Review {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let mut heading = None;
        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .children(self.error.clone().map(|error| Notice::new(Tone::Danger, error)))
            .children(self.groups.iter().enumerate().map(|(position, group)| {
                let ids: Vec<String> = group.items.iter().map(|item| item.id.clone()).collect();
                let chosen = ids.iter().filter(|id| self.chosen.contains(*id)).count();
                let misplaced = group.items[0].misplaced;
                // Said once, above the first group of its sort.
                let sort = (heading.replace(misplaced) != Some(misplaced)).then(|| {
                    let text = if misplaced {
                        t!("characters.organization.moveSuggestion")
                    } else {
                        t!("desktop.library.asideHint")
                    };
                    div().text_size(text::SMALL).text_color(tokens.fg2).child(text)
                });
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .children(sort)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                Checkbox::new(("group", position), chosen == ids.len())
                                    .mixed(chosen > 0 && chosen < ids.len())
                                    .disabled(self.busy)
                                    .on_change(cx.listener(move |this, on: &bool, _, cx| this.choose(&ids, *on, cx))),
                            )
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(group.title.clone()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(text::SMALL)
                                    .text_color(tokens.fg3)
                                    .child(group.target.clone()),
                            ),
                    )
                    .children(group.items.iter().map(|item| {
                        let id = item.id.clone();
                        div().id(SharedString::from(id.clone())).pl(px(26.)).tooltip(tooltip(item.path.clone())).child(
                            Checkbox::new(SharedString::from(format!("check {id}")), self.chosen.contains(&id))
                                .label(item.name.clone())
                                .description(item.reason.clone())
                                .disabled(self.busy)
                                .on_change(cx.listener(move |this, on: &bool, _, cx| this.choose([&id], *on, cx))),
                        )
                    }))
            }))
    }
}

fn review(scan: LooseScan, misplaced: MisplacedScan, window: &mut Window, cx: &mut App) -> bool {
    let review = cx.new(|_| Review::new(scan, misplaced));
    if review.read(cx).groups.is_empty() {
        return false;
    }
    let all: Vec<String> = review.read(cx).items().map(|item| item.id.clone()).collect();
    let buttons = {
        let review = review.clone();
        move |_: &mut Window, cx: &mut App| {
            let state = review.read(cx);
            let (moving, aside, busy) = (state.picked(true).len(), state.picked(false).len(), state.busy);
            let everything = moving + aside == all.len();
            let action = match (moving, aside) {
                (_, 0) => t!("characters.organization.moveToCategory"),
                (0, _) => t!("desktop.library.aside"),
                _ => t!("characters.organization.processSelected"),
            };
            let label = if everything { t!("common.actions.clearSelection") } else { t!("common.actions.selectAll") };
            let (toggle, all, go) = (review.clone(), all.clone(), review.clone());
            vec![
                DialogButton::new(label).leading().keep_open().disabled(busy).on_click(move |_, cx| {
                    toggle.update(cx, |review, cx| review.choose(&all, !everything, cx));
                }),
                DialogButton::cancel().disabled(busy),
                DialogButton::new(action)
                    .primary()
                    .keep_open()
                    .busy(busy)
                    .disabled(moving + aside == 0)
                    .on_click(move |window, cx| go.update(cx, |review, cx| review.carry_out(window, cx))),
            ]
        }
    };
    let busy = review.clone();
    Sheet::new(t!("characters.organization.confirmTitle"))
        .subtitle(t!("characters.organization.planHint"))
        .width(px(580.))
        .body(review)
        .buttons(buttons)
        .before_close(move |_, cx| !busy.read(cx).busy)
        .open(window, cx);
    true
}
